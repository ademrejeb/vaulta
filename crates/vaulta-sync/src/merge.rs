//! Merge import with explicit conflict policy.
//!
//! Policy: ids are stable. An incoming entity replaces a local one only when its
//! `updated_at` is newer. Equal timestamps with different content are a conflict
//! and the local copy wins. Nothing is auto-merged or silently dropped from the
//! archive: duplicates are reported, deletions only apply when the tombstone is
//! newer than the local entity.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use vaulta_core::duplicates;
use vaulta_core::errors::Result;
use vaulta_core::models::{Command, CommandTemplate, Workflow};
use vaulta_core::repo::VaultStore;
use vaulta_core::snapshot::{Snapshot, Tombstone};

use crate::conflicts::{Conflict, Resolution};

#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    pub dry_run: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImportReport {
    pub source_device: String,
    pub source_created_at: Option<DateTime<Utc>>,
    pub added_commands: usize,
    pub updated_commands: usize,
    pub skipped_commands: usize,
    pub added_templates: usize,
    pub updated_templates: usize,
    pub added_workflows: usize,
    pub updated_workflows: usize,
    pub added_projects: usize,
    pub updated_projects: usize,
    pub added_captures: usize,
    pub deleted_entities: usize,
    pub conflicts: Vec<Conflict>,
    pub duplicates: Vec<vaulta_core::DuplicateCandidate>,
    pub warnings: Vec<String>,
}

impl ImportReport {
    /// Fold another device's import into this report (used by `pull`).
    pub fn absorb(&mut self, other: ImportReport) {
        self.added_commands += other.added_commands;
        self.updated_commands += other.updated_commands;
        self.skipped_commands += other.skipped_commands;
        self.added_templates += other.added_templates;
        self.updated_templates += other.updated_templates;
        self.added_workflows += other.added_workflows;
        self.updated_workflows += other.updated_workflows;
        self.added_projects += other.added_projects;
        self.updated_projects += other.updated_projects;
        self.added_captures += other.added_captures;
        self.deleted_entities += other.deleted_entities;
        self.conflicts.extend(other.conflicts);
        self.duplicates.extend(other.duplicates);
        self.warnings.extend(other.warnings);
        if self.source_device.is_empty() {
            self.source_device = other.source_device;
        }
    }
}

/// Compare entity content with timestamps normalized to milliseconds (the
/// storage precision), so a re-import of the same archive is a no-op.
fn same_content<T: Serialize>(left: &T, right: &T) -> bool {
    match (serde_json::to_value(left), serde_json::to_value(right)) {
        (Ok(mut left), Ok(mut right)) => {
            normalize_timestamps(&mut left);
            normalize_timestamps(&mut right);
            left == right
        }
        _ => false,
    }
}

fn normalize_timestamps(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, entry) in map.iter_mut() {
                if key.ends_with("_at") {
                    if let Some(text) = entry.as_str() {
                        if let Ok(parsed) = DateTime::parse_from_rfc3339(text) {
                            *entry =
                                serde_json::Value::String(parsed.timestamp_millis().to_string());
                            continue;
                        }
                    }
                }
                normalize_timestamps(entry);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                normalize_timestamps(item);
            }
        }
        _ => {}
    }
}

fn differs<T: Serialize>(left: &T, right: &T) -> bool {
    !same_content(left, right)
}

/// Millisecond precision, matching storage.
fn newer(incoming: &DateTime<Utc>, local: &DateTime<Utc>) -> bool {
    incoming.timestamp_millis() > local.timestamp_millis()
}

fn same_instant(incoming: &DateTime<Utc>, local: &DateTime<Utc>) -> bool {
    incoming.timestamp_millis() == local.timestamp_millis()
}

/// Merge a snapshot into the store. With `dry_run` everything is measured but
/// nothing is written.
pub fn import_snapshot(
    store: &dyn VaultStore,
    snapshot: &Snapshot,
    options: &ImportOptions,
) -> Result<ImportReport> {
    let mut report = ImportReport {
        source_device: snapshot.device_id.clone(),
        source_created_at: Some(snapshot.created_at),
        ..ImportReport::default()
    };
    let write = !options.dry_run;
    let existing_commands = store.all_commands()?;
    let by_id: HashMap<String, Command> = existing_commands
        .iter()
        .cloned()
        .map(|command| (command.id.clone(), command))
        .collect();

    // Deletions first, so an entity that was edited after the tombstone survives.
    for tombstone in &snapshot.tombstones {
        if apply_tombstone(store, tombstone, write, &mut report)? {
            report.deleted_entities += 1;
        }
    }

    // Projects before commands, commands before workflows.
    for project in &snapshot.projects {
        let local = store.get_project_by_name(&project.name)?;
        match local {
            None => {
                if write {
                    store.upsert_project(project)?;
                }
                report.added_projects += 1;
            }
            Some(local) => {
                if newer(&project.updated_at, &local.updated_at) {
                    if write {
                        let mut updated = project.clone();
                        updated.id = local.id;
                        store.upsert_project(&updated)?;
                    }
                    report.updated_projects += 1;
                } else if differs(project, &local) {
                    report.conflicts.push(Conflict::kept_local(
                        "project",
                        &project.id,
                        &project.name,
                        project.updated_at,
                        local.updated_at,
                        same_instant(&project.updated_at, &local.updated_at),
                    ));
                }
            }
        }
    }

    for command in &snapshot.commands {
        match by_id.get(&command.id) {
            None => {
                // Report near-identical commands under a different id; never merge.
                let candidates =
                    duplicates::find_similar(&command.command, &existing_commands, 0.92, 1);
                if let Some(candidate) = candidates.into_iter().next() {
                    report.duplicates.push(candidate);
                }
                if write {
                    store.insert_command(command)?;
                }
                report.added_commands += 1;
            }
            Some(local) => {
                if newer(&command.updated_at, &local.updated_at) {
                    if write {
                        store.update_command(command)?;
                    }
                    report.updated_commands += 1;
                } else if differs(command, local) {
                    report.skipped_commands += 1;
                    report.conflicts.push(Conflict::kept_local(
                        "command",
                        &command.id,
                        &command.name,
                        command.updated_at,
                        local.updated_at,
                        same_instant(&command.updated_at, &local.updated_at),
                    ));
                } else {
                    report.skipped_commands += 1;
                }
            }
        }
    }

    let local_templates = store.list_templates()?;
    let templates_by_id: HashMap<String, CommandTemplate> = local_templates
        .into_iter()
        .map(|template| (template.id.clone(), template))
        .collect();
    for template in &snapshot.templates {
        match templates_by_id.get(&template.id) {
            None => {
                if write {
                    store.insert_template(template)?;
                }
                report.added_templates += 1;
            }
            Some(local) => {
                if newer(&template.updated_at, &local.updated_at) {
                    if write {
                        store.update_template(template)?;
                    }
                    report.updated_templates += 1;
                } else if differs(template, local) {
                    report.conflicts.push(Conflict::kept_local(
                        "template",
                        &template.id,
                        &template.name,
                        template.updated_at,
                        local.updated_at,
                        same_instant(&template.updated_at, &local.updated_at),
                    ));
                }
            }
        }
    }

    let local_workflows = store.list_workflows()?;
    let workflows_by_id: HashMap<String, Workflow> = local_workflows
        .into_iter()
        .map(|workflow| (workflow.id.clone(), workflow))
        .collect();
    for workflow in &snapshot.workflows {
        match workflows_by_id.get(&workflow.id) {
            None => {
                if write {
                    store.insert_workflow(workflow)?;
                }
                report.added_workflows += 1;
            }
            Some(local) => {
                if newer(&workflow.updated_at, &local.updated_at) {
                    if write {
                        store.update_workflow(workflow)?;
                    }
                    report.updated_workflows += 1;
                } else if differs(workflow, local) {
                    report.conflicts.push(Conflict::kept_local(
                        "workflow",
                        &workflow.id,
                        &workflow.name,
                        workflow.updated_at,
                        local.updated_at,
                        same_instant(&workflow.updated_at, &local.updated_at),
                    ));
                }
            }
        }
    }

    for capture in &snapshot.captures {
        if write {
            if store.insert_capture(capture)? {
                report.added_captures += 1;
            }
        } else {
            report.added_captures += 1;
        }
    }

    if !snapshot.settings.is_empty() {
        report.warnings.push(
            "settings are device-local and were not imported (shell, theme and capture preferences stay as they are here)"
                .to_string(),
        );
    }
    Ok(report)
}

fn apply_tombstone(
    store: &dyn VaultStore,
    tombstone: &Tombstone,
    write: bool,
    report: &mut ImportReport,
) -> Result<bool> {
    let mut deleted = false;
    match tombstone.entity.as_str() {
        "command" => {
            if let Some(local) = store.get_command(&tombstone.entity_id)? {
                if local.updated_at <= tombstone.deleted_at {
                    if write {
                        store.delete_command(&local.id)?;
                    }
                    deleted = true;
                } else {
                    report.conflicts.push(Conflict {
                        entity: "command".into(),
                        id: local.id.clone(),
                        name: local.name.clone(),
                        incoming_updated_at: tombstone.deleted_at,
                        local_updated_at: Some(local.updated_at),
                        resolution: Resolution::SkippedNewerLocal,
                    });
                }
            }
        }
        "template" => {
            if let Some(local) = store.get_template(&tombstone.entity_id)? {
                if local.updated_at <= tombstone.deleted_at {
                    if write {
                        store.delete_template(&local.id)?;
                    }
                    deleted = true;
                } else {
                    report.conflicts.push(Conflict {
                        entity: "template".into(),
                        id: local.id.clone(),
                        name: local.name.clone(),
                        incoming_updated_at: tombstone.deleted_at,
                        local_updated_at: Some(local.updated_at),
                        resolution: Resolution::SkippedNewerLocal,
                    });
                }
            }
        }
        "workflow" => {
            if let Some(local) = store.get_workflow(&tombstone.entity_id)? {
                if local.updated_at <= tombstone.deleted_at {
                    if write {
                        store.delete_workflow(&local.id)?;
                    }
                    deleted = true;
                } else {
                    report.conflicts.push(Conflict {
                        entity: "workflow".into(),
                        id: local.id.clone(),
                        name: local.name.clone(),
                        incoming_updated_at: tombstone.deleted_at,
                        local_updated_at: Some(local.updated_at),
                        resolution: Resolution::SkippedNewerLocal,
                    });
                }
            }
        }
        "project" => {
            if let Some(local) = store.get_project(&tombstone.entity_id)? {
                if local.updated_at <= tombstone.deleted_at {
                    if write {
                        store.delete_project(&local.id)?;
                    }
                    deleted = true;
                } else {
                    report.conflicts.push(Conflict {
                        entity: "project".into(),
                        id: local.id.clone(),
                        name: local.name.clone(),
                        incoming_updated_at: tombstone.deleted_at,
                        local_updated_at: Some(local.updated_at),
                        resolution: Resolution::SkippedNewerLocal,
                    });
                }
            }
        }
        "capture" => {
            if store.get_capture(&tombstone.entity_id)?.is_some() {
                if write {
                    store.delete_capture(&tombstone.entity_id)?;
                }
                deleted = true;
            }
        }
        other => report
            .warnings
            .push(format!("unknown tombstone entity `{other}` ignored")),
    }
    if write {
        store.record_tombstone(&tombstone.entity, &tombstone.entity_id)?;
    }
    Ok(deleted)
}
