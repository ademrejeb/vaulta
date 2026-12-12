//! Conflicting edits between devices.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    KeptLocal,
    KeptLocalAmbiguous,
    DeletedLocal,
    SkippedNewerLocal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conflict {
    pub entity: String,
    pub id: String,
    pub name: String,
    pub incoming_updated_at: DateTime<Utc>,
    pub local_updated_at: Option<DateTime<Utc>>,
    pub resolution: Resolution,
}

impl Conflict {
    pub fn kept_local(
        entity: &str,
        id: &str,
        name: &str,
        incoming: DateTime<Utc>,
        local: DateTime<Utc>,
        ambiguous: bool,
    ) -> Self {
        Self {
            entity: entity.to_string(),
            id: id.to_string(),
            name: name.to_string(),
            incoming_updated_at: incoming,
            local_updated_at: Some(local),
            resolution: if ambiguous {
                Resolution::KeptLocalAmbiguous
            } else {
                Resolution::KeptLocal
            },
        }
    }
}

/// Bumped when the archive schema changes incompatibly.
pub const ARCHIVE_FORMAT: &str = "vaulta-archive";
pub const ARCHIVE_FORMAT_VERSION: u32 = 1;
