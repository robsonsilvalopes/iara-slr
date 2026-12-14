use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("a file or folder already exists at {0}")]
    AlreadyExists(PathBuf),

    #[error("{0} is not an IAra-slr project folder")]
    NotAProject(PathBuf),

    #[error("the project at {0} is already open in another window or program")]
    InUse(PathBuf),

    #[error("the project was created by a newer version of IAra-slr (unknown migration {0})")]
    NewerVersion(i64),

    #[error("the project name does not produce a valid folder name")]
    InvalidFolderName,

    #[error(transparent)]
    Validation(#[from] alr_domain::ValidationError),

    #[error(transparent)]
    Planning(#[from] alr_domain::planning::PlanningError),

    #[error(transparent)]
    Template(#[from] alr_domain::templates::TemplateError),

    #[error(transparent)]
    Framework(#[from] alr_domain::framework::FrameworkError),

    #[error(transparent)]
    Exchange(#[from] alr_domain::exchange::ExchangeError),

    #[error(transparent)]
    Study(#[from] alr_domain::studies::StudyError),

    #[error(transparent)]
    Screening(#[from] alr_domain::screening::ScreeningError),

    #[error(transparent)]
    Calibration(#[from] alr_domain::calibration::CalibrationError),

    #[error(transparent)]
    Extraction(#[from] alr_domain::extraction::ExtractionError),

    #[error(transparent)]
    Quality(#[from] alr_domain::quality::QualityError),

    #[error(transparent)]
    Prisma(#[from] alr_domain::prisma::PrismaError),

    #[error("the item does not exist or was deleted")]
    NotFound,

    #[error("{0}")]
    NotExecutor(String),

    #[error("{0}")]
    Sync(String),

    #[error("file error: {0}")]
    Io(#[from] std::io::Error),

    #[error("project database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("error updating the project database: {0}")]
    Migration(sqlx::migrate::MigrateError),

    #[error("invalid data in the project database: {0}")]
    Corrupt(String),
}

impl From<sqlx::migrate::MigrateError> for StoreError {
    fn from(err: sqlx::migrate::MigrateError) -> Self {
        match err {
            sqlx::migrate::MigrateError::VersionMissing(v) => StoreError::NewerVersion(v),
            other => StoreError::Migration(other),
        }
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(err: serde_json::Error) -> Self {
        StoreError::Corrupt(err.to_string())
    }
}
