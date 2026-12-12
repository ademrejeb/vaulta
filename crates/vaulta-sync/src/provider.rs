//! Provider-independent transport for encrypted snapshots.
//!
//! Only a filesystem provider ships today: point it at a directory your own sync
//! tool (Syncthing, iCloud, a mounted WebDAV share, git) already replicates.
//! Payloads are encrypted before they reach the provider.

use std::path::{Path, PathBuf};

use vaulta_core::errors::{Result, VaultaError};

pub trait SyncProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn put(&self, key: &str, data: &[u8]) -> Result<()>;
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>>;
    fn list(&self) -> Result<Vec<String>>;
    fn delete(&self, key: &str) -> Result<()>;
}

/// A directory provider. The key namespace is flat enough to inspect by hand:
/// `snapshots/<device>.vaulta.enc`.
pub struct FilesystemProvider {
    root: PathBuf,
}

impl FilesystemProvider {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path_for(&self, key: &str) -> Result<PathBuf> {
        let safe = !key.is_empty()
            && !key.starts_with('/')
            && !key.contains('\\')
            && key
                .split('/')
                .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
            && key
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | '/'));
        if !safe {
            return Err(VaultaError::invalid(format!(
                "unsafe sync key `{key}`; only letters, digits, `.`, `_`, `-` and `/` are allowed"
            )));
        }
        Ok(self.root.join(key))
    }
}

impl SyncProvider for FilesystemProvider {
    fn name(&self) -> &'static str {
        "filesystem"
    }

    fn put(&self, key: &str, data: &[u8]) -> Result<()> {
        let path = self.path_for(key)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, data)?;
        std::fs::rename(&temporary, &path)?;
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        let path = self.path_for(key)?;
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn list(&self) -> Result<Vec<String>> {
        let mut keys = Vec::new();
        let snapshots = self.root.join("snapshots");
        let entries = match std::fs::read_dir(&snapshots) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(keys),
            Err(error) => return Err(error.into()),
        };
        for entry in entries.flatten() {
            if entry.path().is_file() {
                keys.push(format!("snapshots/{}", entry.file_name().to_string_lossy()));
            }
        }
        keys.sort();
        Ok(keys)
    }

    fn delete(&self, key: &str) -> Result<()> {
        let path = self.path_for(key)?;
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_get_list_delete() {
        let temp = tempfile::tempdir().unwrap();
        let provider = FilesystemProvider::new(temp.path());
        assert_eq!(provider.list().unwrap(), Vec::<String>::new());
        provider.put("snapshots/a.enc", b"data").unwrap();
        assert_eq!(
            provider.get("snapshots/a.enc").unwrap(),
            Some(b"data".to_vec())
        );
        assert_eq!(provider.list().unwrap(), vec!["snapshots/a.enc"]);
        provider.delete("snapshots/a.enc").unwrap();
        assert!(provider.get("snapshots/a.enc").unwrap().is_none());
    }

    #[test]
    fn path_traversal_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let provider = FilesystemProvider::new(temp.path());
        assert!(provider.put("../escape", b"x").is_err());
        assert!(provider.put("/absolute", b"x").is_err());
        assert!(provider.put("C:\\windows", b"x").is_err());
    }
}
