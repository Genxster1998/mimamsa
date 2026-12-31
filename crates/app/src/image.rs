//! Pictures of models, as files.

use std::path::Path;
use std::sync::Arc;

use mimamsa_model::{Ink, Model, Shape};
use resvg::{tiny_skia, usvg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Image {
    Svg,
    Pdf,
    Png,
}

/// Pixels for each point in a PNG, if nothing else is asked for: about 300
/// for an inch when it is printed as wide as a page.
pub const PRINT: f32 = 3.0;
/// The white around it.
const EDGE: f32 = 16.0;
/// No PNG is wider or higher than this, whatever is asked for.
const MOST: f32 = 16_000.0;

impl Image {
    pub const ALL: [Self; 3] = [Self::Png, Self::Svg, Self::Pdf];

    pub fn ending(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Pdf => "pdf",
            Self::Png => "png",
        }
    }

    /// What a file with this name holds.
    pub fn of(path: &Path) -> Result<Self, String> {
        let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        Self::ALL.into_iter().find(|i| i.ending() == ending).ok_or_else(|| "The file's name has to end in .png, .svg or .pdf.".into())
    }
}

/// The file, and how wide and high the picture is: in pixels for a PNG, and
/// in points otherwise. It always has the light colours, whatever the window has.
pub fn draw(model: &Model, kind: Image, scale: f32, white: bool) -> Result<(Vec<u8>, [u32; 2]), String> {
    let picture = model.picture(&|_, _| false);
    let room = model.bounds().grown(EDGE);
    let svg = picture.svg(room, white);
    let size = room.size();
    let points = [size.x.ceil() as u32, size.y.ceil() as u32];
    if kind == Image::Svg {
        return Ok((svg.into_bytes(), points));
    }
    let failed = |e: String| format!("The picture couldn't be drawn: {e}");
    let mut fonts = usvg::fontdb::Database::new();
    mimamsa_ui::style::TEXT_FONTS.iter().for_each(|font| fonts.load_font_data(font.to_vec()));
    let other = picture.shapes.iter().any(|s| matches!(s, Shape::Text { text, ink, .. } if *ink != Ink::Beside && !text.chars().all(ours)));
    if other {
        fonts.load_system_fonts();
    }
    let options = usvg::Options { font_family: "Inter".into(), fontdb: Arc::new(fonts), ..usvg::Options::default() };
    let tree = usvg::Tree::from_str(&svg, &options).map_err(|e| failed(e.to_string()))?;
    if kind == Image::Pdf {
        let page = svg2pdf::PageOptions { dpi: 72.0 };
        let pdf = svg2pdf::to_pdf(&tree, svg2pdf::ConversionOptions::default(), page).map_err(|e| failed(e.to_string()))?;
        return Ok((pdf, points));
    }
    let scale = scale.min(MOST / size.x).min(MOST / size.y);
    let (width, height) = ((size.x * scale).ceil() as u32, (size.y * scale).ceil() as u32);
    let mut pixels = tiny_skia::Pixmap::new(width, height).ok_or_else(|| failed("it is too large".into()))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixels.as_mut());
    Ok((pixels.encode_png().map_err(|e| failed(e.to_string()))?, [width, height]))
}

/// Whether the app's own font has this letter: Latin, Greek and Cyrillic.
fn ours(c: char) -> bool {
    matches!(c, ' '..='\u{52f}' | '\u{2010}'..='\u{2027}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Model {
        let mut m = Model::default();
        m.add_construct(Some("Zufriedenheit & Glück"), &["a1".into(), "a2".into()], None).unwrap();
        m.add_construct(Some("B"), &["b1".into()], None).unwrap();
        m.connect("B", "Zufriedenheit & Glück").unwrap();
        m.arrange();
        m
    }

    #[test]
    fn each_kind_of_file_is_what_it_says() {
        let m = model();
        let (svg, size) = draw(&m, Image::Svg, 1.0, true).unwrap();
        assert!(String::from_utf8(svg).unwrap().contains("&amp;"));
        let (pdf, same) = draw(&m, Image::Pdf, 1.0, true).unwrap();
        assert!(pdf.starts_with(b"%PDF-") && size == same);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("Inter"), "words in it can be searched and copied");
        let (png, large) = draw(&m, Image::Png, 2.0, true).unwrap();
        assert!(png.starts_with(b"\x89PNG") && large[0].abs_diff(size[0] * 2) <= 2 && large[1].abs_diff(size[1] * 2) <= 2);
        assert_eq!(Image::of(Path::new("/a/b.PNG")), Ok(Image::Png));
        assert!(Image::of(Path::new("/a/b.jpg")).is_err() && Image::of(Path::new("/a/png")).is_err());
    }

    #[test]
    fn words_and_shapes_are_painted() {
        let m = model();
        let decode = |white| tiny_skia::Pixmap::decode_png(&draw(&m, Image::Png, 1.0, white).unwrap().0).unwrap();
        let (white, clear) = (decode(true), decode(false));
        assert_eq!((white.pixels()[0].alpha(), clear.pixels()[0].alpha()), (255, 0));
        // A construct's name is darker than all around it.
        let room = m.bounds().grown(EDGE);
        let place = &m.places().constructs[1];
        let dark = |x: f32, y: f32| white.pixel(x as u32, y as u32).is_some_and(|p| p.red() < 90);
        let at = place.centre - room.min;
        let letters = (0..14).flat_map(|x| (0..16).map(move |y| (x, y))).filter(|(x, y)| dark(at.x - 7.0 + *x as f32, at.y - 8.0 + *y as f32)).count();
        assert!(letters > 15, "{letters} dark pixels where the name is");
    }
}
