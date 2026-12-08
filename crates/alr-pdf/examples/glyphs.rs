//! Mostra as linhas de uma página como o PDFium as entrega (para depurar a montagem).
//!
//! `cargo run -p alr-pdf --example glyphs -- <biblioteca do PDFium> <PDF> <página (1..)> [texto]`

use std::path::Path;

use alr_pdf::PdfConverter;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let converter = PdfConverter::load(Path::new(&args[0]))?;
    let pages = converter.pages(Path::new(&args[1]))?;
    let page = &pages[args[2].parse::<usize>()? - 1];
    let filter = args.get(3);
    println!("página {} x {}", page.width, page.height);
    let mut line = String::new();
    let mut first: Option<&alr_pdf::Glyph> = None;
    let mut last: Option<&alr_pdf::Glyph> = None;
    for g in &page.glyphs {
        if let (Some(f), Some(l)) = (first, last) {
            if g.ch != ' ' && ((g.baseline - l.baseline).abs() > 2.0 || g.x0 < l.x0 - 1.0) {
                if filter.is_none_or(|t| line.contains(t.as_str())) {
                    println!(
                        "x {:6.1}-{:6.1} base {:6.1} size {:4.1} b{} i{} | {}",
                        f.x0, l.x1, f.baseline, f.size, f.bold as u8, f.italic as u8, line
                    );
                }
                line.clear();
                first = None;
            }
        }
        line.push(g.ch);
        if g.ch != ' ' {
            first = first.or(Some(g));
            last = Some(g);
        }
    }
    Ok(())
}
