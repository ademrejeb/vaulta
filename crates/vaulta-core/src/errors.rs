//! Error types shared by every Vaulta component.

use thiserror::Error;

pub type Result<T, E = VaultaError> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum VaultaError {
    #[error("{entity} not found: {id}")]
    NotFound { entity: &'static str, id: String },

    #[error("ambiguous id {id}: {candidates} matches; use a longer prefix")]
    Ambiguous { id: String, candidates: usize },

    #[error("invalid input: {0}")]
    Invalid(String),

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("storage error: {0}")]
    Storage(String),

    #[error("configuration error: {0}")]
    Config(String),

    #[error("security error: {0}")]
    Security(#[from] vaulta_security::SecurityError),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("database is read-only: cannot modify")]
    ReadOnly,
}

impl VaultaError {
    pub fn not_found(entity: &'static str, id: impl Into<String>) -> Self {
        Self::NotFound {
            entity,
            id: id.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }

    pub fn storage(error: impl std::fmt::Display) -> Self {
        Self::Storage(error.to_string())
    }

    /// Stable machine-readable code, used by `--json` output.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound { .. } => "not_found",
            Self::Ambiguous { .. } => "ambiguous",
            Self::Invalid(_) => "invalid_input",
            Self::Conflict(_) => "conflict",
            Self::Storage(_) => "storage_error",
            Self::Config(_) => "config_error",
            Self::Security(_) => "security_error",
            Self::Io(_) => "io_error",
            Self::Json(_) => "serialization_error",
            Self::ReadOnly => "read_only",
        }
    }
}
