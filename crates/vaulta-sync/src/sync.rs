//! End-to-end encrypted, provider-independent sync.
//!
//! This is real and testable, not a placeholder: `push` writes an encrypted
//! snapshot of this device to the provider; `pull` decrypts every other device's
//! snapshot and merges it with explicit conflicts. A user-supplied directory is
//! the first provider — replicate it however you like, Vaulta never sees
//! plaintext outside the local machine.

use std::path::PathBuf;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use vaulta_core::errors::{Result, VaultaError};
use vaulta_core::models::new_id;
use vaulta_core::repo::VaultStore;
use vaulta_core::service::DEVICE_ID_KEY;

use crate::archive::{self, Archive};
use crate::merge::{import_snapshot, ImportOptions, ImportReport};
use crate::provider::{FilesystemProvider, SyncProvider};

pub const LAST_PUSH_KEY: &str = "sync.last_push";
pub const LAST_PULL_KEY: &str = "sync.last_pull";

#[derive(Debug, Clone)]
pub struct SyncOptions {
    pub directory: PathBuf,
    pub passphrase: String,
    pub include_captures: bool,
}

impl SyncOptions {
    pub fn new(directory: impl Into<PathBuf>, passphrase: impl Into<String>) -> Self {
        Self {
            directory: directory.into(),
            passphrase: passphrase.into(),
            include_captures: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushReport {
    pub key: String,
    pub device_id: String,
    pub commands: usize,
    pub encrypted_bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullReport {
    pub devices: Vec<String>,
    pub import: ImportReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncStatus {
    pub device_id: String,
    pub provider: String,
    pub directory: String,
    pub remote_devices: Vec<String>,
    pub last_push: Option<String>,
    pub last_pull: Option<String>,
}

pub fn device_id(store: &dyn VaultStore) -> Result<String> {
    if let Some(id) = store.get_setting(DEVICE_ID_KEY)? {
        return Ok(id);
    }
    let id = new_id();
    store.set_setting(DEVICE_ID_KEY, &id)?;
    Ok(id)
}

pub fn snapshot_key(device_id: &str) -> String {
    format!("snapshots/{device_id}.vaulta.enc")
}

fn provider_for(options: &SyncOptions) -> FilesystemProvider {
    FilesystemProvider::new(&options.directory)
}

fn check_passphrase(options: &SyncOptions) -> Result<()> {
    if options.passphrase.trim().is_empty() {
        return Err(VaultaError::invalid(
            "sync requires a passphrase; all devices must use the same one",
        ));
    }
    Ok(())
}

pub fn push(store: &dyn VaultStore, options: &SyncOptions) -> Result<PushReport> {
    check_passphrase(options)?;
    let provider = provider_for(options);
    let device = device_id(store)?;
    let snapshot = store.snapshot(options.include_captures)?;
    let command_count = snapshot.commands.len();
    let archive = Archive::new(snapshot);
    let json = archive::to_json(&archive, false)?;
    let encrypted = vaulta_security::encrypt(&json, &options.passphrase)?;
    let key = snapshot_key(&device);
    provider.put(&key, &encrypted)?;
    store.set_setting(LAST_PUSH_KEY, &Utc::now().to_rfc3339())?;
    Ok(PushReport {
        key,
        device_id: device,
        commands: command_count,
        encrypted_bytes: encrypted.len(),
    })
}

pub fn pull(store: &dyn VaultStore, options: &SyncOptions) -> Result<PullReport> {
    check_passphrase(options)?;
    let provider = provider_for(options);
    let own_device = device_id(store)?;
    let mut devices = Vec::new();
    let mut combined = ImportReport::default();

    for key in provider.list()? {
        let Some(file) = key.strip_prefix("snapshots/") else {
            continue;
        };
        let Some(remote_device) = file.strip_suffix(".vaulta.enc") else {
            continue;
        };
        if remote_device == own_device {
            continue;
        }
        let Some(bytes) = provider.get(&key)? else {
            continue;
        };
        let archive = archive::from_bytes(&bytes, Some(&options.passphrase))
            .map_err(|error| VaultaError::invalid(format!("cannot read {key}: {error}")))?;
        let report = import_snapshot(store, &archive.snapshot, &ImportOptions::default())?;
        combined.absorb(report);
        devices.push(remote_device.to_string());
    }

    store.set_setting(LAST_PULL_KEY, &Utc::now().to_rfc3339())?;
    Ok(PullReport {
        devices,
        import: combined,
    })
}

/// Push this device, then merge every other device's latest snapshot.
pub fn sync(store: &dyn VaultStore, options: &SyncOptions) -> Result<(PushReport, PullReport)> {
    let push_report = push(store, options)?;
    let pull_report = pull(store, options)?;
    Ok((push_report, pull_report))
}

pub fn status(store: &dyn VaultStore, options: &SyncOptions) -> Result<SyncStatus> {
    let provider = provider_for(options);
    let device = device_id(store)?;
    let mut remote_devices = Vec::new();
    for key in provider.list()? {
        let Some(file) = key.strip_prefix("snapshots/") else {
            continue;
        };
        let Some(remote) = file.strip_suffix(".vaulta.enc") else {
            continue;
        };
        if remote != device {
            remote_devices.push(remote.to_string());
        }
    }
    Ok(SyncStatus {
        device_id: device,
        provider: provider.name().to_string(),
        directory: options.directory.display().to_string(),
        remote_devices,
        last_push: store.get_setting(LAST_PUSH_KEY)?,
        last_pull: store.get_setting(LAST_PULL_KEY)?,
    })
}
