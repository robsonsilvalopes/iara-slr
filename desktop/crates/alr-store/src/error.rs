use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("já existe um arquivo ou pasta em {0}")]
    AlreadyExists(PathBuf),

    #[error("{0} não é uma pasta de projeto do AI LitReview")]
    NotAProject(PathBuf),

    #[error("o projeto em {0} já está aberto em outra janela ou programa")]
    InUse(PathBuf),

    #[error(
        "o projeto foi criado por uma versão mais nova do AI LitReview (migração {0} desconhecida)"
    )]
    NewerVersion(i64),

    #[error("o nome do projeto não gera um nome de pasta válido")]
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

    #[error("o item não existe ou foi apagado")]
    NotFound,

    #[error("{0}")]
    NotExecutor(String),

    #[error("{0}")]
    Sync(String),

    #[error("erro de arquivo: {0}")]
    Io(#[from] std::io::Error),

    #[error("erro no banco do projeto: {0}")]
    Database(#[from] sqlx::Error),

    #[error("erro ao atualizar o banco do projeto: {0}")]
    Migration(sqlx::migrate::MigrateError),

    #[error("dado inválido no banco do projeto: {0}")]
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
