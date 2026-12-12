//! Vaulta portability: portable archives, merge import and encrypted sync.
//!
//! - Export/import: versioned JSON, optionally authenticated-encrypted.
//! - Merge: id-stable, `updated_at` newer-wins, conflicts reported, tombstones
//!   only delete older local data.
//! - Sync: provider abstraction with a filesystem provider; payloads are always
//!   encrypted before leaving the machine.

pub mod archive;
pub mod conflicts;
pub mod merge;
pub mod provider;
pub mod sync;

pub use archive::{filter_by_projects, from_bytes, to_json, Archive};
pub use conflicts::{Conflict, Resolution};
pub use merge::{import_snapshot, ImportOptions, ImportReport};
pub use provider::{FilesystemProvider, SyncProvider};
pub use sync::{
    device_id, pull, push, snapshot_key, status, sync, PullReport, PushReport, SyncOptions,
    SyncStatus, LAST_PULL_KEY, LAST_PUSH_KEY,
};
