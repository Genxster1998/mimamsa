//! How long Mimamsa takes over large files.
//!
//!     speed make 5000000 big.csv     makes a file of 24 columns to try
//!     speed big.csv                  times each step

use std::io::Write as _;
use std::path::Path;
use std::time::Instant;

use mimamsa_data::{
    Column, Combine, Condition, Contents, Data, Gaps, Options, Progress, Rows, SortBy, Test, Value, Written, describe_all, export, grouped, matching, preview, read, relations, sorted, store,
};

type Failure = Box<dyn std::error::Error>;

fn main() -> Result<(), Failure> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["make", rows, file] => make(rows.parse()?, Path::new(file)),
        [file] => time(Path::new(file)),
        _ => Err("Usage: speed make ROWS FILE, or speed FILE".into()),
    }
}

/// Random numbers that are the same every time.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn part(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// 18 answers from 1 to 7, a few of them missing, two whole numbers, three
/// with decimals and one text.
fn make(rows: usize, file: &Path) -> Result<(), Failure> {
    let mut dice = Dice(88_172_645_463_325_252);
    let mut out = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(file)?);
    let names: Vec<String> = (1..=18).map(|i| format!("q{i}")).collect();
    writeln!(out, "{},age,group,income,score,weight,region", names.join(","))?;
    for _ in 0..rows {
        let opinion = dice.part() * 4.0;
        for _ in 0..18 {
            if dice.next().is_multiple_of(200) { write!(out, ",")? } else { write!(out, "{},", ((opinion + dice.part() * 3.0) as u8 + 1).min(7))? }
        }
        let region = ["north", "south", "east", "west"][(dice.next() % 4) as usize];
        writeln!(out, "{},{},{:.2},{:.5},{:.4},{region}", 18 + dice.next() % 60, 1 + dice.next() % 5, dice.part() * 90_000.0, dice.part() * 2.0 - 1.0, dice.part())?;
    }
    Ok(out.flush()?)
}

fn step<T, E>(what: &str, run: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    let start = Instant::now();
    let done = run()?;
    println!("{:>9.1} ms  {what}", start.elapsed().as_secs_f64() * 1000.0);
    Ok(done)
}

fn time(file: &Path) -> Result<(), Failure> {
    println!("{} MB", grouped(std::fs::metadata(file)?.len() as usize / 1_000_000));
    let (options, progress) = (Options::default(), Progress::default());
    step("first look", || preview(file, &options))?;
    let Contents::Rows(data, notes) = step("read all of it", || read(file, &options, &progress))? else { return Err("That is a matrix.".into()) };
    println!("              {} rows, {} columns {:?}", grouped(data.rows), data.columns.len(), notes);
    let names: Vec<&str> = data.variables.iter().map(|v| v.name.as_str()).collect();
    let kept = file.with_extension("arrow");
    step("save it", || store::save(&kept, &names, &data.columns))?;
    println!("              {} MB", grouped(std::fs::metadata(&kept)?.len() as usize / 1_000_000));
    let data = Data { columns: step("open it again", || store::open(&kept))?, ..data };
    let everything = Rows::All(data.rows);
    let numbers = data.find_numbers(&[])?;
    let by = |variable: usize, descending| SortBy { variable: data.variables[variable].name.clone(), descending };
    let (first, last) = (numbers[0], numbers[numbers.len() - 1]);
    let filter = [Condition { variable: data.variables[first].name.clone(), test: Test::AtLeast, values: vec![Value::Number(4.0)] }];
    let some = step("filter by one variable", || matching(&data, &filter, &progress))?;
    println!("              {} rows left", grouped(some.len()));
    step("sort by a variable with few different answers", || sorted(&data, &everything, &[by(first, false)], &progress))?;
    step("sort by one with decimals", || sorted(&data, &everything, &[by(last, true)], &progress))?;
    step("sort by both, what is left after the filter", || sorted(&data, &some, &[by(first, false), by(last, true)], &progress))?;
    if let Some(text) = data.columns.iter().position(Column::is_text) {
        step("sort by text", || sorted(&data, &everything, &[by(text, false)], &progress))?;
    }
    step("describe all variables", || describe_all(&data, &(0..data.variables.len()).collect::<Vec<_>>(), &everything, &progress))?;
    for gaps in Gaps::ALL {
        step(&format!("correlations of {} variables, {}", numbers.len(), gaps.name().to_lowercase()), || relations(&data, &numbers, &everything, gaps, false, &progress))?;
    }
    step("average of all numbers", || data.combined(&numbers, None, Combine::Average, true, None))?;
    step("take the filtered rows out", || Ok::<_, String>(data.taken(&some)))?;
    let csv = file.with_extension("written.csv");
    step("write all of it as CSV", || export(&data, &everything, &(0..data.variables.len()).collect::<Vec<_>>(), Written::default(), &csv, &progress))?;
    std::fs::remove_file(&csv)?;
    std::fs::remove_file(&kept)?;
    Ok(())
}
