use alr_store::StoreError;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("no connection to the server: {0}")]
    Network(String),

    #[error("the account is not connected to this server, or the connection expired: connect again in Settings → Web server")]
    Unauthorized,

    #[error("the server does not accept this version of the app (it accepts schema {0:?}, the app uses {1}); update IAra-slr")]
    Incompatible(Vec<u32>, u32),

    #[error("the server refused ({status} {code}): {message}")]
    Problem {
        status: u16,
        code: String,
        message: String,
        /// `uploadOffset`: bytes que o servidor já tem.
        received: Option<u64>,
    },

    #[error("login: {0}")]
    OAuth(String),

    #[error("unexpected answer from the server: {0}")]
    BadResponse(String),

    #[error(transparent)]
    Store(#[from] StoreError),

    #[error("file error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

impl SyncError {
    /// Código do erro no formato RFC 9457 (`problem.code`), se houver.
    pub fn code(&self) -> Option<&str> {
        match self {
            SyncError::Problem { code, .. } => Some(code),
            _ => None,
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            SyncError::Problem { status, .. } => Some(*status),
            _ => None,
        }
    }
}
