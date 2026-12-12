//! Captured shell history repository.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use rusqlite::{params, Row};

use vaulta_core::errors::VaultaError;
use vaulta_core::models::{CaptureStatus, CapturedEntry, Shell};

use crate::util::{parse_time, stamp, StoreResult};

const CAPTURE_COLUMNS: &str = "id, command, shell, cwd, executed_at, captured_at, exit_code, \
     project_id, redacted, status, promoted_command_id";

fn capture_from_row(row: &Row<'_>) -> rusqlite::Result<CapturedEntry> {
    let shell: String = row.get("shell")?;
    let status: String = row.get("status")?;
    Ok(CapturedEntry {
        id: row.get("id")?,
        command: row.get("command")?,
        shell: shell.parse::<Shell>().unwrap_or(Shell::Sh),
        cwd: row.get("cwd")?,
        executed_at: parse_time(&row.get::<_, String>("executed_at")?),
        captured_at: parse_time(&row.get::<_, String>("captured_at")?),
        exit_code: row.get("exit_code")?,
        project_id: row.get("project_id")?,
        redacted: row.get::<_, i64>("redacted")? != 0,
        status: status
            .parse::<CaptureStatus>()
            .unwrap_or(CaptureStatus::New),
        promoted_command_id: row.get("promoted_command_id")?,
    })
}

fn source_hash(entry: &CapturedEntry) -> String {
    let mut hasher = DefaultHasher::new();
    entry.shell.as_str().hash(&mut hasher);
    entry.command.hash(&mut hasher);
    entry.cwd.hash(&mut hasher);
    vaulta_core::time::to_rfc3339(&entry.executed_at).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

impl crate::SqliteStore {
    pub(crate) fn insert_capture_impl(&self, entry: &CapturedEntry) -> StoreResult<bool> {
        let guard = self.lock()?;
        let changed = guard.execute(
            "INSERT INTO captured_history (id, command, source_hash, shell, cwd, executed_at, \
             captured_at, exit_code, project_id, redacted, status, promoted_command_id) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12) ON CONFLICT(source_hash) DO NOTHING",
            params![
                entry.id,
                entry.command,
                source_hash(entry),
                entry.shell.as_str(),
                entry.cwd,
                stamp(&entry.executed_at),
                stamp(&entry.captured_at),
                entry.exit_code,
                entry.project_id,
                entry.redacted as i64,
                entry.status.as_str(),
                entry.promoted_command_id,
            ],
        )?;
        Ok(changed > 0)
    }

    pub(crate) fn list_captures_impl(
        &self,
        status: Option<CaptureStatus>,
        limit: usize,
    ) -> StoreResult<Vec<CapturedEntry>> {
        let guard = self.lock()?;
        let limit_sql = if limit == 0 {
            String::new()
        } else {
            format!(" LIMIT {limit}")
        };
        let mut captures = Vec::new();
        if let Some(status) = status {
            let mut statement = guard.prepare(&format!(
                "SELECT {CAPTURE_COLUMNS} FROM captured_history WHERE status = ?1 \
                 ORDER BY executed_at DESC{limit_sql}"
            ))?;
            let rows = statement.query_map(params![status.as_str()], capture_from_row)?;
            for row in rows {
                captures.push(row?);
            }
        } else {
            let mut statement = guard.prepare(&format!(
                "SELECT {CAPTURE_COLUMNS} FROM captured_history ORDER BY executed_at DESC{limit_sql}"
            ))?;
            let rows = statement.query_map([], capture_from_row)?;
            for row in rows {
                captures.push(row?);
            }
        }
        Ok(captures)
    }

    pub(crate) fn get_capture_impl(&self, id: &str) -> StoreResult<Option<CapturedEntry>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {CAPTURE_COLUMNS} FROM captured_history WHERE id = ?1"
        ))?;
        let mut rows = statement.query_map(params![id], capture_from_row)?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    pub(crate) fn find_capture_by_prefix_impl(&self, prefix: &str) -> StoreResult<CapturedEntry> {
        if let Some(capture) = self.get_capture_impl(prefix)? {
            return Ok(capture);
        }
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {CAPTURE_COLUMNS} FROM captured_history WHERE id LIKE ?1 LIMIT 2"
        ))?;
        let rows = statement.query_map(params![format!("{prefix}%")], capture_from_row)?;
        let mut found = Vec::new();
        for row in rows {
            found.push(row?);
        }
        match found.len() {
            0 => Err(VaultaError::not_found("captured command", prefix).into()),
            1 => Ok(found.pop().expect("exactly one capture")),
            _ => Err(VaultaError::Ambiguous {
                id: prefix.to_string(),
                candidates: 2,
            }
            .into()),
        }
    }

    pub(crate) fn set_capture_status_impl(
        &self,
        id: &str,
        status: CaptureStatus,
        promoted_command_id: Option<&str>,
    ) -> StoreResult<()> {
        let guard = self.lock()?;
        let changed = guard.execute(
            "UPDATE captured_history SET status = ?2, promoted_command_id = ?3 WHERE id = ?1",
            params![id, status.as_str(), promoted_command_id],
        )?;
        if changed == 0 {
            return Err(VaultaError::not_found("captured command", id).into());
        }
        Ok(())
    }

    pub(crate) fn delete_capture_impl(&self, id: &str) -> StoreResult<()> {
        let guard = self.lock()?;
        let changed = guard.execute("DELETE FROM captured_history WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(VaultaError::not_found("captured command", id).into());
        }
        Ok(())
    }

    pub(crate) fn clear_captures_impl(&self) -> StoreResult<u64> {
        let guard = self.lock()?;
        let changed = guard.execute("DELETE FROM captured_history", [])?;
        Ok(changed as u64)
    }

    pub(crate) fn assign_capture_project_impl(
        &self,
        id: &str,
        project_id: Option<&str>,
    ) -> StoreResult<()> {
        let guard = self.lock()?;
        let changed = guard.execute(
            "UPDATE captured_history SET project_id = ?2 WHERE id = ?1",
            params![id, project_id],
        )?;
        if changed == 0 {
            return Err(VaultaError::not_found("captured command", id).into());
        }
        Ok(())
    }
}
