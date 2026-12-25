use super::*;
use crate::Column;
use crate::import::Contents;
use crate::variable::Scale;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        // Tests run side by side, some with the same name for their folder.
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mimamsa-text-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join("data.csv");
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug)]
struct Imported {
    rows: usize,
    variables: Vec<crate::Variable>,
    columns: Vec<Column>,
    notes: Vec<String>,
}

/// The answers in a file.
fn read(path: &Path, options: &Options, progress: &Progress) -> Result<Imported, String> {
    match crate::read(path, options, progress)? {
        Contents::Rows(data, notes) => Ok(Imported { rows: data.rows, variables: data.variables, columns: data.columns, notes }),
        Contents::Matrix(..) => panic!("a matrix"),
    }
}

fn import(name: &str, bytes: impl AsRef<[u8]>, options: &Options) -> Imported {
    let folder = Folder::new(name);
    read(&folder.file(bytes), options, &Progress::default()).unwrap()
}

/// Everything as text, with `_` where nothing is.
fn shown(found: &Imported) -> Vec<String> {
    let names = found.variables.iter().map(|v| v.name.clone()).collect::<Vec<_>>().join("|");
    let cell = |c: &Column, row| match (c.text(row), c.number(row)) {
        (Some(text), _) => format!("“{text}”"),
        (None, n) if n.is_nan() => "_".into(),
        (None, n) => crate::exact(n),
    };
    std::iter::once(names).chain((0..found.rows).map(|row| found.columns.iter().map(|c| cell(c, row)).collect::<Vec<_>>().join("|"))).collect()
}

#[test]
fn a_file_with_a_bit_of_everything() {
    let text = "id, age ,town,\"open, question\",\r\n1,31,Rome,\"He said \"\"no\"\",\nthen left\",\r\n2, NA,\"\",,\r\n\r\n3,\"27\", New York ,\" spaces \",\r\n,,,,\r\n4,-1.5e+1,Rome,5\" pipe,\r\n";
    let found = import("bit", text, &Options::default());
    assert_eq!(
        shown(&found),
        ["id|age|town|open, question", "1|31|“Rome”|“He said \"no\",\nthen left”", "2|_|_|_", "3|27|“New York”|“spaces”", "4|-15|“Rome”|“5\" pipe”"],
        "the last column had neither name nor answers"
    );
    assert_eq!(found.notes, ["One empty row was left out."]);
    assert_eq!(found.variables[2].scale, Scale::Categorical);
}

#[test]
fn layouts_are_found() {
    let same = ["a|b|c", "1.5|2|“x y”", "-3|0.25|“z”"];
    for (name, text) in [
        ("comma", "a,b,c\n1.5,2,x y\n-3,0.25,z\n"),
        ("semicolon", "a;b;c\n1,5;2;x y\n-3;0,25;z\n"),
        ("tab", "a\tb\tc\n1.5\t2\tx y\n-3\t0.25\tz"),
        ("pipe", "a|b|c\n1.5|2|x y\n-3|.25|z"),
        ("german tab", "a\tb\tc\n1,5\t2\tx y\n-3\t0,25\tz"),
        ("windows", "a,b,c\r\n1.5,2,x y\r\n-3,0.25,z\r\n"),
        ("old mac", "a,b,c\r1.5,2,x y\r-3,0.25,z\r"),
        ("mark", "\u{feff}a,b,c\n1.5,2,x y\n-3,0.25,z\n"),
    ] {
        assert_eq!(shown(&import("layout", text, &Options::default())), same, "{name}");
    }
    let found = import("mplus", "   1.0   2.0  3.5\n  4.0   *    6.5\n 12.0   8.0  9.5\n", &Options { missing_words: Some(vec!["*".into()]), ..Options::default() });
    assert_eq!(shown(&found), ["V1|V2|V3", "1|2|3.5", "4|_|6.5", "12|8|9.5"]);
    assert_eq!(shown(&import("one", "score\n5\n\n7\n", &Options::default())), ["score", "5", "7"]);
    // Told otherwise, it does as told.
    let found = import("told", "a;b\n1;2\n", &Options { separator: Some(Separator::Comma), ..Options::default() });
    assert_eq!(shown(&found), ["a;b", "“1;2”"]);
}

#[test]
fn letters_of_all_kinds() {
    let text = "name,note\nJosé,naïve\nΑθήνα,東京\n";
    let expected = ["name|note", "“José”|“naïve”", "“Αθήνα”|“東京”"];
    assert_eq!(shown(&import("utf8", text, &Options::default())), expected);
    for (mark, little) in [(true, true), (true, false), (false, true), (false, false)] {
        let units = mark.then_some(0xFEFF).into_iter().chain(text.encode_utf16());
        let bytes: Vec<u8> = units.flat_map(|u| if little { u.to_le_bytes() } else { u.to_be_bytes() }).collect();
        // Without a mark, only text that is mostly plain can be told apart.
        let (text, expected): (Vec<u8>, Vec<&str>) = if mark {
            (bytes, expected.to_vec())
        } else {
            let plain = "name,note\nAnn,hello\n";
            (plain.encode_utf16().flat_map(|u| if little { u.to_le_bytes() } else { u.to_be_bytes() }).collect(), vec!["name|note", "“Ann”|“hello”"])
        };
        assert_eq!(shown(&import("utf16", text, &Options::default())), expected, "mark {mark}, little {little}");
    }
    let found = import("old", b"name,n\nJos\xE9,1\nAnn,2\n", &Options::default());
    assert_eq!(shown(&found), ["name|n", "“José”|1", "“Ann”|2"]);
    assert!(found.notes[0].contains("Windows-1252"), "{:?}", found.notes);
    let found = import("told", b"name,n\n\xCC\xEE\xF1\xEA\xE2\xE0,1\n", &Options { encoding: Some("windows-1251".into()), ..Options::default() });
    assert_eq!(shown(&found), ["name|n", "“Москва”|1"]);
}

#[test]
fn odd_rows_are_kept_and_told() {
    let found = import("odd", "a,b,c\n1,2,3\n\"4\n4\",5\n6\n7,8,9,,\n,,\n,,\n1,2,3,4\n", &Options::default());
    assert_eq!(shown(&found), ["a|b|c", "“1”|2|3", "“4\n4”|5|_", "“6”|_|_", "“7”|8|9", "“1”|2|3"]);
    assert_eq!(
        found.notes[..3],
        [
            "2 lines have fewer cells than there are columns, the first of them line 3. The missing cells were left empty.",
            "Line 9 has more cells than there are columns. What was too much was left out.",
            "2 empty rows were left out."
        ]
    );
}

#[test]
fn text_far_down_a_column_of_numbers_changes_nothing_above() {
    let folder = Folder::new("late");
    let mut text = String::from("code,n\n");
    for i in 0..5000 {
        text += &format!("{:04},{i}\n", i % 100);
    }
    text += "refused,1\n0099,NA\n";
    let mut file = TextFile::open(&folder.file(&text), &Options::default()).unwrap();
    assert_eq!(file.texts, [false, false], "the first rows are all numbers");
    file.block = 1000;
    let found = file.read(&Progress::default()).unwrap();
    assert_eq!(found.rows, 5002);
    let codes: Vec<&str> = (0..found.rows).filter_map(|r| found.columns[0].text(r)).collect();
    assert_eq!((codes[0], codes[4999], codes[5000], codes[5001]), ("0000", "0099", "refused", "0099"), "zeros in front are kept");
    assert_eq!((found.columns[1].number(4999), found.columns[1].nothing()), (4999.0, 1));

    let found = import("stray", &text, &Options::default());
    assert!(found.notes[0].contains("code has “refused”"), "{:?}", found.notes);
    let found = import("stray", &text, &Options { missing_words: Some(vec!["refused".into(), "NA".into()]), ..Options::default() });
    assert_eq!((found.columns[0].number(4999), found.columns[0].nothing()), (99.0, 1), "told that it is no answer, it is a column of numbers");
}

#[test]
fn true_and_false_become_numbers() {
    let found = import("logical", "a,b\nTRUE,yes\nFALSE,no\nNA,yes\n", &Options::default());
    assert_eq!(shown(&found), ["a|b", "1|“yes”", "0|“no”", "_|“yes”"]);
    assert_eq!(found.variables[0].labels[1].label, "True");
    assert_eq!((found.variables[0].scale, found.variables[1].scale), (Scale::Binary, Scale::Categorical));
}

#[test]
fn trouble_is_explained() {
    let folder = Folder::new("trouble");
    let problem = |bytes: &[u8], options: Options| read(&folder.file(bytes), &options, &Progress::default()).unwrap_err();
    assert!(problem(b"", Options::default()).contains("empty"));
    assert!(problem(b"\n \n", Options::default()).contains("empty"));
    assert!(problem(b"a,b\n", Options::default()).contains("no answers"));
    assert!(problem(b"%PDF-1.7\n\x00\x01\x02\x03 1 0 obj", Options::default()).contains("isn't a text file"));
    assert!(problem(b"a\n1\n", Options { encoding: Some("klingon".into()), ..Options::default() }).contains("klingon"));
    let none = read(&folder.0.join("none.csv"), &Options::default(), &Progress::default()).unwrap_err();
    assert!(none.contains("There is no file"), "{none}");
    let stopped = Progress::default();
    stopped.stop();
    assert!(read(&folder.file("a\n1\n"), &Options::default(), &stopped).unwrap_err().contains("cancelled"));
}

/// Numbers that look random and are always the same.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides) as usize
    }
}

/// However the file is cut into blocks, the outcome is that of reading it from
/// start to end.
#[test]
fn blocks_change_nothing() {
    const CELLS: [&str; 24] = [
        "",
        "1",
        "2",
        "-7",
        "3.5",
        "300",
        "70000",
        "1e-3",
        "NA",
        " 5 ",
        "x",
        "word",
        "\"q\"",
        "\"a,b\"",
        "\"a\nb\"",
        "\"say \"\"hi\"\"\"",
        "\"\"",
        "\"4\"",
        "  \"8\" ",
        "é",
        "\"\n\"",
        "\"x\r\n,\"",
        "0.1",
        "12",
    ];
    // Quotes without a partner, now and then.
    const LONE: [&str; 6] = ["5\"", "\"open", "a\"b", "\"\"\"", "\"a\"b", "it\"s,\"so"];
    let folder = Folder::new("blocks");
    let mut dice = Dice(20);
    let mut careful = 0;
    for round in 0..600 {
        let columns = 1 + dice.roll(5);
        let kinds: Vec<usize> = (0..columns).map(|_| dice.roll(3)).collect();
        let lone = round % 3 == 0;
        let mut text: String = (0..columns).map(|c| format!("n{c}")).collect::<Vec<_>>().join(",") + "\n";
        for _ in 0..1 + dice.roll(80) {
            let width = if dice.roll(12) == 0 { 1 + dice.roll(columns as u64 + 2) } else { columns };
            let cells: Vec<&str> = (0..width)
                .map(|c| match kinds.get(c) {
                    _ if lone && dice.roll(25) == 0 => LONE[dice.roll(6)],
                    Some(0) => CELLS[dice.roll(10)],
                    _ => CELLS[dice.roll(24)],
                })
                .collect();
            text += &cells.join(",");
            text += if dice.roll(4) == 0 { "\r\n" } else { "\n" };
            if dice.roll(15) == 0 {
                text += "\n";
            }
        }
        if dice.roll(2) == 0 {
            text.pop();
        }
        let path = folder.file(&text);
        let options = Options { separator: Some(Separator::Comma), names_row: Some(1), ..Options::default() };
        let mut file = TextFile::open(&path, &options).unwrap();
        file.block = 8 + dice.roll(300);
        let width = file.header.names.len();
        let found = file.read(&Progress::default()).unwrap();

        let (rows, _) = first_rows((text.clone() + "\n").as_bytes(), b',', usize::MAX);
        let rows: Vec<&Vec<String>> = rows[1..].iter().filter(|r| r.iter().any(|c| !c.is_empty())).collect();
        assert_eq!(found.rows, rows.len(), "round {round}, blocks of {}:\n{text}", file.block);
        for (c, column) in found.columns.iter().enumerate() {
            let cells: Vec<&str> = rows.iter().map(|r| r.get(c).map_or("", String::as_str)).collect();
            let numbers = cells.iter().all(|c| file.missing.holds(c.as_bytes()) || parse(c.as_bytes(), b'.').is_some());
            assert_eq!(column.is_text(), !numbers, "round {round}, column {c} of {width}:\n{text}");
            for (row, cell) in cells.iter().enumerate() {
                let missing = file.missing.holds(cell.as_bytes());
                if numbers {
                    let value = parse(cell.as_bytes(), b'.').filter(|_| !missing).unwrap_or(f64::NAN);
                    assert!(value == column.number(row) || (value.is_nan() && column.number(row).is_nan()), "round {round}, row {row}, column {c}: {cell}");
                } else {
                    assert_eq!(column.text(row), (!missing).then_some(*cell), "round {round}, row {row}, column {c}:\n{text}");
                }
            }
        }
        careful += usize::from(text.contains("\"open"));
    }
    assert!(careful > 50, "lone quotes were tried as well: {careful}");
}
