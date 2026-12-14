//! Erros devolvidos à interface: um `code` estável (traduzido pela interface) e uma
//! mensagem de detalhe para quando não houver tradução.

use alr_config::{ConfigError, SecretError};
use alr_domain::calibration::CalibrationError;
use alr_domain::exchange::ExchangeError;
use alr_domain::extraction::ExtractionError;
use alr_domain::framework::FrameworkError;
use alr_domain::planning::PlanningError;
use alr_domain::prisma::PrismaError;
use alr_domain::quality::QualityError;
use alr_domain::screening::ScreeningError;
use alr_domain::studies::StudyError;
use alr_domain::templates::TemplateError;
use alr_store::StoreError;
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: &'static str,
    pub message: String,
}

impl CommandError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn no_project() -> Self {
        Self::new("noProjectOpen", "nenhum projeto aberto")
    }
}

pub type CommandResult<T> = Result<T, CommandError>;

impl From<StoreError> for CommandError {
    fn from(err: StoreError) -> Self {
        let code = match &err {
            StoreError::AlreadyExists(_) => "alreadyExists",
            StoreError::NotAProject(_) => "notAProject",
            StoreError::InUse(_) => "projectInUse",
            StoreError::NewerVersion(_) => "newerVersion",
            StoreError::InvalidFolderName => "invalidFolderName",
            StoreError::Validation(alr_domain::ValidationError::NameRequired) => "nameRequired",
            StoreError::Validation(alr_domain::ValidationError::NameTooLong) => "nameTooLong",
            // Erros de regra de negócio: a mensagem do próprio erro já diz o que
            // corrigir, e a UI mostra err.message quando o código não tem tradução.
            StoreError::Planning(e) => match e {
                PlanningError::TextRequired => "textRequired",
                PlanningError::CustomIdTooLong => "customIdTooLong",
                PlanningError::DatabaseRequired => "databaseRequired",
                PlanningError::DatabaseTooLong => "databaseTooLong",
                PlanningError::StringRequired => "searchStringRequired",
            },
            StoreError::Template(e) => match e {
                TemplateError::NameRequired => "templateNameRequired",
                TemplateError::NameTooLong => "templateNameTooLong",
                TemplateError::TextRequired => "templateTextRequired",
            },
            StoreError::Framework(e) => match e {
                FrameworkError::UnknownFramework => "unknownFramework",
                FrameworkError::TooManyElements => "tooManyElements",
                FrameworkError::InvalidDate => "invalidDate",
                FrameworkError::DateFromRequired => "dateFromRequired",
                FrameworkError::DateToRequired => "dateToRequired",
                FrameworkError::DateOrder => "dateOrder",
            },
            StoreError::Exchange(e) => match e {
                ExchangeError::NotAnExport => "notAnExport",
                ExchangeError::NothingToImport => "nothingToImport",
            },
            StoreError::Study(e) => match e {
                StudyError::NameRequired => "studyNameRequired",
                StudyError::NameTooLong => "studyNameTooLong",
                StudyError::CustomIdTooLong => "customIdTooLong",
                StudyError::InvalidYear => "invalidYear",
                StudyError::DoiTooLong => "doiTooLong",
                StudyError::DocumentTypeTooLong => "documentTypeTooLong",
                StudyError::JournalTooLong => "journalTooLong",
                StudyError::InvalidLink => "invalidLink",
                StudyError::LinkTooLong => "linkTooLong",
            },
            StoreError::Screening(e) => match e {
                ScreeningError::NameRequired => "screeningNameRequired",
                ScreeningError::ModelRequired => "screeningModelRequired",
                ScreeningError::TemplateRequired => "screeningTemplateRequired",
                ScreeningError::InvalidTemperature => "invalidTemperature",
                ScreeningError::InvalidDate => "invalidDate",
                ScreeningError::InvalidTemplate => "invalidTemplate",
                ScreeningError::SampleRequired => "sampleRequired",
                ScreeningError::RestNotAllowed => "restNotAllowed",
                ScreeningError::InvalidFile { .. } => "invalidScreeningFile",
                ScreeningError::EffortNotAccepted { .. } => "effortNotAccepted",
            },
            StoreError::Calibration(e) => match e {
                CalibrationError::Disabled => "calibrationDisabled",
                CalibrationError::NoEligible => "noEligibleStudies",
                CalibrationError::AlreadyDrawn => "sampleAlreadyDrawn",
                CalibrationError::NoSample => "noSample",
                CalibrationError::HasScreenings => "sampleHasScreenings",
                CalibrationError::FractionNotLarger { .. } => "fractionNotLarger",
                CalibrationError::NotAConfig => "notAConfig",
                CalibrationError::BorderlineNeedsConfirmation => "borderlineNeedsConfirmation",
                CalibrationError::NotApproved { .. } => "configNotApproved",
                CalibrationError::RepeatsNeedTemperature => "repeatsNeedTemperature",
                CalibrationError::NothingToConsolidate => "nothingToConsolidate",
            },
            StoreError::Extraction(e) => match e {
                ExtractionError::FieldNameRequired => "fieldNameRequired",
                ExtractionError::FieldNameTooLong => "fieldNameTooLong",
                ExtractionError::FieldIdTooLong => "fieldIdTooLong",
                ExtractionError::FieldIdTaken { .. } => "fieldIdTaken",
                ExtractionError::NoFields => "noExtractionFields",
            },
            StoreError::Quality(e) => match e {
                QualityError::QuestionRequired => "questionRequired",
                QualityError::QuestionIdTooLong => "questionIdTooLong",
                QualityError::DimensionTooLong => "dimensionTooLong",
                QualityError::QuestionIdTaken { .. } => "questionIdTaken",
                QualityError::OptionsCount => "optionsCount",
                QualityError::ScoreOutOfRange => "scoreOutOfRange",
                QualityError::DescriptionTooLong => "descriptionTooLong",
                QualityError::DuplicateScores => "duplicateScores",
                QualityError::NoQuestions => "noQualityQuestions",
                QualityError::InvalidScore { .. } => "invalidScore",
                QualityError::JustificationTooLong => "justificationTooLong",
                QualityError::Disabled => "qualityDisabled",
            },
            StoreError::Prisma(e) => match e {
                PrismaError::NumberOutOfRange => "prismaNumberOutOfRange",
                PrismaError::ReasonsTooLong => "prismaReasonsTooLong",
            },
            StoreError::NotFound => "notFound",
            StoreError::NotExecutor(_) => "notExecutor",
            StoreError::Sync(_) => "sync",
            StoreError::Io(_) => "io",
            StoreError::Database(_) | StoreError::Migration(_) | StoreError::Corrupt(_) => {
                tracing::error!(error = %err, "erro no banco do projeto");
                "database"
            }
        };
        Self::new(code, err.to_string())
    }
}

impl From<ConfigError> for CommandError {
    fn from(err: ConfigError) -> Self {
        let code = match &err {
            ConfigError::ReviewerNameRequired => "reviewerNameRequired",
            ConfigError::InitialsTooLong => "initialsTooLong",
            ConfigError::InvalidOllamaUrl => "invalidOllamaUrl",
            ConfigError::InvalidEmail => "invalidEmail",
            ConfigError::UnsupportedLanguage(_) => "unsupportedLanguage",
            ConfigError::InvalidServerUrl => "invalidServerUrl",
            ConfigError::ServerNameRequired => "serverNameRequired",
            ConfigError::ServerExists => "serverExists",
            ConfigError::ServerNotFound => "serverNotFound",
            ConfigError::Io(_) => {
                tracing::error!(error = %err, "erro nas configurações");
                "io"
            }
        };
        Self::new(code, err.to_string())
    }
}

impl From<SecretError> for CommandError {
    fn from(err: SecretError) -> Self {
        let code = match &err {
            SecretError::Empty => "secretEmpty",
            SecretError::Unavailable(_) => "secretStoreUnavailable",
            SecretError::Other(_) => "secretStore",
        };
        tracing::warn!(error = %err, "erro no cofre de senhas");
        Self::new(code, err.to_string())
    }
}

impl From<alr_sync::SyncError> for CommandError {
    fn from(err: alr_sync::SyncError) -> Self {
        use alr_sync::SyncError;
        let code = match &err {
            SyncError::Network(_) => "syncNetwork",
            SyncError::Unauthorized => "syncUnauthorized",
            SyncError::Incompatible(..) => "syncIncompatible",
            SyncError::Problem { .. } => "syncProblem",
            SyncError::OAuth(_) => "syncLogin",
            SyncError::BadResponse(_) => "syncBadResponse",
            SyncError::Store(e) => return CommandError::from(StoreError::Sync(e.to_string())),
            SyncError::Io(_) => "io",
            SyncError::Other(_) => "sync",
        };
        tracing::warn!(error = %err, "sincronização");
        Self::new(code, err.to_string())
    }
}
