//! Nome e conteúdo da pasta de um projeto.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use crate::StoreError;

/// Extensão da pasta de projeto.
pub const PROJECT_EXTENSION: &str = "alrproj";

pub(crate) const DB_FILE: &str = "project.db";
const LOCK_FILE: &str = ".lock";
pub(crate) const SUBFOLDERS: &[&str] = &["pdfs", "markdown", "exports"];

/// Tamanho máximo do nome da pasta, sem a extensão (deixa folga para caminhos longos no Windows).
const MAX_FOLDER_STEM: usize = 80;

/// Nomes de dispositivo reservados no Windows, que não podem ser nome de pasta.
const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Nome de pasta para um projeto, válido no Windows e no Linux: `Minha RSL.alrproj`.
///
/// Troca caracteres proibidos por `_`, apara espaços e pontos no fim, limita o tamanho
/// e evita nomes reservados do Windows.
pub fn folder_name_for(project_name: &str) -> Result<String, StoreError> {
    let replaced: String = project_name
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(MAX_FOLDER_STEM)
        .collect();
    let stem = replaced.trim_end_matches([' ', '.']).trim_start();

    if stem.is_empty() || stem.chars().all(|c| c == '_') {
        return Err(StoreError::InvalidFolderName);
    }
    let base = stem.split('.').next().unwrap_or(stem).to_ascii_uppercase();
    let stem = if WINDOWS_RESERVED.contains(&base.as_str()) {
        format!("{stem}_")
    } else {
        stem.to_string()
    };
    Ok(format!("{stem}.{PROJECT_EXTENSION}"))
}

/// A pasta parece um projeto (tem `project.db`).
pub fn is_project_folder(path: &Path) -> bool {
    path.join(DB_FILE).is_file()
}

/// Cria a pasta nova e as subpastas. Falha se o caminho já existe.
pub(crate) fn create_layout(root: &Path) -> Result<(), StoreError> {
    if root.exists() {
        return Err(StoreError::AlreadyExists(root.to_path_buf()));
    }
    fs::create_dir_all(root)?;
    ensure_subfolders(root)
}

/// Garante as subpastas (um projeto copiado sem as pastas vazias continua abrindo).
pub(crate) fn ensure_subfolders(root: &Path) -> Result<(), StoreError> {
    for sub in SUBFOLDERS {
        fs::create_dir_all(root.join(sub))?;
    }
    Ok(())
}

/// Trava exclusiva da pasta; solta quando o `File` é descartado ou o processo termina.
#[derive(Debug)]
pub(crate) struct FolderLock {
    _file: File,
}

impl FolderLock {
    pub(crate) fn acquire(root: &Path) -> Result<Self, StoreError> {
        let path = root.join(LOCK_FILE);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(fs::TryLockError::WouldBlock) => Err(StoreError::InUse(root.to_path_buf())),
            Err(fs::TryLockError::Error(e)) => Err(StoreError::Io(e)),
        }
    }
}

pub(crate) fn db_path(root: &Path) -> PathBuf {
    root.join(DB_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_accents_and_spaces() {
        assert_eq!(
            folder_name_for("  Revisão sobre IA  ").expect("válido"),
            "Revisão sobre IA.alrproj"
        );
    }

    #[test]
    fn replaces_forbidden_characters() {
        assert_eq!(
            folder_name_for("RSL: LLM/Triagem?").expect("válido"),
            "RSL_ LLM_Triagem_.alrproj"
        );
    }

    #[test]
    fn trims_trailing_dots_and_reserved_names() {
        assert_eq!(
            folder_name_for("Projeto...").expect("válido"),
            "Projeto.alrproj"
        );
        assert_eq!(folder_name_for("con").expect("válido"), "con_.alrproj");
        assert_eq!(
            folder_name_for("COM1.txt").expect("válido"),
            "COM1.txt_.alrproj"
        );
    }

    #[test]
    fn rejects_names_without_usable_characters() {
        assert!(folder_name_for("   ").is_err());
        assert!(folder_name_for("???").is_err());
        assert!(folder_name_for("...").is_err());
    }

    #[test]
    fn limits_length() {
        let name = folder_name_for(&"a".repeat(300)).expect("válido");
        assert_eq!(name.len(), MAX_FOLDER_STEM + 1 + PROJECT_EXTENSION.len());
    }
}
