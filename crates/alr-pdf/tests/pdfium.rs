//! Conversão de PDFs de verdade com o PDFium.
//!
//! Precisa da biblioteca: `ALR_PDFIUM=<caminho>` ou a baixada por `scripts/fetch-pdfium.sh`
//! (em `app/src-tauri/pdfium/`). Sem ela, os testes avisam e passam sem rodar.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use alr_pdf::{PdfConverter, PdfError};

fn library() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ALR_PDFIUM") {
        return Some(PathBuf::from(path));
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src-tauri/pdfium")
        .join(PdfConverter::library_file_name());
    path.is_file().then_some(path)
}

/// O PDFium só carrega uma vez por processo.
fn converter() -> Option<&'static PdfConverter> {
    static CONVERTER: OnceLock<Option<PdfConverter>> = OnceLock::new();
    CONVERTER
        .get_or_init(|| {
            let Some(path) = library() else {
                eprintln!(
                    "PDFium não encontrado: rode scripts/fetch-pdfium.sh ou defina ALR_PDFIUM"
                );
                return None;
            };
            Some(PdfConverter::load(&path).expect("PDFium carrega"))
        })
        .as_ref()
}

/// Um texto na página: fonte (F1 Helvetica, F2 Helvetica-Bold), tamanho, x e y (a partir de baixo).
struct Text<'a>(&'a str, f32, f32, f32, &'a str);

/// Um PDF mínimo com uma página A4 por lista de textos.
fn pdf(pages: &[Vec<Text>]) -> Vec<u8> {
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        String::new(), // páginas, preenchido abaixo
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".into(),
    ];
    let mut kids = Vec::new();
    for texts in pages {
        let mut content = String::new();
        for Text(font, size, x, y, text) in texts {
            let escaped = text
                .replace('\\', "\\\\")
                .replace('(', "\\(")
                .replace(')', "\\)");
            content.push_str(&format!(
                "BT /{font} {size} Tf {x} {y} Td ({escaped}) Tj ET\n"
            ));
        }
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
        let content_id = objects.len();
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
             /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {content_id} 0 R >>"
        ));
        kids.push(format!("{} 0 R", objects.len()));
    }
    objects[1] = format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        kids.len()
    );

    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    out
}

fn write_temp(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alr-pdf-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("pasta temporária");
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("grava o PDF");
    path
}

const BODY: [&str; 6] = [
    "Systematic reviews depend on screening thousands of titles and",
    "abstracts, a task that takes reviewers many weeks of careful and",
    "repetitive work. Large language models may help with this step",
    "when their decisions are checked against human reviewers on a",
    "sample of the studies, which keeps the recall of the review high",
    "and shows where the instructions given to the model need work.",
];

#[test]
fn converts_headings_and_paragraphs() {
    let Some(converter) = converter() else {
        return;
    };
    let mut page = vec![
        Text("F2", 18.0, 72.0, 770.0, "Screening with Language Models"),
        Text("F2", 10.0, 72.0, 730.0, "Introduction"),
    ];
    for (k, line) in BODY.iter().enumerate() {
        page.push(Text("F1", 10.0, 72.0, 712.0 - 12.0 * k as f32, line));
    }
    let path = write_temp("headings.pdf", &pdf(&[page]));
    let md = converter.to_markdown(&path).expect("converte");
    assert!(
        md.starts_with("# Screening with Language Models\n\n#### Introduction\n\nSystematic reviews depend on screening thousands of titles and abstracts, a task"),
        "{md}"
    );
    assert!(md.trim_end().ends_with("need work."), "{md}");
}

#[test]
fn blank_pdf_has_no_text() {
    let Some(converter) = converter() else {
        return;
    };
    let path = write_temp("blank.pdf", &pdf(&[vec![], vec![]]));
    assert!(matches!(
        converter.to_markdown(&path),
        Err(PdfError::NoText)
    ));
}

#[test]
fn broken_file_is_unreadable() {
    let Some(converter) = converter() else {
        return;
    };
    for (name, bytes) in [
        ("broken.pdf", b"%PDF-1.4\nnot really a pdf".to_vec()),
        ("stub.pdf", b"%PDF-1.4 test".to_vec()),
        ("no-pages.pdf", pdf(&[])),
    ] {
        let path = write_temp(name, &bytes);
        assert!(
            matches!(converter.to_markdown(&path), Err(PdfError::Unreadable(_))),
            "{name}"
        );
    }
}
