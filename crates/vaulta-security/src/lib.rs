//! Secret redaction and authenticated encryption for Vaulta archives.
//!
//! Redaction is a best-effort safeguard, not a guarantee. Encryption uses
//! Argon2id (memory-hard KDF) plus XChaCha20-Poly1305 with a random 24-byte
//! nonce per message and a versioned, magic-tagged envelope.

mod crypto;
mod redaction;

pub use crypto::{
    decrypt, decrypt_bytes, encrypt, encrypt_bytes, is_encrypted, DecryptionInfo, KdfParams,
    ENCRYPTED_MAGIC, FORMAT_VERSION,
};
pub use redaction::{RedactionReport, Redactor};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("invalid encrypted archive: {0}")]
    InvalidArchive(String),
    #[error("wrong passphrase or corrupted archive")]
    WrongPassphrase,
    #[error("key derivation failed: {0}")]
    KeyDerivation(String),
    #[error("encryption failed: {0}")]
    Encryption(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("redaction error: {0}")]
    Redaction(String),
}
