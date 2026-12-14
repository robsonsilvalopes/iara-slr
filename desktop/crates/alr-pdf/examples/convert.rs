//! Converte PDFs para Markdown, para comparar a saída com outra ferramenta.
//!
//! `cargo run -p alr-pdf --release --example convert -- <pdfium.dll|libpdfium.so> <pasta ou PDF> <pasta de saída>`

use std::path::{Path, PathBuf};
use std::time::Instant;

use alr_pdf::PdfConverter;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [library, input, output] = args.as_slice() else {
        eprintln!("uso: convert <biblioteca do PDFium> <pasta ou PDF> <pasta de saída>");
        std::process::exit(1);
    };
    let converter = PdfConverter::load(Path::new(library))?;
    let input = Path::new(input);
    let mut files: Vec<PathBuf> = if input.is_dir() {
        std::fs::read_dir(input)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")))
            .collect()
    } else {
        vec![input.to_path_buf()]
    };
    files.sort();
    std::fs::create_dir_all(output)?;
    for file in files {
        let started = Instant::now();
        let name = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        match converter.to_markdown(&file) {
            Ok(md) => {
                std::fs::write(Path::new(output).join(format!("{name}.md")), &md)?;
                println!(
                    "{name}: {} caracteres em {:.2} s",
                    md.len(),
                    started.elapsed().as_secs_f32()
                );
            }
            Err(e) => println!("{name}: erro: {e}"),
        }
    }
    Ok(())
}
