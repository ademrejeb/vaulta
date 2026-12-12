//! Command repository.

use rusqlite::types::Value;
use rusqlite::{params, params_from_iter};

use vaulta_core::errors::VaultaError;
use vaulta_core::models::{
    now, Command, CommandFilter, CountedName, Risk, Stats, UsageAction, UsageEvent,
};
use vaulta_core::repo::FtsHit;

use crate::util::{
    command_from_row, fts_match_query, load_command_relations, optional_stamp, refresh_fts, stamp,
    write_command_relations, StoreResult, COMMAND_COLUMNS,
};

const LEAN_COLUMNS: &str = "c.id, c.name, c.command, c.description, c.category, c.shell, \
     c.favorite, c.usage_count, c.created_at, c.updated_at, c.last_used_at";

fn lean_command_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Command> {
    use vaulta_core::models::{CommandSource, Risk};
    let shell: Option<String> = row.get("shell")?;
    Ok(Command {
        id: row.get("id")?,
        name: row.get("name")?,
        command: row.get("command")?,
        description: row.get("description")?,
        explanation: String::new(),
        category: row.get("category")?,
        shell: shell.and_then(|value| value.parse().ok()),
        cwd: None,
        env: Vec::new(),
        example: String::new(),
        notes: String::new(),
        tags: Vec::new(),
        technologies: Vec::new(),
        projects: Vec::new(),
        risk: Risk::Normal,
        source: CommandSource::Manual,
        favorite: row.get::<_, i64>("favorite")? != 0,
        usage_count: row.get("usage_count")?,
        created_at: crate::util::parse_time(&row.get::<_, String>("created_at")?),
        updated_at: crate::util::parse_time(&row.get::<_, String>("updated_at")?),
        last_used_at: row
            .get::<_, Option<String>>("last_used_at")?
            .map(|value| crate::util::parse_time(&value)),
    })
}

impl crate::SqliteStore {
    pub(crate) fn insert_command_impl(&self, command: &Command) -> StoreResult<()> {
        let mut guard = self.lock()?;
        let transaction = guard.transaction()?;
        let env = serde_json::to_string(&command.env)?;
        transaction.execute(
            "INSERT INTO commands (id, name, command, description, explanation, category, shell, \
             cwd, env, example, notes, risk, source, favorite, usage_count, created_at, updated_at, \
             last_used_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
            params![
                command.id,
                command.name,
                command.command,
                command.description,
                command.explanation,
                command.category,
                command.shell.map(|shell| shell.as_str()),
                command.cwd,
                env,
                command.example,
                command.notes,
                command.risk.as_str(),
                command.source.as_str(),
                command.favorite as i64,
                command.usage_count,
                stamp(&command.created_at),
                stamp(&command.updated_at),
                optional_stamp(command.last_used_at),
            ],
        )?;
        write_command_relations(&transaction, command)?;
        refresh_fts(&transaction, command)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn update_command_impl(&self, command: &Command) -> StoreResult<()> {
        let mut guard = self.lock()?;
        let transaction = guard.transaction()?;
        let env = serde_json::to_string(&command.env)?;
        let changed = transaction.execute(
            "UPDATE commands SET name=?2, command=?3, description=?4, explanation=?5, category=?6, \
             shell=?7, cwd=?8, env=?9, example=?10, notes=?11, risk=?12, source=?13, favorite=?14, \
             usage_count=?15, updated_at=?16, last_used_at=?17 WHERE id=?1",
            params![
                command.id,
                command.name,
                command.command,
                command.description,
                command.explanation,
                command.category,
                command.shell.map(|shell| shell.as_str()),
                command.cwd,
                env,
                command.example,
                command.notes,
                command.risk.as_str(),
                command.source.as_str(),
                command.favorite as i64,
                command.usage_count,
                stamp(&command.updated_at),
                optional_stamp(command.last_used_at),
            ],
        )?;
        if changed == 0 {
            return Err(VaultaError::not_found("command", &command.id).into());
        }
        write_command_relations(&transaction, command)?;
        refresh_fts(&transaction, command)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn delete_command_impl(&self, id: &str) -> StoreResult<()> {
        let guard = self.lock()?;
        let changed = guard.execute("DELETE FROM commands WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(VaultaError::not_found("command", id).into());
        }
        guard.execute(
            "DELETE FROM commands_fts WHERE command_id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub(crate) fn get_command_impl(&self, id: &str) -> StoreResult<Option<Command>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {COMMAND_COLUMNS} FROM commands c WHERE c.id = ?1"
        ))?;
        let mut rows = statement.query_map(params![id], command_from_row)?;
        let Some(row) = rows.next() else {
            return Ok(None);
        };
        let mut command = row?;
        load_command_relations(&guard, std::slice::from_mut(&mut command))?;
        Ok(Some(command))
    }

    pub(crate) fn find_command_by_prefix_impl(&self, prefix: &str) -> StoreResult<Command> {
        if let Some(command) = self.get_command_impl(prefix)? {
            return Ok(command);
        }
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {COMMAND_COLUMNS} FROM commands c WHERE c.id LIKE ?1 LIMIT 2"
        ))?;
        let pattern = format!("{prefix}%");
        let rows = statement.query_map(params![pattern], command_from_row)?;
        let mut found = Vec::new();
        for row in rows {
            found.push(row?);
        }
        match found.len() {
            0 => Err(VaultaError::not_found("command", prefix).into()),
            1 => {
                let mut command = found.pop().expect("exactly one command");
                load_command_relations(&guard, std::slice::from_mut(&mut command))?;
                Ok(command)
            }
            _ => Err(VaultaError::Ambiguous {
                id: prefix.to_string(),
                candidates: 2,
            }
            .into()),
        }
    }

    pub(crate) fn list_commands_impl(&self, filter: &CommandFilter) -> StoreResult<Vec<Command>> {
        let guard = self.lock()?;
        let mut sql = format!("SELECT {COMMAND_COLUMNS} FROM commands c WHERE 1=1");
        let mut values: Vec<Value> = Vec::new();
        if let Some(project) = &filter.project {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM command_projects cp JOIN projects p ON p.id = cp.project_id \
                 WHERE cp.command_id = c.id AND p.name = ? COLLATE NOCASE)",
            );
            values.push(Value::Text(project.clone()));
        }
        if let Some(technology) = &filter.technology {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM command_technologies ct JOIN technologies t \
                 ON t.id = ct.technology_id WHERE ct.command_id = c.id AND t.name = ? COLLATE NOCASE)",
            );
            values.push(Value::Text(technology.clone()));
        }
        if let Some(tag) = &filter.tag {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM command_tags ct JOIN tags t ON t.id = ct.tag_id \
                 WHERE ct.command_id = c.id AND t.name = ? COLLATE NOCASE)",
            );
            values.push(Value::Text(tag.clone()));
        }
        if let Some(shell) = filter.shell {
            sql.push_str(" AND c.shell = ?");
            values.push(Value::Text(shell.as_str().to_string()));
        }
        if let Some(category) = &filter.category {
            sql.push_str(" AND c.category = ? COLLATE NOCASE");
            values.push(Value::Text(category.clone()));
        }
        if filter.favorites_only {
            sql.push_str(" AND c.favorite = 1");
        }
        sql.push_str(" ORDER BY c.updated_at DESC");
        if let Some(limit) = filter.limit {
            sql.push_str(&format!(" LIMIT {limit}"));
        }
        let mut statement = guard.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values), command_from_row)?;
        let mut commands = Vec::new();
        for row in rows {
            commands.push(row?);
        }
        load_command_relations(&guard, &mut commands)?;
        Ok(commands)
    }

    pub(crate) fn all_commands_impl(&self) -> StoreResult<Vec<Command>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!("SELECT {COMMAND_COLUMNS} FROM commands c"))?;
        let rows = statement.query_map([], command_from_row)?;
        let mut commands = Vec::new();
        for row in rows {
            commands.push(row?);
        }
        load_command_relations(&guard, &mut commands)?;
        Ok(commands)
    }

    pub(crate) fn search_candidates_impl(
        &self,
        query: &vaulta_core::search::SearchQuery,
    ) -> StoreResult<Vec<Command>> {
        let guard = self.lock()?;
        let mut sql = format!("SELECT {LEAN_COLUMNS} FROM commands c WHERE 1=1");
        let mut values: Vec<Value> = Vec::new();
        if let Some(project) = &query.project {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM command_projects cp JOIN projects p ON p.id = cp.project_id \
                 WHERE cp.command_id = c.id AND p.name = ? COLLATE NOCASE)",
            );
            values.push(Value::Text(project.clone()));
        }
        if let Some(technology) = &query.technology {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM command_technologies ct JOIN technologies t \
                 ON t.id = ct.technology_id WHERE ct.command_id = c.id AND t.name = ? COLLATE NOCASE)",
            );
            values.push(Value::Text(technology.clone()));
        }
        if let Some(tag) = &query.tag {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM command_tags ct JOIN tags t ON t.id = ct.tag_id \
                 WHERE ct.command_id = c.id AND t.name = ? COLLATE NOCASE)",
            );
            values.push(Value::Text(tag.clone()));
        }
        if let Some(shell) = query.shell {
            sql.push_str(" AND c.shell = ?");
            values.push(Value::Text(shell.as_str().to_string()));
        }
        if query.favorites_only {
            sql.push_str(" AND c.favorite = 1");
        }
        let mut statement = guard.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values), lean_command_from_row)?;
        let mut commands = Vec::new();
        for row in rows {
            commands.push(row?);
        }
        Ok(commands)
    }

    pub(crate) fn commands_by_ids_impl(&self, ids: &[String]) -> StoreResult<Vec<Command>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let guard = self.lock()?;
        let placeholders = vec!["?"; ids.len()].join(",");
        let sql =
            format!("SELECT {COMMAND_COLUMNS} FROM commands c WHERE c.id IN ({placeholders})");
        let mut statement = guard.prepare(&sql)?;
        let values: Vec<Value> = ids.iter().map(|id| Value::Text(id.clone())).collect();
        let rows = statement.query_map(params_from_iter(values), command_from_row)?;
        let mut commands = Vec::new();
        for row in rows {
            commands.push(row?);
        }
        drop(statement);
        load_command_relations(&guard, &mut commands)?;
        Ok(commands)
    }

    pub(crate) fn set_favorite_impl(&self, id: &str, favorite: bool) -> StoreResult<()> {
        let guard = self.lock()?;
        let changed = guard.execute(
            "UPDATE commands SET favorite = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, favorite as i64, stamp(&now())],
        )?;
        if changed == 0 {
            return Err(VaultaError::not_found("command", id).into());
        }
        Ok(())
    }

    pub(crate) fn record_usage_impl(&self, event: &UsageEvent) -> StoreResult<()> {
        let mut guard = self.lock()?;
        let transaction = guard.transaction()?;
        let exists: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM commands WHERE id = ?1",
            params![event.command_id],
            |row| row.get(0),
        )?;
        if exists == 0 {
            return Err(VaultaError::not_found("command", &event.command_id).into());
        }
        transaction.execute(
            "INSERT INTO command_usage (command_id, used_at, action, shell, cwd, exit_code) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                event.command_id,
                stamp(&event.used_at),
                event.action.as_str(),
                event.shell.map(|shell| shell.as_str()),
                event.cwd,
                event.exit_code,
            ],
        )?;
        transaction.execute(
            "UPDATE commands SET usage_count = usage_count + 1, last_used_at = ?2 WHERE id = ?1",
            params![event.command_id, stamp(&event.used_at)],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn usage_for_impl(
        &self,
        command_id: &str,
        limit: usize,
    ) -> StoreResult<Vec<UsageEvent>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(
            "SELECT used_at, action, shell, cwd, exit_code FROM command_usage \
             WHERE command_id = ?1 ORDER BY used_at DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(params![command_id, limit as i64], |row| {
            let action: String = row.get(1)?;
            let shell: Option<String> = row.get(2)?;
            Ok(UsageEvent {
                command_id: command_id.to_string(),
                used_at: crate::util::parse_time(&row.get::<_, String>(0)?),
                action: action.parse::<UsageAction>().unwrap_or(UsageAction::View),
                shell: shell.and_then(|value| value.parse().ok()),
                cwd: row.get(3)?,
                exit_code: row.get(4)?,
            })
        })?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        Ok(events)
    }

    pub(crate) fn recent_commands_impl(&self, limit: usize) -> StoreResult<Vec<Command>> {
        self.commands_ordered(
            "WHERE c.last_used_at IS NOT NULL ORDER BY c.last_used_at DESC",
            limit,
        )
    }

    pub(crate) fn most_used_commands_impl(&self, limit: usize) -> StoreResult<Vec<Command>> {
        self.commands_ordered("ORDER BY c.usage_count DESC, c.last_used_at DESC", limit)
    }

    fn commands_ordered(&self, clause: &str, limit: usize) -> StoreResult<Vec<Command>> {
        let guard = self.lock()?;
        let sql = format!(
            "SELECT {COMMAND_COLUMNS} FROM commands c {clause} LIMIT {}",
            limit.max(1)
        );
        let mut statement = guard.prepare(&sql)?;
        let rows = statement.query_map([], command_from_row)?;
        let mut commands = Vec::new();
        for row in rows {
            commands.push(row?);
        }
        load_command_relations(&guard, &mut commands)?;
        Ok(commands)
    }

    pub(crate) fn fts_search_impl(&self, query: &str, limit: usize) -> StoreResult<Vec<FtsHit>> {
        let Some(match_query) = fts_match_query(query) else {
            return Ok(Vec::new());
        };
        let guard = self.lock()?;
        let mut statement = guard.prepare(
            "SELECT command_id, bm25(commands_fts), \
             snippet(commands_fts, 2, '[', ']', '…', 12) \
             FROM commands_fts WHERE commands_fts MATCH ?1 ORDER BY bm25(commands_fts) LIMIT ?2",
        )?;
        let rows = statement.query_map(params![match_query, limit as i64], |row| {
            Ok(FtsHit {
                command_id: row.get(0)?,
                bm25: row.get(1)?,
                snippet: row.get(2)?,
            })
        })?;
        let mut hits = Vec::new();
        for row in rows {
            hits.push(row?);
        }
        Ok(hits)
    }

    pub(crate) fn stats_impl(&self) -> StoreResult<Stats> {
        let guard = self.lock()?;
        let count = |table: &str| -> rusqlite::Result<i64> {
            guard.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
        };
        let commands = count("commands")?;
        let favorites = guard.query_row(
            "SELECT COUNT(*) FROM commands WHERE favorite = 1",
            [],
            |row| row.get(0),
        )?;
        let total_uses = guard.query_row(
            "SELECT COALESCE(SUM(usage_count), 0) FROM commands",
            [],
            |row| row.get(0),
        )?;
        let captured_pending = guard.query_row(
            "SELECT COUNT(*) FROM captured_history WHERE status = 'new'",
            [],
            |row| row.get(0),
        )?;
        let mut top_technologies = Vec::new();
        {
            let mut statement = guard.prepare(
                "SELECT t.name, COUNT(*) AS uses FROM command_technologies ct \
                 JOIN technologies t ON t.id = ct.technology_id \
                 GROUP BY t.name ORDER BY uses DESC, t.name LIMIT 8",
            )?;
            let rows = statement.query_map([], |row| {
                Ok(CountedName {
                    name: row.get(0)?,
                    count: row.get(1)?,
                })
            })?;
            for row in rows {
                top_technologies.push(row?);
            }
        }
        let templates = count("templates")?;
        let workflows = count("workflows")?;
        let projects = count("projects")?;
        let mut top_tags = Vec::new();
        {
            let mut statement = guard.prepare(
                "SELECT t.name, COUNT(*) AS uses FROM command_tags ct \
                 JOIN tags t ON t.id = ct.tag_id GROUP BY t.name \
                 ORDER BY uses DESC, t.name LIMIT 10",
            )?;
            let rows = statement.query_map([], |row| {
                Ok(CountedName {
                    name: row.get(0)?,
                    count: row.get(1)?,
                })
            })?;
            for row in rows {
                top_tags.push(row?);
            }
        }
        drop(guard);

        let recent = self.recent_commands_impl(5)?;
        let most_used = self.most_used_commands_impl(5)?;
        Ok(Stats {
            commands,
            favorites,
            templates,
            workflows,
            projects,
            captured_pending,
            total_uses,
            top_technologies,
            top_tags,
            recent,
            most_used,
            db_size_bytes: 0,
        })
    }

    pub(crate) fn risk_counts_impl(&self) -> StoreResult<Vec<(Risk, i64)>> {
        let guard = self.lock()?;
        let mut statement =
            guard.prepare("SELECT risk, COUNT(*) FROM commands GROUP BY risk ORDER BY risk")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut counts = Vec::new();
        for row in rows {
            let (risk, count) = row?;
            counts.push((risk.parse::<Risk>().unwrap_or(Risk::Unknown), count));
        }
        Ok(counts)
    }
}

// Thin delegations to the trait surface.
