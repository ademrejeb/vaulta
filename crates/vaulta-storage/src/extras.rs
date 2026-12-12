//! Predictable metadata listings, settings, portability and maintenance.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection};

use vaulta_core::models::{now, CountedName, SearchHistoryEntry, Shell};
use vaulta_core::repo::IntegrityReport;
use vaulta_core::snapshot::{Snapshot, Tombstone};

use crate::util::{command_from_row, load_command_relations, parse_time, stamp, StoreResult};

impl crate::SqliteStore {
    pub(crate) fn list_tags_impl(&self) -> StoreResult<Vec<CountedName>> {
        self.counted_names(
            "SELECT t.name, COUNT(*) AS uses FROM command_tags ct \
             JOIN tags t ON t.id = ct.tag_id GROUP BY t.name ORDER BY uses DESC, t.name",
        )
    }

    pub(crate) fn list_technologies_impl(&self) -> StoreResult<Vec<CountedName>> {
        self.counted_names(
            "SELECT t.name, COUNT(*) AS uses FROM command_technologies ct \
             JOIN technologies t ON t.id = ct.technology_id \
             GROUP BY t.name ORDER BY uses DESC, t.name",
        )
    }

    fn counted_names(&self, sql: &str) -> StoreResult<Vec<CountedName>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(sql)?;
        let rows = statement.query_map([], |row| {
            Ok(CountedName {
                name: row.get(0)?,
                count: row.get(1)?,
            })
        })?;
        let mut names = Vec::new();
        for row in rows {
            names.push(row?);
        }
        Ok(names)
    }

    pub(crate) fn list_shells_in_use_impl(&self) -> StoreResult<Vec<Shell>> {
        let guard = self.lock()?;
        let mut statement =
            guard.prepare("SELECT DISTINCT shell FROM commands WHERE shell IS NOT NULL")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut shells = Vec::new();
        for row in rows {
            if let Ok(shell) = row?.parse::<Shell>() {
                if !shells.contains(&shell) {
                    shells.push(shell);
                }
            }
        }
        Ok(shells)
    }

    pub(crate) fn record_search_impl(&self, query: &str, result_count: i64) -> StoreResult<()> {
        let guard = self.lock()?;
        guard.execute(
            "INSERT INTO search_history (query, searched_at, result_count) VALUES (?1, ?2, ?3)",
            params![query, stamp(&now()), result_count],
        )?;
        // Keep history bounded: newest 2,000 queries are plenty for suggestions.
        guard.execute(
            "DELETE FROM search_history WHERE id NOT IN \
             (SELECT id FROM search_history ORDER BY searched_at DESC LIMIT 2000)",
            [],
        )?;
        Ok(())
    }

    pub(crate) fn recent_searches_impl(
        &self,
        limit: usize,
    ) -> StoreResult<Vec<SearchHistoryEntry>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(
            "SELECT query, MAX(searched_at) AS last_at, COUNT(*) AS hits FROM search_history \
             GROUP BY query ORDER BY last_at DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit as i64], |row| {
            Ok(SearchHistoryEntry {
                query: row.get(0)?,
                searched_at: parse_time(&row.get::<_, String>(1)?),
                result_count: row.get(2)?,
            })
        })?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub(crate) fn popular_searches_impl(
        &self,
        limit: usize,
    ) -> StoreResult<Vec<SearchHistoryEntry>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(
            "SELECT query, MAX(searched_at) AS last_at, COUNT(*) AS hits FROM search_history \
             GROUP BY query ORDER BY hits DESC, last_at DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit as i64], |row| {
            Ok(SearchHistoryEntry {
                query: row.get(0)?,
                searched_at: parse_time(&row.get::<_, String>(1)?),
                result_count: row.get(2)?,
            })
        })?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub(crate) fn clear_search_history_impl(&self) -> StoreResult<u64> {
        let guard = self.lock()?;
        Ok(guard.execute("DELETE FROM search_history", [])? as u64)
    }

    pub(crate) fn get_setting_impl(&self, key: &str) -> StoreResult<Option<String>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare("SELECT value FROM settings WHERE key = ?1")?;
        let mut rows = statement.query_map(params![key], |row| row.get::<_, String>(0))?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    pub(crate) fn set_setting_impl(&self, key: &str, value: &str) -> StoreResult<()> {
        let guard = self.lock()?;
        guard.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub(crate) fn delete_setting_impl(&self, key: &str) -> StoreResult<()> {
        let guard = self.lock()?;
        guard.execute("DELETE FROM settings WHERE key = ?1", params![key])?;
        Ok(())
    }

    pub(crate) fn all_settings_impl(&self) -> StoreResult<BTreeMap<String, String>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare("SELECT key, value FROM settings ORDER BY key")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = BTreeMap::new();
        for row in rows {
            let (key, value) = row?;
            map.insert(key, value);
        }
        Ok(map)
    }

    pub(crate) fn snapshot_impl(&self, include_captures: bool) -> StoreResult<Snapshot> {
        let device_id = self
            .get_setting_impl(vaulta_core::service::DEVICE_ID_KEY)?
            .unwrap_or_else(|| "unknown-device".to_string());
        let mut snapshot = Snapshot::new(device_id);
        snapshot.commands = self.all_commands_impl()?;
        snapshot.templates = self.list_templates_impl()?;
        snapshot.workflows = self.list_workflows_impl()?;
        snapshot.projects = self.list_projects_impl()?;
        if include_captures {
            snapshot.captures = self.list_captures_impl(None, 0)?;
        }
        snapshot.settings = self.all_settings_impl()?;
        snapshot.tombstones = self.tombstones_impl()?;
        Ok(snapshot)
    }

    pub(crate) fn record_tombstone_impl(&self, entity: &str, entity_id: &str) -> StoreResult<()> {
        let guard = self.lock()?;
        let device_id: Option<String> = guard
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![vaulta_core::service::DEVICE_ID_KEY],
                |row| row.get(0),
            )
            .ok();
        guard.execute(
            "INSERT INTO tombstones (entity, entity_id, deleted_at, device_id) \
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT(entity, entity_id) DO UPDATE \
             SET deleted_at = excluded.deleted_at, device_id = excluded.device_id",
            params![
                entity,
                entity_id,
                stamp(&now()),
                device_id.unwrap_or_else(|| "unknown-device".to_string()),
            ],
        )?;
        Ok(())
    }

    pub(crate) fn tombstones_impl(&self) -> StoreResult<Vec<Tombstone>> {
        let guard = self.lock()?;
        let mut statement =
            guard.prepare("SELECT entity, entity_id, deleted_at, device_id FROM tombstones")?;
        let rows = statement.query_map([], |row| {
            Ok(Tombstone {
                entity: row.get(0)?,
                entity_id: row.get(1)?,
                deleted_at: parse_time(&row.get::<_, String>(2)?),
                device_id: row.get(3)?,
            })
        })?;
        let mut tombstones = Vec::new();
        for row in rows {
            tombstones.push(row?);
        }
        Ok(tombstones)
    }

    pub(crate) fn clear_tombstones_impl(
        &self,
        before: chrono::DateTime<chrono::Utc>,
    ) -> StoreResult<u64> {
        let guard = self.lock()?;
        let changed = guard.execute(
            "DELETE FROM tombstones WHERE deleted_at < ?1",
            params![stamp(&before)],
        )?;
        Ok(changed as u64)
    }

    pub(crate) fn backup_to_impl(&self, path: &Path) -> StoreResult<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        let guard = self.lock()?;
        let mut destination = Connection::open(path)?;
        let backup = rusqlite::backup::Backup::new(&guard, &mut destination)?;
        backup.run_to_completion(128, Duration::from_millis(5), None)?;
        Ok(())
    }

    pub(crate) fn integrity_check_impl(&self) -> StoreResult<IntegrityReport> {
        let guard = self.lock()?;
        let mut report = IntegrityReport::default();
        {
            let mut statement = guard.prepare("PRAGMA integrity_check")?;
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            for row in rows {
                let message = row?;
                if message != "ok" {
                    report.problems.push(message);
                }
            }
        }
        report.schema_version = guard
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);
        report.fts_ready = guard
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'commands_fts'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|count| count > 0)
            .unwrap_or(false);
        report.foreign_keys_enabled = guard
            .query_row("PRAGMA foreign_keys", [], |row| row.get::<_, i64>(0))
            .map(|value| value == 1)
            .unwrap_or(false);
        report.wal_enabled = guard
            .query_row("PRAGMA journal_mode", [], |row| row.get::<_, String>(0))
            .map(|mode| mode.eq_ignore_ascii_case("wal"))
            .unwrap_or(false);
        report.ok = report.problems.is_empty();
        drop(guard);
        report.db_size_bytes = std::fs::metadata(&self.path)
            .map(|meta| meta.len())
            .unwrap_or(0);
        Ok(report)
    }

    pub(crate) fn optimize_impl(&self) -> StoreResult<()> {
        let mut guard = self.lock()?;
        // Rebuild the FTS index from the source tables.
        let mut commands = Vec::new();
        {
            let mut statement = guard.prepare(&format!(
                "SELECT {} FROM commands c",
                crate::util::COMMAND_COLUMNS
            ))?;
            let rows = statement.query_map([], command_from_row)?;
            for row in rows {
                commands.push(row?);
            }
        }
        load_command_relations(&guard, &mut commands)?;
        let transaction = guard.transaction()?;
        transaction.execute("DELETE FROM commands_fts", [])?;
        for command in &commands {
            crate::util::refresh_fts(&transaction, command)?;
        }
        transaction.execute(
            "INSERT INTO commands_fts(commands_fts) VALUES('optimize')",
            [],
        )?;
        transaction.commit()?;
        guard.execute_batch("PRAGMA optimize; ANALYZE;")?;
        Ok(())
    }
}
