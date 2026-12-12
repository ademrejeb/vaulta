//! Authenticated, passphrase-based encryption for portable archives.
//!
//! Layout (newline-separated):
//! ```text
//! VAULTA-ENC-1
//! {"version":1,"kdf":{...},"cipher":"xchacha20poly1305","nonce":"…","ciphertext":"…"}
//! ```
//! The KDF is Argon2id, the AEAD is XChaCha20-Poly1305 with a fresh 24-byte
//! random nonce per archive. The magic string is authenticated as AAD.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

use crate::SecurityError;

pub const ENCRYPTED_MAGIC: &[u8] = b"VAULTA-ENC-1";
pub const FORMAT_VERSION: u32 = 1;

const CIPHER: &str = "xchacha20poly1305";
const KDF: &str = "argon2id";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;
const AAD: &[u8] = b"VAULTA-ENC-1|v1|argon2id|xchacha20poly1305";

/// Argon2id parameters recorded in the archive. Defaults follow the OWASP
/// minimum (19 MiB, 2 passes, 1 lane).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KdfParams {
    pub id: String,
    pub m_cost: u32,
    pub t_cost: u32,
    pub p_cost: u32,
    pub salt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Envelope {
    version: u32,
    kdf: KdfParams,
    cipher: String,
    nonce: String,
    ciphertext: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecryptionInfo {
    pub format_version: u32,
    pub kdf: String,
    pub cipher: String,
}

fn default_params() -> Result<Params, SecurityError> {
    Params::new(19 * 1024, 2, 1, Some(KEY_LEN))
        .map_err(|error| SecurityError::KeyDerivation(error.to_string()))
}

fn derive_key(
    passphrase: &str,
    salt: &[u8],
    params: &Params,
) -> Result<[u8; KEY_LEN], SecurityError> {
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params.clone());
    let mut key = [0u8; KEY_LEN];
    argon2
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|error| SecurityError::KeyDerivation(error.to_string()))?;
    Ok(key)
}

/// Encrypt arbitrary bytes with a passphrase.
pub fn encrypt(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>, SecurityError> {
    encrypt_bytes(plaintext, passphrase)
}

pub fn encrypt_bytes(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>, SecurityError> {
    if passphrase.trim().is_empty() {
        return Err(SecurityError::KeyDerivation(
            "passphrase cannot be empty".to_string(),
        ));
    }
    let params = default_params()?;
    let mut salt = [0u8; SALT_LEN];
    getrandom::fill(&mut salt).map_err(|error| SecurityError::KeyDerivation(error.to_string()))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce_bytes)
        .map_err(|error| SecurityError::KeyDerivation(error.to_string()))?;

    let mut key = derive_key(passphrase, &salt, &params)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key)
        .map_err(|error| SecurityError::Encryption(error.to_string()))?;
    let nonce = XNonce::try_from(&nonce_bytes[..])
        .map_err(|_| SecurityError::InvalidArchive("nonce has the wrong length".to_string()))?;
    let ciphertext = cipher
        .encrypt(
            &nonce,
            chacha20poly1305::aead::Payload {
                msg: plaintext,
                aad: AAD,
            },
        )
        .map_err(|error| SecurityError::Encryption(error.to_string()))?;
    key.fill(0);

    let envelope = Envelope {
        version: FORMAT_VERSION,
        kdf: KdfParams {
            id: KDF.to_string(),
            m_cost: params.m_cost(),
            t_cost: params.t_cost(),
            p_cost: params.p_cost(),
            salt: STANDARD.encode(salt),
        },
        cipher: CIPHER.to_string(),
        nonce: STANDARD.encode(nonce_bytes),
        ciphertext: STANDARD.encode(ciphertext),
    };
    let header = serde_json::to_vec(&envelope)?;
    let mut output = Vec::with_capacity(ENCRYPTED_MAGIC.len() + 1 + header.len());
    output.extend_from_slice(ENCRYPTED_MAGIC);
    output.push(b'\n');
    output.extend_from_slice(&header);
    Ok(output)
}

/// Decrypt an archive produced by [`encrypt`].
pub fn decrypt(payload: &[u8], passphrase: &str) -> Result<Vec<u8>, SecurityError> {
    decrypt_bytes(payload, passphrase).map(|(bytes, _)| bytes)
}

pub fn decrypt_bytes(
    payload: &[u8],
    passphrase: &str,
) -> Result<(Vec<u8>, DecryptionInfo), SecurityError> {
    let (envelope, info) = parse(payload)?;
    let params = Params::new(
        envelope.kdf.m_cost,
        envelope.kdf.t_cost,
        envelope.kdf.p_cost,
        Some(KEY_LEN),
    )
    .map_err(|error| SecurityError::InvalidArchive(format!("bad KDF parameters: {error}")))?;
    let salt = STANDARD
        .decode(&envelope.kdf.salt)
        .map_err(|_| SecurityError::InvalidArchive("salt is not valid base64".to_string()))?;
    let nonce_bytes = STANDARD
        .decode(&envelope.nonce)
        .map_err(|_| SecurityError::InvalidArchive("nonce is not valid base64".to_string()))?;
    let ciphertext = STANDARD
        .decode(&envelope.ciphertext)
        .map_err(|_| SecurityError::InvalidArchive("ciphertext is not valid base64".to_string()))?;
    if salt.len() < 8 {
        return Err(SecurityError::InvalidArchive(
            "salt is too short".to_string(),
        ));
    }
    if nonce_bytes.len() != NONCE_LEN {
        return Err(SecurityError::InvalidArchive(
            "nonce has the wrong length".to_string(),
        ));
    }

    let mut key = derive_key(passphrase, &salt, &params)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key)
        .map_err(|error| SecurityError::Encryption(error.to_string()))?;
    let nonce = XNonce::try_from(&nonce_bytes[..])
        .map_err(|_| SecurityError::InvalidArchive("nonce has the wrong length".to_string()))?;
    let plaintext = cipher
        .decrypt(
            &nonce,
            chacha20poly1305::aead::Payload {
                msg: &ciphertext,
                aad: AAD,
            },
        )
        .map_err(|_| SecurityError::WrongPassphrase)?;
    key.fill(0);
    Ok((plaintext, info))
}

fn parse(payload: &[u8]) -> Result<(Envelope, DecryptionInfo), SecurityError> {
    let magic_len = ENCRYPTED_MAGIC.len();
    if payload.len() <= magic_len + 1 || &payload[..magic_len] != ENCRYPTED_MAGIC {
        return Err(SecurityError::InvalidArchive(
            "missing VAULTA-ENC-1 header".to_string(),
        ));
    }
    if payload[magic_len] != b'\n' {
        return Err(SecurityError::InvalidArchive(
            "malformed header separator".to_string(),
        ));
    }
    let envelope: Envelope = serde_json::from_slice(&payload[magic_len + 1..])
        .map_err(|error| SecurityError::InvalidArchive(format!("bad header JSON: {error}")))?;
    if envelope.version != FORMAT_VERSION {
        return Err(SecurityError::InvalidArchive(format!(
            "unsupported format version {}",
            envelope.version
        )));
    }
    if envelope.cipher != CIPHER {
        return Err(SecurityError::InvalidArchive(format!(
            "unsupported cipher `{}`",
            envelope.cipher
        )));
    }
    if envelope.kdf.id != KDF {
        return Err(SecurityError::InvalidArchive(format!(
            "unsupported KDF `{}`",
            envelope.kdf.id
        )));
    }
    // Bound KDF cost so a hostile archive cannot exhaust memory or CPU.
    if !(8..=1_048_576).contains(&envelope.kdf.m_cost)
        || !(1..=16).contains(&envelope.kdf.t_cost)
        || !(1..=16).contains(&envelope.kdf.p_cost)
    {
        return Err(SecurityError::InvalidArchive(
            "KDF parameters outside the accepted bounds".to_string(),
        ));
    }
    let info = DecryptionInfo {
        format_version: envelope.version,
        kdf: envelope.kdf.id.clone(),
        cipher: envelope.cipher.clone(),
    };
    Ok((envelope, info))
}

/// Cheap check used when importing to decide whether a passphrase is needed.
pub fn is_encrypted(payload: &[u8]) -> bool {
    payload.len() > ENCRYPTED_MAGIC.len() && payload.starts_with(ENCRYPTED_MAGIC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_content() {
        let plaintext = b"{\"commands\":[{\"name\":\"Docker up\"}]}";
        let payload = encrypt(plaintext, "correct horse battery staple").unwrap();
        assert!(is_encrypted(&payload));
        let decrypted = decrypt(&payload, "correct horse battery staple").unwrap();
        assert_eq!(decrypted, plaintext);
    }

    #[test]
    fn wrong_passphrase_is_rejected() {
        let payload = encrypt(b"secret", "right").unwrap();
        assert!(matches!(
            decrypt(&payload, "wrong"),
            Err(SecurityError::WrongPassphrase)
        ));
    }

    #[test]
    fn tampering_is_detected() {
        let mut payload = encrypt(b"important", "passphrase").unwrap();
        let last = payload.len() - 5;
        payload[last] ^= 0x01;
        let result = decrypt(&payload, "passphrase");
        assert!(result.is_err());
    }

    #[test]
    fn nonces_are_unique_per_message() {
        let first = encrypt(b"same", "pass").unwrap();
        let second = encrypt(b"same", "pass").unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn header_is_readable_but_content_is_not() {
        let payload = encrypt(b"plain-text-marker", "pass").unwrap();
        let header = String::from_utf8_lossy(&payload);
        assert!(header.contains("argon2id"));
        assert!(header.contains("xchacha20poly1305"));
        assert!(!header.contains("plain-text-marker"));
    }

    #[test]
    fn empty_passphrase_is_rejected() {
        assert!(encrypt(b"x", "  ").is_err());
    }

    #[test]
    fn plaintext_is_not_mistaken_for_an_archive() {
        assert!(!is_encrypted(b"{\"commands\":[]}"));
    }

    #[test]
    fn absurd_kdf_cost_is_rejected() {
        let payload = encrypt(b"x", "pass").unwrap();
        let text = String::from_utf8(payload).unwrap();
        let mut value: serde_json::Value =
            serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
        value["kdf"]["m_cost"] = serde_json::json!(u32::MAX);
        let tampered = format!("{}\n{}", String::from_utf8_lossy(ENCRYPTED_MAGIC), value);
        assert!(decrypt(tampered.as_bytes(), "pass").is_err());
    }
}
