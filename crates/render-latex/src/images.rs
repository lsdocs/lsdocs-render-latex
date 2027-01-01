//! Images: what a URL names, the files in `images/`, sizes, and SVG as PNG.

use std::path::Path;
use std::sync::OnceLock;

use lsdocs_plugin_sdk::links::{UrlTarget, resolve_url};
use resvg::{tiny_skia, usvg};

use crate::escape::name;

/// How many pixels of the PNG one of an SVG becomes, each way.
const SCALE: f32 = 4.0;

/// The most pixels such a PNG has on a side.
const MOST: f32 = 8000.0;

/// The path that the image `url` of the document `from` means, in the
/// source directory. `None` if it is on another site or outside.
pub fn path(from: &str, url: &str) -> Option<String> {
    match resolve_url(url, from) {
        UrlTarget::Internal { path, .. } => path,
        UrlTarget::External | UrlTarget::Outside => None,
    }
}

/// The name in `images/` of the image at `path`. `None` if it is of no type
/// that LaTeX takes.
pub fn file(path: &str) -> Option<String> {
    let (_, extension) = path.rsplit_once('.')?;
    match extension.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "pdf" => Some(name(path)),
        "svg" => Some(format!("{}.png", name(path))),
        _ => None,
    }
}

/// Whether the file at `path` is an SVG, by its name.
pub fn is_svg(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("svg"))
}

/// A CSS length in TeX: `50%` is `0.5\linewidth`, `200px` is `150bp`.
/// `None` for one that is not a length, or that TeX has no unit for.
pub fn length(css: &str) -> Option<String> {
    let css = css.trim();
    let split = css
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(css.len());
    let (number, unit) = css.split_at(split);
    let number: f64 = number.parse().ok()?;
    let (number, unit) = match unit.trim() {
        "%" => (number / 100.0, "\\linewidth"),
        "" | "px" => (number * 0.75, "bp"),
        // CSS's points are TeX's big ones.
        "pt" => (number, "bp"),
        "em" | "rem" => (number, "em"),
        "ex" => (number, "ex"),
        "cm" => (number, "cm"),
        "mm" => (number, "mm"),
        "in" => (number, "in"),
        _ => return None,
    };
    // TeX has no length of more than 16383pt.
    (number > 0.0 && number < 500.0 || unit == "bp" && number > 0.0 && number < 10_000.0)
        .then(|| format!("{}{unit}", decimal(number)))
}

/// `n` with at most four decimals.
pub fn decimal(n: f64) -> String {
    let out = format!("{n:.4}");
    out.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `svg` as a PNG with four times its size in pixels, and its size in CSS
/// pixels. `dir` is where the images in it are relative to.
pub fn rasterize(svg: &[u8], dir: &Path) -> Result<(Vec<u8>, f32, f32), String> {
    // The system's fonts, looked for when the first text needs one.
    static FONTS: OnceLock<usvg::FontdbResolver> = OnceLock::new();
    let options = usvg::Options {
        resources_dir: Some(dir.to_owned()),
        ..usvg::Options::default()
    };
    let resolvers = usvg::Resolvers {
        font: FONTS.get_or_init(usvg::FontdbResolver::system),
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_data(svg, &options, &resolvers).map_err(|e| e.to_string())?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let scale = SCALE.min(MOST / width.max(height));
    // At least one pixel, and the size is at most MOST.
    let pixels = |length: f32| (length * scale).round().max(1.0) as u32;
    let (w, h) = (pixels(width), pixels(height));
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or("it is too large")?;
    let transform = tiny_skia::Transform::from_scale(w as f32 / width, h as f32 / height);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let png = pixmap.encode_png().map_err(|e| e.to_string())?;
    Ok((png, width, height))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(
            path("guide/a.md", "b%20c.png").as_deref(),
            Some("guide/b c.png")
        );
        assert_eq!(path("guide/a.md", "/b.png").as_deref(), Some("b.png"));
        assert_eq!(path("guide/a.md", "../../b.png"), None);
        assert_eq!(path("guide/a.md", "https://x.y/b.png"), None);
        assert_eq!(path("guide/a.md", "data:image/png;base64,AA"), None);
    }

    #[test]
    fn types() {
        for taken in ["a.png", "a.jpg", "a.JPEG", "a.pdf"] {
            assert_eq!(file(taken).as_deref(), Some(taken));
        }
        assert_eq!(file("x y/a.svg").as_deref(), Some("x=20y/a.svg.png"));
        for other in ["a.gif", "a.webp", "a"] {
            assert_eq!(file(other), None, "{other}");
        }
    }

    #[test]
    fn lengths() {
        for (css, tex) in [
            ("50%", "0.5\\linewidth"),
            ("200px", "150bp"),
            ("200", "150bp"),
            ("3em", "3em"),
            ("2ex", "2ex"),
            ("12pt", "12bp"),
            ("2.5cm", "2.5cm"),
            ("10mm", "10mm"),
            ("1in", "1in"),
        ] {
            assert_eq!(length(css).as_deref(), Some(tex), "{css}");
        }
        for none in ["auto", "", "0", "-3px", "calc(1px)", "3vw", "1e9px"] {
            assert_eq!(length(none), None, "{none}");
        }
    }

    fn size_of(png: &[u8]) -> (u32, u32) {
        let at = |i: usize| u32::from_be_bytes(png[i..i + 4].try_into().unwrap());
        (at(16), at(20))
    }

    #[test]
    fn svg_as_png() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20"/>"#;
        let (png, width, height) = rasterize(svg, Path::new("")).unwrap();
        assert_eq!((width, height), (10.0, 20.0));
        assert_eq!(size_of(&png), (40, 80));
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4000" height="10"/>"#;
        let (png, ..) = rasterize(svg, Path::new("")).unwrap();
        assert_eq!(size_of(&png), (8000, 20));
        assert!(rasterize(b"<html>", Path::new("")).is_err());
    }
}
