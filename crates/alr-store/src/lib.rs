//! Armazenamento de um projeto do AI LitReview.
//!
//! Um projeto é uma pasta `<nome>.alrproj` (seção 3.3 do plano):
//!
//! ```text
//! Minha RSL.alrproj/
//! ├── project.db      SQLite (WAL)
//! ├── .lock           impede abrir o mesmo projeto em duas janelas ou dois processos
//! ├── pdfs/
//! ├── markdown/
//! └── exports/
//! ```

mod error;
mod folder;
mod outbox;
mod store;
mod time;

pub use error::StoreError;
pub use folder::{folder_name_for, is_project_folder, PROJECT_EXTENSION};
pub use outbox::{OutboxEntry, OutboxOp};
pub use store::{Actor, ProjectStore, FORMAT};
