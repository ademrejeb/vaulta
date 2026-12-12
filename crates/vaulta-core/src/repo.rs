//! Persistence contract implemented by `vaulta-storage`.
//!
//! The trait is object-safe so both interfaces can share one `Arc<dyn VaultStore>`.

use std::path::Path;

use crate::errors::Result;
use crate::models::{
    CaptureStatus, CapturedEntry, Command, CommandFilter, CommandTemplate, CountedName, Project,
    Risk, SearchHistoryEntry, Shell, Stats, UsageEvent, Workflow, WorkflowRun,
};
use crate::snapshot::{Snapshot, Tombstone};

#[derive(Debug, Clone)]
pub struct FtsHit {
    pub command_id: String,
    /// SQLite `bm25()` score; lower is better.
    pub bm25: f64,
    pub snippet: String,
}

#[derive(Debug, Clone, Default)]
pub struct IntegrityReport {
    pub ok: bool,
    pub problems: Vec<String>,
    pub db_size_bytes: u64,
    pub schema_version: i64,
    pub fts_ready: bool,
    pub foreign_keys_enabled: bool,
    pub wal_enabled: bool,
}

/// Everything the application needs from persistence. Implementations must be
/// safe to share between the UI thread and a workflow runner thread.
pub trait VaultStore: Send + Sync {
    fn path(&self) -> String;

    // ---- commands -------------------------------------------------------
    fn insert_command(&self, command: &Command) -> Result<()>;
    fn update_command(&self, command: &Command) -> Result<()>;
    fn delete_command(&self, id: &str) -> Result<()>;
    fn get_command(&self, id: &str) -> Result<Option<Command>>;
    fn find_command_by_prefix(&self, prefix: &str) -> Result<Command>;
    fn list_commands(&self, filter: &CommandFilter) -> Result<Vec<Command>>;
    fn all_commands(&self) -> Result<Vec<Command>>;
    /// Lean candidates for search: no explanation/notes/env/cwd and no
    /// relations. Applied filters are handled in SQL.
    fn search_candidates(&self, query: &crate::search::SearchQuery) -> Result<Vec<Command>>;
    /// Batch-load full commands (with tags/technologies/projects) for the final
    /// result page.
    fn commands_by_ids(&self, ids: &[String]) -> Result<Vec<Command>>;
    fn set_favorite(&self, id: &str, favorite: bool) -> Result<()>;
    fn record_usage(&self, event: &UsageEvent) -> Result<()>;
    fn usage_for(&self, command_id: &str, limit: usize) -> Result<Vec<UsageEvent>>;
    fn recent_commands(&self, limit: usize) -> Result<Vec<Command>>;
    fn most_used_commands(&self, limit: usize) -> Result<Vec<Command>>;
    fn stats(&self) -> Result<Stats>;

    // ---- search ---------------------------------------------------------
    fn fts_search(&self, query: &str, limit: usize) -> Result<Vec<FtsHit>>;

    // ---- templates ------------------------------------------------------
    fn insert_template(&self, template: &CommandTemplate) -> Result<()>;
    fn update_template(&self, template: &CommandTemplate) -> Result<()>;
    fn delete_template(&self, id: &str) -> Result<()>;
    fn get_template(&self, id: &str) -> Result<Option<CommandTemplate>>;
    fn find_template_by_prefix(&self, prefix: &str) -> Result<CommandTemplate>;
    fn find_template_by_name(&self, name: &str) -> Result<Option<CommandTemplate>>;
    fn list_templates(&self) -> Result<Vec<CommandTemplate>>;
    fn record_template_use(&self, id: &str) -> Result<()>;

    // ---- workflows ------------------------------------------------------
    fn insert_workflow(&self, workflow: &Workflow) -> Result<()>;
    fn update_workflow(&self, workflow: &Workflow) -> Result<()>;
    fn delete_workflow(&self, id: &str) -> Result<()>;
    fn get_workflow(&self, id: &str) -> Result<Option<Workflow>>;
    fn find_workflow_by_prefix(&self, prefix: &str) -> Result<Workflow>;
    fn list_workflows(&self) -> Result<Vec<Workflow>>;
    fn insert_workflow_run(&self, run: &WorkflowRun) -> Result<()>;
    fn update_workflow_run(&self, run: &WorkflowRun) -> Result<()>;
    fn get_workflow_run(&self, id: &str) -> Result<Option<WorkflowRun>>;
    fn list_workflow_runs(
        &self,
        workflow_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<WorkflowRun>>;

    // ---- projects -------------------------------------------------------
    fn upsert_project(&self, project: &Project) -> Result<()>;
    fn update_project(&self, project: &Project) -> Result<()>;
    fn delete_project(&self, id: &str) -> Result<()>;
    fn get_project(&self, id: &str) -> Result<Option<Project>>;
    fn get_project_by_name(&self, name: &str) -> Result<Option<Project>>;
    fn find_project_by_directory(&self, directory: &str) -> Result<Option<Project>>;
    fn list_projects(&self) -> Result<Vec<Project>>;

    // ---- metadata listings ----------------------------------------------
    fn list_tags(&self) -> Result<Vec<CountedName>>;
    fn list_technologies(&self) -> Result<Vec<CountedName>>;
    fn list_shells_in_use(&self) -> Result<Vec<Shell>>;

    // ---- capture --------------------------------------------------------
    /// Returns `false` when the same capture already exists (idempotent import).
    fn insert_capture(&self, entry: &CapturedEntry) -> Result<bool>;
    fn list_captures(
        &self,
        status: Option<CaptureStatus>,
        limit: usize,
    ) -> Result<Vec<CapturedEntry>>;
    fn get_capture(&self, id: &str) -> Result<Option<CapturedEntry>>;
    fn find_capture_by_prefix(&self, prefix: &str) -> Result<CapturedEntry>;
    fn set_capture_status(
        &self,
        id: &str,
        status: CaptureStatus,
        promoted_command_id: Option<&str>,
    ) -> Result<()>;
    fn delete_capture(&self, id: &str) -> Result<()>;
    fn clear_captures(&self) -> Result<u64>;
    fn assign_capture_project(&self, id: &str, project_id: Option<&str>) -> Result<()>;

    // ---- search history -------------------------------------------------
    fn record_search(&self, query: &str, result_count: i64) -> Result<()>;
    fn recent_searches(&self, limit: usize) -> Result<Vec<SearchHistoryEntry>>;
    fn popular_searches(&self, limit: usize) -> Result<Vec<SearchHistoryEntry>>;
    fn clear_search_history(&self) -> Result<u64>;

    // ---- settings -------------------------------------------------------
    fn get_setting(&self, key: &str) -> Result<Option<String>>;
    fn set_setting(&self, key: &str, value: &str) -> Result<()>;
    fn delete_setting(&self, key: &str) -> Result<()>;
    fn all_settings(&self) -> Result<std::collections::BTreeMap<String, String>>;

    // ---- portability, sync, maintenance ---------------------------------
    fn snapshot(&self, include_captures: bool) -> Result<Snapshot>;
    fn record_tombstone(&self, entity: &str, entity_id: &str) -> Result<()>;
    fn tombstones(&self) -> Result<Vec<Tombstone>>;
    fn clear_tombstones(&self, before: chrono::DateTime<chrono::Utc>) -> Result<u64>;
    fn backup_to(&self, path: &Path) -> Result<()>;
    fn integrity_check(&self) -> Result<IntegrityReport>;
    fn optimize(&self) -> Result<()>;
    /// Distinct risk levels in use, for `vaulta stats`.
    fn risk_counts(&self) -> Result<Vec<(Risk, i64)>>;
}
