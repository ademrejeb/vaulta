//! Portable archive writing/reading: plain JSON or authenticated encryption.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use vaulta_core::errors::{Result, VaultaError};
use vaulta_core::snapshot::Snapshot;

use crate::conflicts::{ARCHIVE_FORMAT, ARCHIVE_FORMAT_VERSION};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Archive {
    pub format: String,
    pub format_version: u32,
    pub exported_at: DateTime<Utc>,
    pub snapshot: Snapshot,
}

impl Archive {
    pub fn new(snapshot: Snapshot) -> Self {
        Self {
            format: ARCHIVE_FORMAT.to_string(),
            format_version: ARCHIVE_FORMAT_VERSION,
            exported_at: Utc::now(),
            snapshot,
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.format != ARCHIVE_FORMAT {
            return Err(VaultaError::invalid(format!(
                "not a Vaulta archive (format `{}`)",
                self.format
            )));
        }
        if self.format_version > ARCHIVE_FORMAT_VERSION {
            return Err(VaultaError::invalid(format!(
                "archive format v{} is newer than this build supports (v{})",
                self.format_version, ARCHIVE_FORMAT_VERSION
            )));
        }
        if self.snapshot.format_version > vaulta_core::SNAPSHOT_FORMAT_VERSION {
            return Err(VaultaError::invalid(format!(
                "snapshot format v{} is newer than this build supports",
                self.snapshot.format_version
            )));
        }
        Ok(())
    }
}

/// Keep only commands belonging to the selected projects (and those projects).
/// Templates and workflows are knowledge that outlives a single project, so they
/// are always included; the report says so.
pub fn filter_by_projects(snapshot: &mut Snapshot, projects: &[String]) {
    let wanted: Vec<String> = projects.iter().map(|name| name.to_lowercase()).collect();
    snapshot.commands.retain(|command| {
        command
            .projects
            .iter()
            .any(|project| wanted.contains(&project.to_lowercase()))
    });
    snapshot
        .projects
        .retain(|project| wanted.contains(&project.name.to_lowercase()));
}

pub fn to_json(archive: &Archive, pretty: bool) -> Result<Vec<u8>> {
    let bytes = if pretty {
        serde_json::to_vec_pretty(archive)?
    } else {
        serde_json::to_vec(archive)?
    };
    Ok(bytes)
}

/// Parse JSON or decrypt an encrypted archive. Encrypted archives require a
/// passphrase; a wrong passphrase is reported as such, never as a parse error.
pub fn from_bytes(bytes: &[u8], passphrase: Option<&str>) -> Result<Archive> {
    let json = if vaulta_security::is_encrypted(bytes) {
        let passphrase = passphrase.ok_or_else(|| {
            VaultaError::invalid("this archive is encrypted; provide a passphrase")
        })?;
        vaulta_security::decrypt(bytes, passphrase)?
    } else {
        bytes.to_vec()
    };
    let archive: Archive = serde_json::from_slice(&json)
        .map_err(|error| VaultaError::invalid(format!("cannot read Vaulta archive: {error}")))?;
    archive.validate()?;
    Ok(archive)
}

pub fn write(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaulta_core::models::{new_id, now, Command, CommandSource, Risk};

    fn sample_snapshot() -> Snapshot {
        let mut snapshot = Snapshot::new("device-a");
        snapshot.commands.push(Command {
            id: new_id(),
            name: "Docker up".into(),
            command: "docker compose up -d".into(),
            description: String::new(),
            explanation: String::new(),
            category: "containers".into(),
            shell: None,
            cwd: None,
            env: vec![],
            example: String::new(),
            notes: String::new(),
            tags: vec!["docker".into()],
            technologies: vec!["docker".into()],
            projects: vec!["Techverse".into()],
            risk: Risk::Normal,
            source: CommandSource::Manual,
            favorite: false,
            usage_count: 1,
            created_at: now(),
            updated_at: now(),
            last_used_at: None,
        });
        snapshot
    }

    #[test]
    fn plain_round_trip() {
        let archive = Archive::new(sample_snapshot());
        let bytes = to_json(&archive, true).unwrap();
        let parsed = from_bytes(&bytes, None).unwrap();
        assert_eq!(parsed.snapshot.commands.len(), 1);
    }

    #[test]
    fn encrypted_round_trip() {
        let archive = Archive::new(sample_snapshot());
        let bytes = to_json(&archive, false).unwrap();
        let encrypted = vaulta_security::encrypt(&bytes, "passphrase").unwrap();
        assert!(vaulta_security::is_encrypted(&encrypted));
        let parsed = from_bytes(&encrypted, Some("passphrase")).unwrap();
        assert_eq!(parsed.snapshot.commands[0].name, "Docker up");
    }

    #[test]
    fn encrypted_archive_without_passphrase_is_rejected() {
        let archive = Archive::new(sample_snapshot());
        let bytes = to_json(&archive, false).unwrap();
        let encrypted = vaulta_security::encrypt(&bytes, "passphrase").unwrap();
        assert!(from_bytes(&encrypted, None).is_err());
    }

    #[test]
    fn wrong_format_is_rejected() {
        let mut archive = Archive::new(sample_snapshot());
        archive.format = "something-else".into();
        let bytes = to_json(&archive, false).unwrap();
        assert!(from_bytes(&bytes, None).is_err());
    }

    #[test]
    fn project_filter_keeps_only_selected_commands() {
        let mut snapshot = sample_snapshot();
        filter_by_projects(&mut snapshot, &["other".to_string()]);
        assert!(snapshot.commands.is_empty());
    }
}
