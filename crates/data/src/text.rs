//! Reads text files: CSV, tab-separated and the like.
//!
//! One thread reads the file in blocks that each end with a row, and the
//! others turn the blocks into columns. That needs to know where rows end,
//! although a quoted cell may have line breaks in it. Quotes come in pairs, so
//! a line break after an even number of them ends a row. That is quick to
//! count, and each block checks it: it must not end within a cell. If one
//! does, somebody typed a lone quote, and the file is read again with care.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, mpsc};

use encoding_rs::{Decoder, Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
use memchr::{memchr, memchr_iter, memchr2, memrchr, memrchr2};
use rayon::prelude::*;

use crate::column::{NO_WORD, Piece, join};
use crate::header::{Decimal, Header, MissingWords, Options, Separator, usual};
use crate::import::Read;
use crate::number::{parse, quick};
use crate::progress::Progress;
use crate::words::Words;

/// How much of the file is looked at to find out how it is laid out.
const HEAD: usize = 1 << 20;
/// How much one thread takes on at a time.
const BLOCK: usize = 4 << 20;
/// No quoted cell is longer than this. A quote without a partner within that
/// many bytes is an ordinary character.
const LONGEST: usize = if cfg!(test) { 100 } else { 1 << 18 };

/// A file whose layout is known, ready to be read.
pub(crate) struct TextFile {
    path: PathBuf,
    encoding: Option<&'static Encoding>,
    old_mac: bool,
    /// The separator, or a tab once runs of spaces were replaced by one.
    separator: u8,
    spaces: bool,
    point: u8,
    missing: MissingWords,
    /// Where the first row of answers starts, and in which line.
    start: usize,
    start_line: usize,
    /// How many bytes a row takes.
    row_size: usize,
    size: u64,
    pub header: Header,
    /// Which columns hold text, as far as the first rows tell.
    texts: Vec<bool>,
    /// The first rows, with those above the answers.
    pub rows: Vec<Vec<String>>,
    /// About how many rows of answers there are.
    pub about: u64,
    /// The layout, as options that would give the same.
    pub found: Options,
    block: usize,
}

// ---------------------------------------------------------------------------
// The text itself

/// The file's text as UTF-8, whatever it was written in.
struct Source {
    file: File,
    decoder: Option<Decoder>,
    old_mac: bool,
    raw: Vec<u8>,
    /// How many bytes were read.
    taken: u64,
}

impl Source {
    fn open(path: &Path, encoding: Option<&'static Encoding>, old_mac: bool) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let mut first = [0; 3];
        let n = read_up_to(&mut file, &mut first)?;
        let marked = Encoding::for_bom(&first[..n]);
        let skip = match marked {
            Some((marked, length)) if encoding.is_none_or(|e| e == marked) => length,
            _ => 0,
        };
        file.seek(SeekFrom::Start(skip as u64))?;
        let encoding = encoding.or(marked.map(|m| m.0)).unwrap_or(UTF_8);
        let decoder = (encoding != UTF_8).then(|| encoding.new_decoder_without_bom_handling());
        Ok(Self { file, decoder, old_mac, raw: Vec::new(), taken: 0 })
    }

    /// Adds about this much of the file. Says whether there may be more.
    fn more(&mut self, into: &mut Vec<u8>, room: usize) -> io::Result<bool> {
        let from = into.len();
        let read = match &mut self.decoder {
            None => (&mut self.file).take(room as u64).read_to_end(into)?,
            Some(decoder) => {
                self.raw.clear();
                let read = (&mut self.file).take(room as u64).read_to_end(&mut self.raw)?;
                let space = decoder.max_utf8_buffer_length(read).unwrap_or(read * 3 + 16);
                into.resize(from + space, 0);
                let (_, _, written, _) = decoder.decode_to_utf8(&self.raw, &mut into[from..], read < room);
                into.truncate(from + written);
                read
            }
        };
        self.taken += read as u64;
        if self.old_mac {
            for c in &mut into[from..] {
                if *c == b'\r' {
                    *c = b'\n';
                }
            }
        }
        Ok(read == room)
    }
}

fn read_up_to(file: &mut File, into: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < into.len() {
        match file.read(&mut into[n..])? {
            0 => break,
            more => n += more,
        }
    }
    Ok(n)
}

/// UTF-16 without the mark at its start: every other byte is zero.
fn looks_like_utf16(first: &[u8]) -> Option<&'static Encoding> {
    let first = &first[..first.len().min(2000)];
    let zeros = |odd: usize| first.iter().skip(odd).step_by(2).filter(|b| **b == 0).count() * 3;
    let half = first.len() / 2;
    match (zeros(0) > half, zeros(1) > half) {
        (false, true) if half > 0 => Some(UTF_16LE),
        (true, false) if half > 0 => Some(UTF_16BE),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Cells and rows

struct Cell<'a> {
    /// What it holds, without quotes and spaces around it.
    held: &'a [u8],
    /// Quotes within it are written twice.
    doubled: bool,
    /// Where the separator or line break after it is.
    end: usize,
    /// It starts with a quote that has no partner, so this one is part of it.
    lone: bool,
}

impl<'a> Cell<'a> {
    fn plain(&self) -> Cow<'a, [u8]> {
        if !self.doubled {
            return Cow::Borrowed(self.held);
        }
        let mut plain = Vec::with_capacity(self.held.len());
        let mut after_quote = false;
        for &c in self.held {
            after_quote = c == b'"' && !after_quote;
            if c != b'"' || after_quote {
                plain.push(c);
            }
        }
        Cow::Owned(plain)
    }
}

/// The cell at `at`. `text` has to end with a line break.
#[inline]
fn cell(text: &[u8], at: usize, separator: u8) -> Cell<'_> {
    let mut start = at;
    while text[start] == b' ' {
        start += 1;
    }
    let lone = text[start] == b'"';
    if lone && let Some(cell) = quoted(text, at, start, separator) {
        return cell;
    }
    let end = start + memchr2(separator, b'\n', &text[start..]).unwrap_or(text.len() - start - 1);
    Cell { held: trimmed(&text[start..end]), doubled: false, end, lone }
}

fn quoted(text: &[u8], at: usize, start: usize, separator: u8) -> Option<Cell<'_>> {
    let within = &text[..text.len().min(at + LONGEST)];
    let mut from = start + 1;
    let mut doubled = false;
    loop {
        let quote = from + memchr(b'"', &within[from..])?;
        if text[quote + 1] == b'"' {
            doubled = true;
            from = quote + 2;
            if from >= within.len() {
                return None;
            }
            continue;
        }
        let mut end = quote + 1;
        while text[end] == b' ' || (text[end] == b'\r' && text[end + 1] == b'\n') {
            end += 1;
        }
        if text[end] == separator || text[end] == b'\n' {
            return Some(Cell { held: trimmed(&text[start + 1..quote]), doubled, end, lone: false });
        }
        // Somebody typed a quote inside a quoted cell. It goes on.
        from = quote + 1;
    }
}

fn trimmed(held: &[u8]) -> &[u8] {
    let blank = |c: &u8| matches!(c, b' ' | b'\r' | b'\t');
    let from = held.iter().position(|c| !blank(c)).unwrap_or(held.len());
    let to = held.iter().rposition(|c| !blank(c)).map_or(from, |last| last + 1);
    &held[from..to]
}

/// Most files are UTF-8 or, if they are older, Windows' own Western encoding.
fn words_in(held: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(held) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => WINDOWS_1252.decode_without_bom_handling(held).0,
    }
}

/// The next row if nothing at all is in this one.
fn after_blank(text: &[u8], mut at: usize) -> Option<usize> {
    while matches!(text[at], b' ' | b'\r') {
        at += 1;
    }
    (text[at] == b'\n').then_some(at + 1)
}

/// The first rows, each with the place where it starts.
fn first_rows(text: &[u8], separator: u8, most: usize) -> (Vec<Vec<String>>, Vec<usize>) {
    let (mut rows, mut starts) = (Vec::new(), Vec::new());
    let mut at = 0;
    while at < text.len() && rows.len() < most {
        starts.push(at);
        if let Some(next) = after_blank(text, at) {
            rows.push(Vec::new());
            at = next;
            continue;
        }
        let mut row = Vec::new();
        loop {
            let cell = cell(text, at, separator);
            row.push(words_in(&cell.plain()).into_owned());
            at = cell.end + 1;
            if text[cell.end] == b'\n' {
                break;
            }
        }
        rows.push(row);
    }
    starts.push(at);
    (rows, starts)
}

/// Replaces each run of spaces and tabs by one tab, except within quotes.
fn without_runs(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let (mut quoted, mut gap) = (false, false);
    for &c in text {
        quoted ^= c == b'"';
        if matches!(c, b' ' | b'\t') && !quoted {
            gap = true;
            continue;
        }
        if gap && !matches!(c, b'\n' | b'\r') && !matches!(out.last(), None | Some(b'\n')) {
            out.push(b'\t');
        }
        gap = false;
        out.push(c);
    }
    out
}

fn likely_separator(head: &[u8]) -> Separator {
    let judge = |text: &[u8], byte: u8| {
        let (rows, _) = first_rows(text, byte, 200);
        let filled = rows.iter().filter(|r| !r.is_empty()).count();
        let (cells, same) = usual(&rows);
        let first = rows.iter().find(|r| !r.is_empty()).map_or(0, Vec::len);
        // Rows of the same length, and a first one that has names for them all.
        if cells < 2 { 0.0 } else { same as f64 / filled as f64 + if first == cells { 0.5 } else { 0.0 } + cells.min(100) as f64 * 1e-3 }
    };
    let mut best = (0.0, Separator::Comma);
    for separator in [Separator::Comma, Separator::Semicolon, Separator::Tab, Separator::Pipe] {
        let score = judge(head, separator.byte());
        if score > best.0 {
            best = (score, separator);
        }
    }
    if best.0 == 0.0 {
        // Numbers in columns, set apart by spaces.
        let plain = without_runs(head);
        let (rows, _) = first_rows(&plain, b'\t', 200);
        let cells: Vec<&String> = rows.iter().skip(1).flatten().collect();
        let numbers = cells.iter().filter(|c| parse(c.as_bytes(), b'.').is_some()).count();
        if judge(&plain, b'\t') > 0.9 && numbers * 2 > cells.len() {
            return Separator::Spaces;
        }
    }
    best.1
}

/// A comma, if more numbers are written `1,5` than `1.5`.
fn likely_point(rows: &[Vec<String>]) -> u8 {
    let count = |point: u8| rows.iter().flatten().filter(|c| c.as_bytes().contains(&point) && parse(c.as_bytes(), point).is_some()).count();
    if count(b',') > count(b'.') { b',' } else { b'.' }
}

// ---------------------------------------------------------------------------
// The layout

impl TextFile {
    pub fn open(path: &Path, options: &Options) -> Result<Self, String> {
        let trouble = |e: io::Error| format!("{} can't be read: {e}", path.display());
        let chosen = match &options.encoding {
            Some(name) => Some(Encoding::for_label(name.as_bytes()).ok_or_else(|| format!("There is no encoding called `{name}`. Some that are often used are UTF-8, Windows-1252 and UTF-16LE."))?),
            None => None,
        };
        let size = std::fs::metadata(path).map_err(trouble)?.len();
        let mut first = vec![0; 2000];
        let n = File::open(path).and_then(|mut f| read_up_to(&mut f, &mut first)).map_err(trouble)?;
        let encoding = chosen.or_else(|| if Encoding::for_bom(&first[..n]).is_some() { None } else { looks_like_utf16(&first[..n]) });

        let mut head = Vec::new();
        let mut source = Source::open(path, encoding, false).map_err(trouble)?;
        let mut whole = !source.more(&mut head, HEAD).map_err(trouble)?;
        while !whole && !head.iter().any(|c| matches!(c, b'\n' | b'\r')) {
            let room = head.len();
            whole = !source.more(&mut head, room).map_err(trouble)?;
        }
        // How much text the bytes of the file make.
        let text_size = if whole { head.len() as f64 } else { size as f64 * head.len() as f64 / source.taken as f64 };
        if head.iter().all(|c| c.is_ascii_whitespace()) {
            return Err(format!("{} is empty.", path.display()));
        }
        if memchr(0, &head[..head.len().min(8000)]).is_some() {
            return Err(format!("{} isn't a text file. Mimamsa opens CSV, TXT, Excel, SPSS (.sav, .zsav) and Stata (.dta) files.", path.display()));
        }
        let old_mac = !head.contains(&b'\n') && head.contains(&b'\r');
        if old_mac {
            head.iter_mut().filter(|c| **c == b'\r').for_each(|c| *c = b'\n');
        }
        if whole {
            if head.last() != Some(&b'\n') {
                head.push(b'\n');
            }
        } else if let Some(end) = row_end(&head).or_else(|| memrchr(b'\n', &head).map(|at| at + 1)) {
            // Without the row that was cut off.
            head.truncate(end);
        }

        let separator = options.separator.unwrap_or_else(|| likely_separator(&head));
        let spaces = separator == Separator::Spaces;
        if spaces {
            head = without_runs(&head);
        }
        let byte = separator.byte();
        let (mut rows, starts) = first_rows(&head, byte, 1000);
        let point = match options.decimal {
            Some(decimal) => decimal.byte(),
            None if separator == Separator::Comma => b'.',
            None => likely_point(&rows),
        };
        let missing = MissingWords::new(options.missing_words.as_deref());
        let header = Header::find(&rows, options, point, &missing)?;
        let columns = header.names.len();
        let answers = rows.get(header.data_row - 1..).unwrap_or_default();
        let texts = (0..columns).map(|c| answers.iter().filter_map(|r| r.get(c)).any(|v| !missing.holds(v.as_bytes()) && parse(v.as_bytes(), point).is_none())).collect();
        let start = starts.get(header.data_row - 1).copied().unwrap_or(head.len());
        let start_line = 1 + memchr_iter(b'\n', &head[..start]).count();
        let seen = starts.len().saturating_sub(header.data_row).max(1);
        let row_size = (starts.last().copied().unwrap_or(start) - start) / seen;
        let about = if whole && rows.len() < 1000 { answers.iter().filter(|r| !r.is_empty()).count() as u64 } else { ((text_size - start as f64) / row_size.max(1) as f64).max(0.0) as u64 };
        rows.truncate(200);
        let found = Options {
            sheet: None,
            separator: Some(separator),
            decimal: Some(if point == b',' { Decimal::Comma } else { Decimal::Point }),
            encoding: Some(encoding.or(Encoding::for_bom(&first[..n]).map(|m| m.0)).unwrap_or(UTF_8).name().into()),
            names_row: Some(header.names_row),
            data_row: Some(header.data_row),
            missing_words: Some(missing.list()),
        };
        Ok(Self { path: path.into(), encoding, old_mac, separator: byte, spaces, point, missing, start, start_line, row_size, size, header, texts, rows, about, found, block: BLOCK })
    }
}

// ---------------------------------------------------------------------------
// All of it

/// Where the last whole row in a block ends, if quotes come in pairs.
fn row_end(block: &[u8]) -> Option<usize> {
    let mut quotes = 0usize;
    for part in block.chunks(255) {
        quotes += usize::from(part.iter().fold(0u8, |n, c| n + u8::from(*c == b'"')));
    }
    let mut end = block.len();
    while let Some(at) = memrchr2(b'\n', b'"', &block[..end]) {
        if block[at] == b'"' {
            quotes -= 1;
        } else if quotes.is_multiple_of(2) {
            return Some(at + 1);
        }
        end = at;
    }
    None
}

/// The same, going through the block cell by cell.
fn row_end_with_care(block: &[u8], separator: u8) -> Option<usize> {
    // The block may end anywhere, and `cell` needs a line break there.
    let last = memrchr(b'\n', block)?;
    let mut end = None;
    let mut at = 0;
    while at <= last {
        let cell = cell(&block[..=last], at, separator);
        if cell.lone && at + LONGEST > last {
            // Its partner may be further on.
            break;
        }
        at = cell.end + 1;
        if block[cell.end] == b'\n' {
            end = Some(at);
        }
    }
    end
}

/// A column that a block is being turned into.
enum Building {
    Numbers(Vec<f64>),
    Text(Vec<i32>, Words),
    /// Not wanted, or it turned out to hold text after all.
    Passed,
}

/// Rows that have too few or too many cells: how many, and where the first is.
#[derive(Clone, Copy, Default)]
struct Odd {
    rows: usize,
    first: usize,
}

impl Odd {
    fn add(&mut self, at: usize) {
        if self.rows == 0 {
            self.first = at;
        }
        self.rows += 1;
    }
}

struct Block {
    rows: usize,
    lines: usize,
    pieces: Vec<Option<Piece>>,
    short: Odd,
    long: Odd,
    empty: usize,
    old: bool,
}

/// What the threads tell each other.
struct Shared {
    /// Columns that hold text.
    texts: Vec<AtomicBool>,
    /// Quotes don't come in pairs.
    uneven: AtomicBool,
}

impl TextFile {
    pub fn read(&self, progress: &Progress) -> Result<Read, String> {
        let columns = self.header.names.len();
        let fresh = || Shared { texts: self.texts.iter().map(|t| AtomicBool::new(*t)).collect(), uneven: AtomicBool::new(false) };
        let mut shared = fresh();
        progress.begin(self.size);
        let mut care = false;
        let mut blocks = self.blocks(care, &shared, None, progress)?;
        if shared.uneven.load(Relaxed) {
            (care, shared) = (true, fresh());
            progress.begin(self.size);
            blocks = self.blocks(care, &shared, None, progress)?;
        }
        // Columns that turned out to hold text were read as numbers before.
        let mut again: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for column in (0..columns).filter(|c| shared.texts[*c].load(Relaxed)) {
            for (n, block) in blocks.iter().enumerate() {
                if !block.pieces[column].as_ref().is_some_and(Piece::is_text) {
                    again.entry(n).or_default().insert(column);
                }
            }
        }
        if !again.is_empty() {
            progress.begin(self.size);
            for (n, block) in again.keys().copied().zip(self.blocks(care, &shared, Some(&again), progress)?) {
                for (old, new) in blocks[n].pieces.iter_mut().zip(block.pieces) {
                    if new.is_some() {
                        *old = new;
                    }
                }
            }
        }
        progress.check()?;

        let rows = blocks.iter().map(|b| b.rows).sum();
        let notes = self.notes(&blocks);
        let mut by_column: Vec<Vec<Piece>> = (0..columns).map(|_| Vec::with_capacity(blocks.len())).collect();
        for block in blocks {
            for (column, piece) in by_column.iter_mut().zip(block.pieces) {
                column.extend(piece);
            }
        }
        let columns = by_column.into_par_iter().map(|pieces| join(pieces).and_then(|c| self.missing.clear(c))).collect::<Result<_, _>>()?;
        Ok(Read { rows, columns, notes })
    }

    fn notes(&self, blocks: &[Block]) -> Vec<String> {
        let mut notes = Vec::new();
        let (mut short, mut long) = (Odd::default(), Odd::default());
        let (mut empty, mut old, mut line) = (0, false, self.start_line);
        for block in blocks {
            for (all, here) in [(&mut short, block.short), (&mut long, block.long)] {
                if here.rows > 0 && all.rows == 0 {
                    all.first = line + here.first;
                }
                all.rows += here.rows;
            }
            empty += block.empty;
            old |= block.old;
            line += block.lines;
        }
        let rows = |odd: &Odd, one: &str, many: &str| if odd.rows == 1 { format!("Line {} {one}", odd.first) } else { format!("{} lines {many}, the first of them line {}", odd.rows, odd.first) };
        if short.rows > 0 {
            notes.push(format!("{}. The missing cells were left empty.", rows(&short, "has fewer cells than there are columns", "have fewer cells than there are columns")));
        }
        if long.rows > 0 {
            notes.push(format!("{}. What was too much was left out.", rows(&long, "has more cells than there are columns", "have more cells than there are columns")));
        }
        if empty > 0 {
            notes.push(if empty == 1 { "One empty row was left out.".into() } else { format!("{empty} empty rows were left out.") });
        }
        if old {
            notes.push("Some letters aren't UTF-8 and were read as Windows-1252. If they look wrong, import the file again and choose its encoding.".into());
        }
        notes
    }

    pub fn point(&self) -> u8 {
        self.point
    }

    /// Every row as it stands in the file, for files that are known to be small.
    pub fn every_row(&self) -> Result<Vec<Vec<String>>, String> {
        let mut source = Source::open(&self.path, self.encoding, self.old_mac).map_err(|e| format!("{} can't be read: {e}", self.path.display()))?;
        let mut all = Vec::new();
        while source.more(&mut all, HEAD).map_err(|e| format!("{} can't be read: {e}", self.path.display()))? {}
        all.push(b'\n');
        if self.spaces {
            all = without_runs(&all);
        }
        Ok(first_rows(&all, self.separator, usize::MAX).0)
    }

    /// Turns the file into blocks of columns: all of it, or only some columns
    /// of some blocks.
    fn blocks(&self, care: bool, shared: &Shared, only: Option<&BTreeMap<usize, BTreeSet<usize>>>, progress: &Progress) -> Result<Vec<Block>, String> {
        let threads = std::thread::available_parallelism().map_or(4, usize::from).min(1 + self.size as usize / self.block);
        let (send, receive) = mpsc::sync_channel::<(usize, Vec<u8>)>(threads);
        let receive = Mutex::new(receive);
        let stop = || progress.stopped() || (!care && shared.uneven.load(Relaxed));
        let (read, mut done) = std::thread::scope(|scope| {
            let work = || {
                let mut done = Vec::new();
                loop {
                    let next = receive.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok((n, text)) = next else { return done };
                    if !stop() {
                        done.push((n, self.block(&text, care, shared, only.map(|o| &o[&n]))));
                    }
                }
            };
            let threads: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
            let read = self.cut(care, &shared.uneven, progress, |n, text| !stop() && (only.is_some_and(|o| !o.contains_key(&n)) || send.send((n, text)).is_ok()));
            drop(send);
            let mut done = Vec::new();
            for thread in threads {
                match thread.join() {
                    Ok(blocks) => done.extend(blocks),
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
            (read, done)
        });
        progress.check()?;
        read.map_err(|e| format!("{} can't be read: {e}", self.path.display()))?;
        done.sort_unstable_by_key(|(n, _)| *n);
        Ok(done.into_iter().map(|(_, block)| block).collect())
    }

    /// Cuts the answers into blocks that end with a row, until `give` says no.
    fn cut(&self, care: bool, uneven: &AtomicBool, progress: &Progress, mut give: impl FnMut(usize, Vec<u8>) -> bool) -> io::Result<()> {
        let mut source = Source::open(&self.path, self.encoding, self.old_mac)?;
        let mut block = Vec::with_capacity(self.block + self.block / 4);
        let mut room = self.block;
        // What stands above the answers. With spaces, it is measured without their runs.
        let mut above = self.start;
        let mut n = 0;
        loop {
            let ended = !source.more(&mut block, room)?;
            progress.add(room as u64);
            if above > 0 && !self.spaces {
                let here = above.min(block.len());
                block.drain(..here);
                above -= here;
            }
            let end = if ended {
                if block.last().is_some_and(|c| *c != b'\n') {
                    block.push(b'\n');
                }
                block.len()
            } else {
                match if care { row_end_with_care(&block, self.separator) } else { row_end(&block) } {
                    Some(end) => end,
                    // A lone quote makes all that follows look like one row.
                    None if !care && block.len() > 8 * self.block => {
                        uneven.store(true, Relaxed);
                        return Ok(());
                    }
                    None => {
                        room = block.len().max(self.block);
                        continue;
                    }
                }
            };
            room = self.block;
            let mut rest = Vec::with_capacity(if ended { 0 } else { self.block + self.block / 4 + block.len() - end });
            rest.extend_from_slice(&block[end..]);
            block.truncate(end);
            if self.spaces {
                block = without_runs(&block);
                let here = above.min(block.len());
                block.drain(..here);
                above -= here;
            }
            if !block.is_empty() && !give(n, std::mem::take(&mut block)) {
                break;
            }
            n += 1;
            block = rest;
            if ended {
                break;
            }
        }
        Ok(())
    }

    /// Turns one block into columns.
    fn block(&self, text: &[u8], care: bool, shared: &Shared, only: Option<&BTreeSet<usize>>) -> Block {
        let room = text.len() / self.row_size.max(2) + 16;
        let mut columns: Vec<Building> = (0..self.header.names.len())
            .map(|c| {
                if only.is_some_and(|only| !only.contains(&c)) {
                    Building::Passed
                } else if shared.texts[c].load(Relaxed) {
                    Building::Text(Vec::with_capacity(room), Words::default())
                } else {
                    Building::Numbers(Vec::with_capacity(room))
                }
            })
            .collect();
        let (separator, point) = (self.separator, self.point);
        let (mut rows, mut empty, mut old, mut lone) = (0, 0, false, false);
        let (mut short, mut long) = (Odd::default(), Odd::default());
        let mut at = 0;
        while at < text.len() {
            if let Some(next) = after_blank(text, at) {
                at = next;
                continue;
            }
            let start = at;
            // Whether anything is in this row, whether it is over, and whether it was too early.
            let (mut filled, mut over, mut early) = (false, false, false);
            for (c, column) in columns.iter_mut().enumerate() {
                if over {
                    early = true;
                    match column {
                        Building::Numbers(values) => values.push(f64::NAN),
                        Building::Text(codes, _) => codes.push(NO_WORD),
                        Building::Passed => {}
                    }
                    continue;
                }
                let end = 'end: {
                    if let Building::Numbers(values) = column
                        && let Some((value, end)) = quick(text, at, separator, point)
                    {
                        values.push(value);
                        filled = true;
                        break 'end end;
                    }
                    let cell = cell(text, at, separator);
                    lone |= cell.lone;
                    filled |= !cell.held.is_empty();
                    match column {
                        Building::Numbers(values) => {
                            let plain = cell.plain();
                            if self.missing.holds(&plain) {
                                values.push(f64::NAN);
                            } else if let Some(value) = parse(&plain, point) {
                                values.push(value);
                            } else {
                                shared.texts[c].store(true, Relaxed);
                                *column = Building::Passed;
                            }
                        }
                        Building::Text(codes, _) if cell.held.is_empty() => codes.push(NO_WORD),
                        Building::Text(codes, words) => {
                            let plain = cell.plain();
                            let text = words_in(&plain);
                            old |= matches!(text, Cow::Owned(_));
                            codes.push(words.number(&text));
                        }
                        Building::Passed => {}
                    }
                    cell.end
                };
                over = text[end] == b'\n';
                at = end + 1;
            }
            let mut more = false;
            while !over {
                let cell = cell(text, at, separator);
                lone |= cell.lone;
                more |= !cell.held.is_empty();
                over = text[cell.end] == b'\n';
                at = cell.end + 1;
            }
            if !filled && !more {
                empty += 1;
                for column in &mut columns {
                    match column {
                        Building::Numbers(values) => drop(values.pop()),
                        Building::Text(codes, _) => drop(codes.pop()),
                        Building::Passed => {}
                    }
                }
                continue;
            }
            rows += 1;
            if early {
                short.add(start);
            }
            if more {
                long.add(start);
            }
        }
        if lone && !care {
            shared.uneven.store(true, Relaxed);
        }
        // Lines are only counted now, as few files have odd rows.
        let line = |odd: Odd| Odd { first: if odd.rows > 0 { memchr_iter(b'\n', &text[..odd.first]).count() } else { 0 }, ..odd };
        let pieces = columns
            .into_iter()
            .map(|column| match column {
                Building::Numbers(values) => Some(Piece::numbers(&values)),
                Building::Text(codes, words) => Some(Piece::Text(codes, words)),
                Building::Passed => None,
            })
            .collect();
        Block { rows, lines: memchr_iter(b'\n', text).count(), pieces, short: line(short), long: line(long), empty, old }
    }
}

#[cfg(test)]
mod tests;
