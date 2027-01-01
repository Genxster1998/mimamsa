//! A report as an Excel workbook: a sheet with the contents, and one for each
//! section with its tables and charts.

use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Image, Url, Workbook, Worksheet, XlsxError};

use crate::{Cell, Chosen, Column, Report, Section, Table, Tint};

/// Draws an SVG image as a PNG with this many pixels for each point.
type Png<'a> = &'a dyn Fn(&str, f32) -> Result<Vec<u8>, String>;

/// Pixels for each point, so that images are also sharp on paper.
const SHARP: f32 = 2.0;
/// More charts than this in a sheet make the file large and slow.
const CHARTS: usize = 40;

/// More letters than this can't be in the name of a sheet, with a number behind them.
const LONGEST: usize = 28;

/// A sheet that comes after the contents.
struct Sheet<'a> {
    name: String,
    title: String,
    /// What it stands below in the contents.
    group: String,
    of: Of<'a>,
}

enum Of<'a> {
    Section(&'a Section),
    /// The model with the numbers of one of several groups.
    Model(&'a Report),
}

/// A name can have 31 letters and none of a few signs, and no other sheet has the same.
fn sheets(report: &Report) -> Vec<Sheet<'_>> {
    let mut all: Vec<Sheet> = Vec::new();
    let plain = |text: &str, most: usize| text.chars().filter(|c| !r"[]:*?/\'".contains(*c)).take(most).collect::<String>();
    let mut add = |wanted: String, title: String, group: String, of| {
        let taken = |name: &str| name.eq_ignore_ascii_case("Contents") || all.iter().any(|s| s.name.eq_ignore_ascii_case(name));
        let name = if taken(&wanted) { (2..).map(|n| format!("{wanted} {n}")).find(|n| !taken(n)).unwrap_or_default() } else { wanted };
        all.push(Sheet { name, title, group, of });
    };
    for s in &report.sections {
        add(plain(&s.title, LONGEST), s.title.clone(), s.group.clone(), Of::Section(s));
    }
    for g in &report.groups {
        let of = plain(&g.name, 10);
        let named = |title: &str| format!("{}, {}", plain(title, LONGEST - 2 - of.chars().count()).trim_end(), of.trim_end());
        if g.report.has_picture() {
            add(named("Model"), format!("Model ({})", g.name), g.name.clone(), Of::Model(&g.report));
        }
        for s in &g.report.sections {
            add(named(&s.title), format!("{} ({})", s.title, g.name), g.name.clone(), Of::Section(s));
        }
    }
    all
}

/// What the sheets after the contents are called.
pub fn sheet_names(report: &Report) -> Vec<String> {
    sheets(report).into_iter().map(|s| s.name).collect()
}

struct Formats {
    title: Format,
    strong: Format,
    plain: Format,
    wrapped: Format,
    head: Format,
    head_right: Format,
    name: Format,
    number: [Format; 3],
    whole: Format,
    text: Format,
    link: Format,
}

impl Formats {
    fn new(digits: usize) -> Self {
        let number = if digits == 0 { "0".to_string() } else { format!("0.{}", "0".repeat(digits)) };
        let number = Format::new().set_num_format(number);
        let head = Format::new().set_bold().set_border_bottom(FormatBorder::Thin).set_background_color(Color::RGB(0xee_f2_f9)).set_text_wrap();
        Self {
            title: Format::new().set_bold().set_font_size(16.0),
            strong: Format::new().set_bold().set_font_size(12.0),
            plain: Format::new(),
            wrapped: Format::new().set_text_wrap().set_align(FormatAlign::Top),
            head: head.clone().set_align(FormatAlign::Bottom),
            head_right: head.set_align(FormatAlign::Bottom).set_align(FormatAlign::Right),
            name: Format::new(),
            number: [number.clone(), number.clone().set_font_color(Color::RGB(0x0b_7a_3b)), number.set_font_color(Color::RGB(0xc0_2a_2a))],
            whole: Format::new().set_num_format("#,##0"),
            text: Format::new().set_align(FormatAlign::Left),
            link: Format::new().set_font_color(Color::RGB(0x1d_4e_d8)),
        }
    }
}

/// The workbook. `digits` are shown behind the point; the cells hold all of them.
pub fn excel(report: &Report, chosen: Chosen, digits: usize, made_with: &str, png: Png) -> Result<Vec<u8>, String> {
    let trouble = |e: XlsxError| format!("The Excel file couldn't be made: {e}");
    let formats = Formats::new(digits);
    let mut book = Workbook::new();
    let sheets = sheets(report);
    contents(book.add_worksheet(), report, chosen, digits, made_with, &sheets, &formats, png)?;
    for Sheet { name, title, of, .. } in &sheets {
        let sheet = book.add_worksheet();
        let section = match of {
            Of::Section(section) => section,
            Of::Model(report) => {
                let image = png(&report.picture(chosen, digits).0, SHARP)?;
                let mut write = || -> Result<(), XlsxError> {
                    sheet.set_name(name)?;
                    sheet.set_landscape().set_print_fit_to_pages(1, 0);
                    sheet.write_with_format(0, 0, title, &formats.title)?;
                    sheet.write_url_with_format(1, 0, Url::new("internal:'Contents'!A1").set_text("Back to the contents"), &formats.link)?;
                    sheet.insert_image(3, 0, &picture(&image)?)?;
                    Ok(())
                };
                write().map_err(trouble)?;
                continue;
            }
        };
        let mut write = || -> Result<u32, XlsxError> {
            sheet.set_name(name)?;
            // Printed, all columns fit on a page.
            sheet.set_landscape().set_print_fit_to_pages(1, 0);
            sheet.write_with_format(0, 0, title, &formats.title)?;
            sheet.write_url_with_format(1, 0, Url::new("internal:'Contents'!A1").set_text("Back to the contents"), &formats.link)?;
            sheet.merge_range(2, 0, 2, 9, &section.about, &formats.wrapped)?;
            sheet.set_row_height(2, 15.0 * (section.about.chars().count() as f64 / 110.0).ceil().max(1.0))?;
            let mut row = 4;
            for table in &section.tables {
                row = write_table(sheet, row, table, &formats)? + 2;
            }
            let longest = |column: usize| section.tables.iter().filter_map(|t| t.columns.get(column)).map(|c| c.title.chars().count().min(18)).max();
            let first = section.tables.iter().flat_map(|t| &t.rows).map(|r| r.name.chars().count()).max().unwrap_or(0);
            sheet.set_column_width(0, (first as f64 + 2.0).clamp(18.0, 60.0))?;
            let texts = section.tables.iter().flat_map(|t| &t.rows).flat_map(|r| &r.cells).filter_map(|c| if let Some(Cell::Text(t)) = c { Some(t.chars().count()) } else { None }).max().unwrap_or(0);
            for column in 0..section.tables.iter().map(|t| t.columns.len()).max().unwrap_or(0) {
                sheet.set_column_width(column as u16 + 1, (longest(column).unwrap_or(0).max(texts) as f64 + 2.0).clamp(11.0, 60.0))?;
            }
            Ok(row)
        };
        let mut row = write().map_err(trouble)?;
        for chart in section.charts.iter().take(CHARTS) {
            let image = png(&chart.svg(600.0, digits), SHARP)?;
            let image = picture(&image).map_err(trouble)?;
            let high = (image.height() / f64::from(SHARP) / 20.0).ceil() as u32 + 2;
            sheet.write_with_format(row, 0, chart.title(), &formats.strong).map_err(trouble)?;
            sheet.insert_image(row + 1, 0, &image).map_err(trouble)?;
            row += high + 1;
        }
        if section.charts.len() > CHARTS {
            sheet.write_with_format(row, 0, format!("The other {} charts are in the app.", section.charts.len() - CHARTS), &formats.plain).map_err(trouble)?;
        }
    }
    book.save_to_buffer().map_err(trouble)
}

/// An image as large as it is in the window.
fn picture(png: &[u8]) -> Result<Image, XlsxError> {
    let scale = f64::from(1.0 / SHARP);
    Ok(Image::new_from_buffer(png)?.set_scale_width(scale).set_scale_height(scale))
}

#[allow(clippy::too_many_arguments)]
fn contents(sheet: &mut Worksheet, report: &Report, chosen: Chosen, digits: usize, made_with: &str, sheets: &[Sheet], formats: &Formats, png: Png) -> Result<(), String> {
    let trouble = |e: XlsxError| format!("The Excel file couldn't be made: {e}");
    let mut write = || -> Result<u32, XlsxError> {
        sheet.set_name("Contents")?;
        sheet.set_column_width(0, 34.0)?;
        sheet.write_with_format(0, 0, report.name(), &formats.title)?;
        sheet.write_with_format(1, 0, made_with, &formats.plain)?;
        let mut row = 3;
        sheet.set_landscape().set_print_fit_to_pages(1, 0);
        for note in &report.notes {
            sheet.write_with_format(row, 0, note, &formats.plain)?;
            row += 1;
        }
        row += u32::from(!report.notes.is_empty());
        let mut group = "";
        for Sheet { name, title, group: of, .. } in sheets {
            if of != group {
                row += u32::from(!group.is_empty());
                group = of;
                sheet.write_with_format(row, 0, group, &formats.strong)?;
                row += 1;
            }
            sheet.write_url_with_format(row, 0, Url::new(format!("internal:'{name}'!A1")).set_text(title), &formats.link)?;
            row += 1;
        }
        Ok(row)
    };
    write().map_err(trouble)?;
    if !report.has_picture() {
        return Ok(());
    }
    let image = png(&report.picture(chosen, digits).0, SHARP)?;
    sheet.insert_image(3, 2, &picture(&image).map_err(trouble)?).map_err(trouble)?;
    Ok(())
}

/// Writes a table and says which row comes after it.
fn write_table(sheet: &mut Worksheet, row: u32, table: &Table, formats: &Formats) -> Result<u32, XlsxError> {
    sheet.write_with_format(row, 0, &table.title, &formats.strong)?;
    let mut row = row + 1;
    if let Some(colours) = table.colours() {
        sheet.write_with_format(row, 0, colours, &formats.plain)?;
        row += 1;
    }
    sheet.write_with_format(row, 0, &table.of, &formats.head)?;
    for (c, column) in table.columns.iter().enumerate() {
        // Above its contents: numbers are on the right, words on the left.
        let words = table.rows.iter().any(|r| matches!(r.cells.get(c), Some(Some(Cell::Text(_)))));
        sheet.write_with_format(row, c as u16 + 1, &column.title, if words { &formats.head } else { &formats.head_right })?;
    }
    for (r, line) in table.rows.iter().enumerate() {
        let at = row + 1 + r as u32;
        sheet.write_with_format(at, 0, &line.name, &formats.name)?;
        for (c, (column, cell)) in table.columns.iter().zip(&line.cells).enumerate() {
            write_cell(sheet, at, c as u16 + 1, column, cell, formats)?;
        }
    }
    Ok(row + 1 + table.rows.len() as u32)
}

fn write_cell(sheet: &mut Worksheet, row: u32, at: u16, column: &Column, cell: &Option<Cell>, formats: &Formats) -> Result<(), XlsxError> {
    match cell {
        None => {}
        Some(Cell::Number(v)) if column.whole => drop(sheet.write_number_with_format(row, at, *v, &formats.whole)?),
        Some(Cell::Number(v)) => {
            let format = match column.tint(cell) {
                None => &formats.number[0],
                Some(Tint::Good) => &formats.number[1],
                Some(Tint::Bad) => &formats.number[2],
            };
            sheet.write_number_with_format(row, at, *v, format)?;
        }
        Some(Cell::Text(text)) => drop(sheet.write_with_format(row, at, text, &formats.text)?),
    }
    Ok(())
}
