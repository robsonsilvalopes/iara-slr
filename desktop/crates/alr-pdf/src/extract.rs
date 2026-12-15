//! Reads the characters of a page with PDFium.

use pdfium_render::prelude::{PdfFontWeight, PdfPage, PdfPageTextChar, PdfiumError};

use crate::layout::{Glyph, PageGlyphs};

/// Rotated text (stamps in the margin, like arXiv's) is left out: only horizontal text goes in.
const MAX_ANGLE: f32 = 5.0;

fn bold(c: &PdfPageTextChar, name: &str) -> bool {
    let heavy = c.font_weight().is_some_and(|w| match w {
        PdfFontWeight::Weight600
        | PdfFontWeight::Weight700Bold
        | PdfFontWeight::Weight800
        | PdfFontWeight::Weight900 => true,
        PdfFontWeight::Custom(v) => v >= 600,
        _ => false,
    });
    // The name usually says more than the weight: "Times-Bold", "NimbusRomNo9L-Medi", "CMBX10".
    let name = name.to_lowercase();
    let style = name.rsplit('+').next().unwrap_or(&name);
    heavy
        || [
            "bold", "black", "heavy", "semibold", "demi", "-medi", "cmbx", "cmb10", ",b",
        ]
        .iter()
        .any(|k| style.contains(k))
}

fn italic(c: &PdfPageTextChar, name: &str) -> bool {
    let name = name.to_lowercase();
    let style = name.rsplit('+').next().unwrap_or(&name);
    // Math fonts (CMMI) are italic, but marking every variable only gets in the way.
    if style.starts_with("cmmi") || style.contains("math") {
        return false;
    }
    c.font_is_italic()
        || ["italic", "oblique", "-it", "cmti", "cmsl", ",i"]
            .iter()
            .any(|k| style.contains(k))
}

pub(crate) fn page_glyphs(page: &PdfPage) -> Result<PageGlyphs, PdfiumError> {
    let height = page.height().value;
    let text = page.text()?;
    let chars = text.chars();
    let mut glyphs = Vec::with_capacity(chars.len());
    // The font name repeats in sequence: keep the last one to avoid reading the style again.
    let mut last_font: Option<(String, bool, bool)> = None;
    for c in chars.iter() {
        let Some(ch) = c.unicode_char() else {
            continue;
        };
        if ch.is_whitespace() {
            glyphs.push(Glyph::space());
            continue;
        }
        if c.is_generated().unwrap_or(false) || (ch.is_control() && ch != '\u{2}') {
            continue;
        }
        let angle = c.angle_degrees().unwrap_or(0.0).rem_euclid(360.0);
        if angle > MAX_ANGLE && angle < 360.0 - MAX_ANGLE {
            continue;
        }
        let Ok(bounds) = c.loose_bounds() else {
            continue;
        };
        let top = height - bounds.top().value;
        let bottom = height - bounds.bottom().value;
        let baseline = c.origin_y().map_or(bottom, |y| height - y.value);
        let mut size = c.scaled_font_size().value;
        if !(1.0..=200.0).contains(&size) {
            size = ((bottom - top) / 1.2).max(1.0);
        }
        let name = c.font_name();
        let (bold, italic) = match &last_font {
            Some((n, b, i)) if *n == name => (*b, *i),
            _ => {
                let style = (bold(&c, &name), italic(&c, &name));
                last_font = Some((name, style.0, style.1));
                style
            }
        };
        glyphs.push(Glyph {
            ch,
            x0: bounds.left().value,
            x1: bounds.right().value,
            top,
            bottom,
            baseline,
            size,
            bold,
            italic,
        });
    }
    Ok(PageGlyphs {
        width: page.width().value,
        height,
        glyphs,
    })
}
