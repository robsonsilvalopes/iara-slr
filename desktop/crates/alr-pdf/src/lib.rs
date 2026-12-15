//! PDF → Markdown without Python (plan, section 3.5).
//!
//! PDFium (Chromium's library, BSD/Apache license) reads the characters of each page with their
//! position, size, and font style; [`layout`] builds the Markdown from them.
//!
//! The PDFium library is loaded at run time (`pdfium.dll` / `libpdfium.so`) and can only be loaded
//! once per process: create one [`PdfConverter`] and reuse it.

mod extract;
pub mod layout;

use std::path::Path;

use pdfium_render::prelude::Pdfium;
use pdfium_render::prelude::{PdfiumError, PdfiumInternalError};

pub use layout::{Glyph, NoText, PageGlyphs};

#[derive(Debug, thiserror::Error)]
pub enum PdfError {
    /// The PDFium library was not found or did not open.
    #[error("PDFium unavailable: {0}")]
    Library(String),
    #[error("the PDF is password-protected")]
    Encrypted,
    #[error("the PDF could not be read: {0}")]
    Unreadable(String),
    /// No text layer (scanned PDF or only images).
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

/// The converter, with PDFium loaded.
pub struct PdfConverter {
    pdfium: Pdfium,
}

impl PdfConverter {
    /// Loads PDFium from the given file (`.../pdfium.dll` or `.../libpdfium.so`).
    pub fn load(library: &Path) -> Result<Self, PdfError> {
        let bindings = Pdfium::bind_to_library(library)
            .map_err(|e| PdfError::Library(format!("{}: {e}", library.display())))?;
        Ok(Self {
            pdfium: Pdfium::new(bindings),
        })
    }

    /// Name of the library file on this platform (`pdfium.dll`, `libpdfium.so`).
    pub fn library_file_name() -> std::ffi::OsString {
        Pdfium::pdfium_platform_library_name()
    }

    /// The characters of each page.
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

    /// The PDF's Markdown.
    pub fn to_markdown(&self, pdf: &Path) -> Result<String, PdfError> {
        let pages = self.pages(pdf)?;
        // Without any page, the file is broken (it is not a scanned PDF).
        if pages.is_empty() {
            return Err(PdfError::Unreadable("the PDF has no pages".into()));
        }
        Ok(layout::markdown(&pages)?)
    }
}
