//! Portable snapshot types shared by storage, export and sync.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::models::{CapturedEntry, Command, CommandTemplate, Project, Workflow};

pub const SNAPSHOT_FORMAT_VERSION: u32 = 1;

/// A device-scoped tombstone so deletions propagate instead of reappearing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tombstone {
    pub entity: String,
    pub entity_id: String,
    pub deleted_at: DateTime<Utc>,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub format_version: u32,
    pub created_at: DateTime<Utc>,
    pub device_id: String,
    pub vaulta_version: String,
    #[serde(default)]
    pub commands: Vec<Command>,
    #[serde(default)]
    pub templates: Vec<CommandTemplate>,
    #[serde(default)]
    pub workflows: Vec<Workflow>,
    #[serde(default)]
    pub projects: Vec<Project>,
    /// Captured history is excluded from export by default; sync may include it
    /// only when the user explicitly asks.
    #[serde(default)]
    pub captures: Vec<CapturedEntry>,
    #[serde(default)]
    pub tombstones: Vec<Tombstone>,
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
}

impl Snapshot {
    pub fn new(device_id: impl Into<String>) -> Self {
        Self {
            format_version: SNAPSHOT_FORMAT_VERSION,
            created_at: Utc::now(),
            device_id: device_id.into(),
            vaulta_version: env!("CARGO_PKG_VERSION").to_string(),
            commands: Vec::new(),
            templates: Vec::new(),
            workflows: Vec::new(),
            projects: Vec::new(),
            captures: Vec::new(),
            tombstones: Vec::new(),
            settings: BTreeMap::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
            && self.templates.is_empty()
            && self.workflows.is_empty()
            && self.projects.is_empty()
    }
}
