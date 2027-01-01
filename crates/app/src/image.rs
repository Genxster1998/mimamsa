//! Pictures of models, as files.

use std::path::Path;
use std::sync::Arc;

use mimamsa_model::{Model, Point};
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

/// A model as a drawing, and how large that is. It always has the light
/// colours, whatever the window has.
pub fn of_model(model: &Model, white: bool) -> (String, Point) {
    let laid_down = model.laid_down();
    let room = model.bounds_with(&laid_down).grown(EDGE);
    (model.picture_with(&|_, _| false, &laid_down).svg(room, white), room.size())
}

/// Turns drawings into files. They are SVG, with the app's own font.
pub struct Painter(usvg::Options<'static>);

impl Painter {
    /// For drawings with these letters. Where the app's font doesn't have
    /// them, those of the computer are looked through, which takes a moment.
    pub fn new(letters: &str) -> Self {
        let mut fonts = usvg::fontdb::Database::new();
        mimamsa_ui::style::TEXT_FONTS.iter().for_each(|font| fonts.load_font_data(font.to_vec()));
        if !letters.chars().all(ours) {
            fonts.load_system_fonts();
        }
        Self(usvg::Options { font_family: "Inter".into(), fontdb: Arc::new(fonts), ..usvg::Options::default() })
    }

    fn tree(&self, svg: &str) -> Result<usvg::Tree, String> {
        usvg::Tree::from_str(svg, &self.0).map_err(failed)
    }

    /// With this many pixels for each point, and how many that are in all.
    pub fn png(&self, svg: &str, scale: f32) -> Result<(Vec<u8>, [u32; 2]), String> {
        let tree = self.tree(svg)?;
        let size = tree.size();
        let scale = scale.min(MOST / size.width()).min(MOST / size.height());
        let (width, height) = ((size.width() * scale).ceil() as u32, (size.height() * scale).ceil() as u32);
        let mut pixels = tiny_skia::Pixmap::new(width, height).ok_or_else(|| failed("it is too large"))?;
        resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixels.as_mut());
        Ok((written(&pixels).map_err(failed)?, [width, height]))
    }

    fn pdf(&self, svg: &str) -> Result<Vec<u8>, String> {
        let page = svg2pdf::PageOptions { dpi: 72.0 };
        svg2pdf::to_pdf(&self.tree(svg)?, svg2pdf::ConversionOptions::default(), page).map_err(failed)
    }
}

/// As a PNG file, without transparency if nothing is transparent.
fn written(pixels: &tiny_skia::Pixmap) -> Result<Vec<u8>, png::EncodingError> {
    let opaque = pixels.pixels().iter().all(|p| p.alpha() == u8::MAX);
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, pixels.width(), pixels.height());
    encoder.set_color(if opaque { png::ColorType::Rgb } else { png::ColorType::Rgba });
    encoder.set_compression(png::Compression::Balanced);
    let colours = pixels.pixels().iter().map(|p| p.demultiply());
    let bytes: Vec<u8> = colours.flat_map(|c| [c.red(), c.green(), c.blue(), c.alpha()].into_iter().take(if opaque { 3 } else { 4 })).collect();
    encoder.write_header()?.write_image_data(&bytes)?;
    Ok(file)
}

fn failed(e: impl std::fmt::Display) -> String {
    format!("The picture couldn't be drawn: {e}")
}

/// The file, and how wide and high the picture is: in pixels for a PNG, and
/// in points otherwise.
pub fn draw((svg, size): (String, Point), kind: Image, scale: f32) -> Result<(Vec<u8>, [u32; 2]), String> {
    let points = [size.x.ceil() as u32, size.y.ceil() as u32];
    match kind {
        Image::Svg => Ok((svg.into_bytes(), points)),
        Image::Pdf => Ok((Painter::new(&svg).pdf(&svg)?, points)),
        Image::Png => Painter::new(&svg).png(&svg, scale),
    }
}

/// Whether the app's own font has this letter: Latin, Greek and Cyrillic, with
/// the arrows and signs that results are written with.
fn ours(c: char) -> bool {
    matches!(c, '\n' | ' '..='\u{52f}' | '\u{2010}'..='\u{2027}' | '←'..='↕' | '−')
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
        let (svg, size) = draw(of_model(&m, true), Image::Svg, 1.0).unwrap();
        assert!(String::from_utf8(svg).unwrap().contains("&amp;"));
        let (pdf, same) = draw(of_model(&m, true), Image::Pdf, 1.0).unwrap();
        assert!(pdf.starts_with(b"%PDF-") && size == same);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("Inter"), "words in it can be searched and copied");
        let (png, large) = draw(of_model(&m, true), Image::Png, 2.0).unwrap();
        assert!(png.starts_with(b"\x89PNG") && large[0].abs_diff(size[0] * 2) <= 2 && large[1].abs_diff(size[1] * 2) <= 2);
        assert_eq!(Image::of(Path::new("/a/b.PNG")), Ok(Image::Png));
        assert!(Image::of(Path::new("/a/b.jpg")).is_err() && Image::of(Path::new("/a/png")).is_err());
    }

    #[test]
    fn words_and_shapes_are_painted() {
        let m = model();
        let decode = |white| tiny_skia::Pixmap::decode_png(&draw(of_model(&m, white), Image::Png, 1.0).unwrap().0).unwrap();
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

    /// What results are written with is in the app's own font, so that no
    /// computer draws empty boxes instead.
    #[test]
    fn the_font_has_all_signs_of_results() {
        for c in "aŽßΩЖ→←↔↑↓−×²±–’“0".chars() {
            assert!(ours(c), "{c}");
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\" font-family=\"Inter\"><text x=\"8\" y=\"28\" font-size=\"24\">{c}</text></svg>");
            let (png, _) = Painter::new("").png(&svg, 1.0).unwrap();
            let pixels = tiny_skia::Pixmap::decode_png(&png).unwrap();
            assert!(pixels.pixels().iter().filter(|p| p.alpha() > 90).count() > 5, "{c} isn't drawn");
        }
    }
}
