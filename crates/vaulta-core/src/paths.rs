//! Platform-correct Vaulta paths.
//!
//! `VAULTA_HOME` overrides every location (tests and portable installs rely on
//! it). `VAULTA_DB` and `VAULTA_CONFIG` override individual files.

use std::path::{Path, PathBuf};

use crate::errors::{Result, VaultaError};

#[derive(Debug, Clone)]
pub struct Paths {
    pub base: PathBuf,
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub db_path: PathBuf,
    pub config_path: PathBuf,
    pub spool_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub capture_enabled_marker: PathBuf,
    pub capture_paused_marker: PathBuf,
    pub log_path: PathBuf,
}

impl Paths {
    pub fn resolve() -> Result<Self> {
        if let Ok(home) = std::env::var("VAULTA_HOME") {
            return Self::for_base(PathBuf::from(home));
        }
        let project =
            directories::ProjectDirs::from("dev", "vaulta", "vaulta").ok_or_else(|| {
                VaultaError::Config(
                    "cannot determine a home directory; set VAULTA_HOME explicitly".to_string(),
                )
            })?;
        Self::for_base_with(project.data_dir(), project.config_dir())
    }

    /// Every path below a single directory. Used by `VAULTA_HOME` and tests.
    pub fn for_base(base: impl Into<PathBuf>) -> Result<Self> {
        let base = base.into();
        Self::for_base_with(&base, &base)
    }

    fn for_base_with(data_dir: &Path, config_dir: &Path) -> Result<Self> {
        let base = data_dir.to_path_buf();
        let db_path = std::env::var_os("VAULTA_DB")
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("vaulta.db"));
        let config_path = std::env::var_os("VAULTA_CONFIG")
            .map(PathBuf::from)
            .unwrap_or_else(|| config_dir.join("config.toml"));
        Ok(Self {
            spool_dir: data_dir.join("spool"),
            backup_dir: data_dir.join("backups"),
            capture_enabled_marker: data_dir.join("capture.enabled"),
            capture_paused_marker: data_dir.join("capture.paused"),
            log_path: data_dir.join("vaulta.log"),
            data_dir: data_dir.to_path_buf(),
            config_dir: config_dir.to_path_buf(),
            db_path,
            config_path,
            base,
        })
    }

    pub fn ensure(&self) -> Result<()> {
        for directory in [
            &self.data_dir,
            &self.config_dir,
            &self.spool_dir,
            &self.backup_dir,
        ] {
            std::fs::create_dir_all(directory).map_err(|error| {
                VaultaError::Io(std::io::Error::new(
                    error.kind(),
                    format!("cannot create {}: {error}", directory.display()),
                ))
            })?;
        }
        Ok(())
    }

    /// Timestamped backup file for schema upgrades and `vaulta backup`.
    pub fn backup_path(&self, label: &str) -> PathBuf {
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        self.backup_dir.join(format!("vaulta-{stamp}-{label}.db"))
    }

    pub fn capture_enabled(&self) -> bool {
        self.capture_enabled_marker.exists() && !self.capture_paused_marker.exists()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_override_keeps_everything_together() {
        let temp = tempfile::tempdir().unwrap();
        std::env::set_var("VAULTA_HOME", temp.path());
        std::env::remove_var("VAULTA_DB");
        std::env::remove_var("VAULTA_CONFIG");
        let paths = Paths::resolve().unwrap();
        assert_eq!(paths.db_path, temp.path().join("vaulta.db"));
        assert_eq!(paths.config_path, temp.path().join("config.toml"));
        assert_eq!(paths.spool_dir, temp.path().join("spool"));
        std::env::remove_var("VAULTA_HOME");
    }

    #[test]
    fn ensure_creates_directories() {
        let temp = tempfile::tempdir().unwrap();
        let paths = Paths::for_base(temp.path().join("nested")).unwrap();
        paths.ensure().unwrap();
        assert!(paths.spool_dir.is_dir());
        assert!(paths.backup_dir.is_dir());
    }
}
