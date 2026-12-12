//! The single `VaultStore` implementation for [`SqliteStore`].
//!
//! Repository logic lives in one module per aggregate; this file is only the
//! object-safe delegation surface.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, Utc};
use vaulta_core::errors::Result;
use vaulta_core::models::{
    CaptureStatus, CapturedEntry, Command, CommandFilter, CommandTemplate, CountedName, Project,
    Risk, SearchHistoryEntry, Shell, Stats, UsageEvent, Workflow, WorkflowRun,
};
use vaulta_core::repo::{FtsHit, IntegrityReport, VaultStore};
use vaulta_core::snapshot::{Snapshot, Tombstone};

impl VaultStore for crate::SqliteStore {
    fn path(&self) -> String {
        self.path.display().to_string()
    }

    fn insert_command(&self, command: &Command) -> Result<()> {
        self.insert_command_impl(command).map_err(Into::into)
    }
    fn update_command(&self, command: &Command) -> Result<()> {
        self.update_command_impl(command).map_err(Into::into)
    }
    fn delete_command(&self, id: &str) -> Result<()> {
        self.delete_command_impl(id).map_err(Into::into)
    }
    fn get_command(&self, id: &str) -> Result<Option<Command>> {
        self.get_command_impl(id).map_err(Into::into)
    }
    fn find_command_by_prefix(&self, prefix: &str) -> Result<Command> {
        self.find_command_by_prefix_impl(prefix).map_err(Into::into)
    }
    fn list_commands(&self, filter: &CommandFilter) -> Result<Vec<Command>> {
        self.list_commands_impl(filter).map_err(Into::into)
    }
    fn all_commands(&self) -> Result<Vec<Command>> {
        self.all_commands_impl().map_err(Into::into)
    }
    fn search_candidates(&self, query: &vaulta_core::search::SearchQuery) -> Result<Vec<Command>> {
        self.search_candidates_impl(query).map_err(Into::into)
    }
    fn commands_by_ids(&self, ids: &[String]) -> Result<Vec<Command>> {
        self.commands_by_ids_impl(ids).map_err(Into::into)
    }
    fn set_favorite(&self, id: &str, favorite: bool) -> Result<()> {
        self.set_favorite_impl(id, favorite).map_err(Into::into)
    }
    fn record_usage(&self, event: &UsageEvent) -> Result<()> {
        self.record_usage_impl(event).map_err(Into::into)
    }
    fn usage_for(&self, command_id: &str, limit: usize) -> Result<Vec<UsageEvent>> {
        self.usage_for_impl(command_id, limit).map_err(Into::into)
    }
    fn recent_commands(&self, limit: usize) -> Result<Vec<Command>> {
        self.recent_commands_impl(limit).map_err(Into::into)
    }
    fn most_used_commands(&self, limit: usize) -> Result<Vec<Command>> {
        self.most_used_commands_impl(limit).map_err(Into::into)
    }
    fn stats(&self) -> Result<Stats> {
        self.stats_impl().map_err(Into::into)
    }
    fn fts_search(&self, query: &str, limit: usize) -> Result<Vec<FtsHit>> {
        self.fts_search_impl(query, limit).map_err(Into::into)
    }

    fn insert_template(&self, template: &CommandTemplate) -> Result<()> {
        self.insert_template_impl(template).map_err(Into::into)
    }
    fn update_template(&self, template: &CommandTemplate) -> Result<()> {
        self.update_template_impl(template).map_err(Into::into)
    }
    fn delete_template(&self, id: &str) -> Result<()> {
        self.delete_template_impl(id).map_err(Into::into)
    }
    fn get_template(&self, id: &str) -> Result<Option<CommandTemplate>> {
        self.get_template_impl(id).map_err(Into::into)
    }
    fn find_template_by_prefix(&self, prefix: &str) -> Result<CommandTemplate> {
        self.find_template_by_prefix_impl(prefix)
            .map_err(Into::into)
    }
    fn find_template_by_name(&self, name: &str) -> Result<Option<CommandTemplate>> {
        self.find_template_by_name_impl(name).map_err(Into::into)
    }
    fn list_templates(&self) -> Result<Vec<CommandTemplate>> {
        self.list_templates_impl().map_err(Into::into)
    }
    fn record_template_use(&self, id: &str) -> Result<()> {
        self.record_template_use_impl(id).map_err(Into::into)
    }

    fn insert_workflow(&self, workflow: &Workflow) -> Result<()> {
        self.insert_workflow_impl(workflow).map_err(Into::into)
    }
    fn update_workflow(&self, workflow: &Workflow) -> Result<()> {
        self.update_workflow_impl(workflow).map_err(Into::into)
    }
    fn delete_workflow(&self, id: &str) -> Result<()> {
        self.delete_workflow_impl(id).map_err(Into::into)
    }
    fn get_workflow(&self, id: &str) -> Result<Option<Workflow>> {
        self.get_workflow_impl(id).map_err(Into::into)
    }
    fn find_workflow_by_prefix(&self, prefix: &str) -> Result<Workflow> {
        self.find_workflow_by_prefix_impl(prefix)
            .map_err(Into::into)
    }
    fn list_workflows(&self) -> Result<Vec<Workflow>> {
        self.list_workflows_impl().map_err(Into::into)
    }
    fn insert_workflow_run(&self, run: &WorkflowRun) -> Result<()> {
        self.insert_workflow_run_impl(run).map_err(Into::into)
    }
    fn update_workflow_run(&self, run: &WorkflowRun) -> Result<()> {
        self.insert_workflow_run_impl(run).map_err(Into::into)
    }
    fn get_workflow_run(&self, id: &str) -> Result<Option<WorkflowRun>> {
        self.get_workflow_run_impl(id).map_err(Into::into)
    }
    fn list_workflow_runs(
        &self,
        workflow_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<WorkflowRun>> {
        self.list_workflow_runs_impl(workflow_id, limit)
            .map_err(Into::into)
    }

    fn upsert_project(&self, project: &Project) -> Result<()> {
        self.upsert_project_impl(project).map_err(Into::into)
    }
    fn update_project(&self, project: &Project) -> Result<()> {
        self.update_project_impl(project).map_err(Into::into)
    }
    fn delete_project(&self, id: &str) -> Result<()> {
        self.delete_project_impl(id).map_err(Into::into)
    }
    fn get_project(&self, id: &str) -> Result<Option<Project>> {
        self.get_project_impl(id).map_err(Into::into)
    }
    fn get_project_by_name(&self, name: &str) -> Result<Option<Project>> {
        self.get_project_by_name_impl(name).map_err(Into::into)
    }
    fn find_project_by_directory(&self, directory: &str) -> Result<Option<Project>> {
        self.find_project_by_directory_impl(directory)
            .map_err(Into::into)
    }
    fn list_projects(&self) -> Result<Vec<Project>> {
        self.list_projects_impl().map_err(Into::into)
    }

    fn list_tags(&self) -> Result<Vec<CountedName>> {
        self.list_tags_impl().map_err(Into::into)
    }
    fn list_technologies(&self) -> Result<Vec<CountedName>> {
        self.list_technologies_impl().map_err(Into::into)
    }
    fn list_shells_in_use(&self) -> Result<Vec<Shell>> {
        self.list_shells_in_use_impl().map_err(Into::into)
    }

    fn insert_capture(&self, entry: &CapturedEntry) -> Result<bool> {
        self.insert_capture_impl(entry).map_err(Into::into)
    }
    fn list_captures(
        &self,
        status: Option<CaptureStatus>,
        limit: usize,
    ) -> Result<Vec<CapturedEntry>> {
        self.list_captures_impl(status, limit).map_err(Into::into)
    }
    fn get_capture(&self, id: &str) -> Result<Option<CapturedEntry>> {
        self.get_capture_impl(id).map_err(Into::into)
    }
    fn find_capture_by_prefix(&self, prefix: &str) -> Result<CapturedEntry> {
        self.find_capture_by_prefix_impl(prefix).map_err(Into::into)
    }
    fn set_capture_status(
        &self,
        id: &str,
        status: CaptureStatus,
        promoted_command_id: Option<&str>,
    ) -> Result<()> {
        self.set_capture_status_impl(id, status, promoted_command_id)
            .map_err(Into::into)
    }
    fn delete_capture(&self, id: &str) -> Result<()> {
        self.delete_capture_impl(id).map_err(Into::into)
    }
    fn clear_captures(&self) -> Result<u64> {
        self.clear_captures_impl().map_err(Into::into)
    }
    fn assign_capture_project(&self, id: &str, project_id: Option<&str>) -> Result<()> {
        self.assign_capture_project_impl(id, project_id)
            .map_err(Into::into)
    }

    fn record_search(&self, query: &str, result_count: i64) -> Result<()> {
        self.record_search_impl(query, result_count)
            .map_err(Into::into)
    }
    fn recent_searches(&self, limit: usize) -> Result<Vec<SearchHistoryEntry>> {
        self.recent_searches_impl(limit).map_err(Into::into)
    }
    fn popular_searches(&self, limit: usize) -> Result<Vec<SearchHistoryEntry>> {
        self.popular_searches_impl(limit).map_err(Into::into)
    }
    fn clear_search_history(&self) -> Result<u64> {
        self.clear_search_history_impl().map_err(Into::into)
    }

    fn get_setting(&self, key: &str) -> Result<Option<String>> {
        self.get_setting_impl(key).map_err(Into::into)
    }
    fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.set_setting_impl(key, value).map_err(Into::into)
    }
    fn delete_setting(&self, key: &str) -> Result<()> {
        self.delete_setting_impl(key).map_err(Into::into)
    }
    fn all_settings(&self) -> Result<BTreeMap<String, String>> {
        self.all_settings_impl().map_err(Into::into)
    }

    fn snapshot(&self, include_captures: bool) -> Result<Snapshot> {
        self.snapshot_impl(include_captures).map_err(Into::into)
    }
    fn record_tombstone(&self, entity: &str, entity_id: &str) -> Result<()> {
        self.record_tombstone_impl(entity, entity_id)
            .map_err(Into::into)
    }
    fn tombstones(&self) -> Result<Vec<Tombstone>> {
        self.tombstones_impl().map_err(Into::into)
    }
    fn clear_tombstones(&self, before: DateTime<Utc>) -> Result<u64> {
        self.clear_tombstones_impl(before).map_err(Into::into)
    }
    fn backup_to(&self, path: &Path) -> Result<()> {
        self.backup_to_impl(path).map_err(Into::into)
    }
    fn integrity_check(&self) -> Result<IntegrityReport> {
        self.integrity_check_impl().map_err(Into::into)
    }
    fn optimize(&self) -> Result<()> {
        self.optimize_impl().map_err(Into::into)
    }
    fn risk_counts(&self) -> Result<Vec<(Risk, i64)>> {
        self.risk_counts_impl().map_err(Into::into)
    }
}
