//! PDF → Markdown sem Python (plano, seção 3.5).
//!
//! O PDFium (biblioteca do Chromium, licença BSD/Apache) lê os caracteres de cada página com
//! posição, tamanho e estilo da fonte; [`layout`] monta o Markdown a partir deles.
//!
//! A biblioteca do PDFium é carregada em tempo de execução (`pdfium.dll` / `libpdfium.so`) e só
//! pode ser carregada uma vez por processo: crie um [`PdfConverter`] e reaproveite.

mod extract;
pub mod layout;

use std::path::Path;

use pdfium_render::prelude::Pdfium;
use pdfium_render::prelude::{PdfiumError, PdfiumInternalError};

pub use layout::{Glyph, NoText, PageGlyphs};

#[derive(Debug, thiserror::Error)]
pub enum PdfError {
    /// A biblioteca do PDFium não foi encontrada ou não abriu.
    #[error("PDFium unavailable: {0}")]
    Library(String),
    #[error("the PDF is password-protected")]
    Encrypted,
    #[error("the PDF could not be read: {0}")]
    Unreadable(String),
    /// Sem camada de texto (PDF escaneado ou só imagens).
    #[error("the PDF has no text (it may be scanned)")]
    NoText,
}

impl From<NoText> for PdfError {
    fn from(_: NoText) -> Self {
        Self::NoText
    }
}

fn load_error(err: PdfiumError) -> PdfError {
    match err {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
            PdfError::Encrypted
        }
        other => PdfError::Unreadable(other.to_string()),
    }
}

/// O conversor, com o PDFium carregado.
pub struct PdfConverter {
    pdfium: Pdfium,
}

impl PdfConverter {
    /// Carrega o PDFium do arquivo indicado (`.../pdfium.dll` ou `.../libpdfium.so`).
    pub fn load(library: &Path) -> Result<Self, PdfError> {
        let bindings = Pdfium::bind_to_library(library)
            .map_err(|e| PdfError::Library(format!("{}: {e}", library.display())))?;
        Ok(Self {
            pdfium: Pdfium::new(bindings),
        })
    }

    /// Nome do arquivo da biblioteca nesta plataforma (`pdfium.dll`, `libpdfium.so`).
    pub fn library_file_name() -> std::ffi::OsString {
        Pdfium::pdfium_platform_library_name()
    }

    /// Os caracteres de cada página.
    pub fn pages(&self, pdf: &Path) -> Result<Vec<PageGlyphs>, PdfError> {
        let document = self
            .pdfium
            .load_pdf_from_file(pdf, None)
            .map_err(load_error)?;
        document
            .pages()
            .iter()
            .map(|page| {
                extract::page_glyphs(&page).map_err(|e| PdfError::Unreadable(e.to_string()))
            })
            .collect()
    }

    /// O Markdown do PDF.
    pub fn to_markdown(&self, pdf: &Path) -> Result<String, PdfError> {
        let pages = self.pages(pdf)?;
        // Sem nenhuma página, o arquivo está quebrado (não é um PDF escaneado).
        if pages.is_empty() {
            return Err(PdfError::Unreadable("the PDF has no pages".into()));
        }
        Ok(layout::markdown(&pages)?)
    }
}
