use alr_store::StoreError;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("sem conexão com o servidor: {0}")]
    Network(String),

    #[error("a conta não está conectada a este servidor, ou a conexão expirou: conecte de novo em Configurações → Servidor web")]
    Unauthorized,

    #[error("o servidor não aceita esta versão do app (aceita o esquema {0:?}, o app fala o {1}); atualize o AI LitReview")]
    Incompatible(Vec<u32>, u32),

    #[error("o servidor recusou ({status} {code}): {message}")]
    Problem {
        status: u16,
        code: String,
        message: String,
        /// `uploadOffset`: bytes que o servidor já tem.
        received: Option<u64>,
    },

    #[error("login: {0}")]
    OAuth(String),

    #[error("resposta inesperada do servidor: {0}")]
    BadResponse(String),

    #[error(transparent)]
    Store(#[from] StoreError),

    #[error("erro de arquivo: {0}")]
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
