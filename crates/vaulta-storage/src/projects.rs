//! Project repository.

use std::collections::HashMap;

use rusqlite::{params, Connection, Row};

use vaulta_core::errors::VaultaError;
use vaulta_core::models::{now, Project};

use crate::util::{parse_time, stamp, StoreResult};

const PROJECT_COLUMNS: &str = "id, name, description, directory, created_at, updated_at";

fn project_from_row(row: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get("id")?,
        name: row.get("name")?,
        description: row.get("description")?,
        directory: row.get("directory")?,
        technologies: Vec::new(),
        tags: Vec::new(),
        created_at: parse_time(&row.get::<_, String>("created_at")?),
        updated_at: parse_time(&row.get::<_, String>("updated_at")?),
    })
}

fn write_relations(conn: &Connection, project: &Project) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM project_tags WHERE project_id = ?1",
        params![project.id],
    )?;
    for tag in &project.tags {
        let id = crate::util::tag_id(conn, tag)?;
        conn.execute(
            "INSERT OR IGNORE INTO project_tags (project_id, tag_id) VALUES (?1, ?2)",
            params![project.id, id],
        )?;
    }
    conn.execute(
        "DELETE FROM project_technologies WHERE project_id = ?1",
        params![project.id],
    )?;
    for technology in &project.technologies {
        let id = crate::util::technology_id(conn, technology)?;
        conn.execute(
            "INSERT OR IGNORE INTO project_technologies (project_id, technology_id) \
             VALUES (?1, ?2)",
            params![project.id, id],
        )?;
    }
    Ok(())
}

fn load_relations(conn: &Connection, projects: &mut [Project]) -> rusqlite::Result<()> {
    if projects.is_empty() {
        return Ok(());
    }
    let mut tags: HashMap<String, Vec<String>> = HashMap::new();
    let mut statement = conn.prepare(
        "SELECT pt.project_id, t.name FROM project_tags pt JOIN tags t ON t.id = pt.tag_id \
         ORDER BY t.name",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (project_id, name) = row?;
        tags.entry(project_id).or_default().push(name);
    }
    let mut technologies: HashMap<String, Vec<String>> = HashMap::new();
    let mut statement = conn.prepare(
        "SELECT pt.project_id, t.name FROM project_technologies pt \
         JOIN technologies t ON t.id = pt.technology_id ORDER BY t.name",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (project_id, name) = row?;
        technologies.entry(project_id).or_default().push(name);
    }
    for project in projects.iter_mut() {
        project.tags = tags.remove(&project.id).unwrap_or_default();
        project.technologies = technologies.remove(&project.id).unwrap_or_default();
    }
    Ok(())
}

fn normalize_directory(directory: &str) -> String {
    directory
        .trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

impl crate::SqliteStore {
    /// Insert a project, or update the existing project with the same name.
    pub(crate) fn upsert_project_impl(&self, project: &Project) -> StoreResult<()> {
        let mut guard = self.lock()?;
        let transaction = guard.transaction()?;
        let existing: Option<String> = transaction
            .query_row(
                "SELECT id FROM projects WHERE name = ?1 COLLATE NOCASE",
                params![project.name],
                |row| row.get(0),
            )
            .ok();
        let target_id = existing.unwrap_or_else(|| project.id.clone());
        transaction.execute(
            "INSERT INTO projects (id, name, description, directory, created_at, updated_at) \
             VALUES (?1,?2,?3,?4,?5,?6) \
             ON CONFLICT(name) DO UPDATE SET description=excluded.description, \
             directory=excluded.directory, updated_at=excluded.updated_at",
            params![
                target_id,
                project.name,
                project.description,
                project.directory,
                stamp(&project.created_at),
                stamp(&project.updated_at),
            ],
        )?;
        let mut stored = project.clone();
        stored.id = target_id;
        write_relations(&transaction, &stored)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn update_project_impl(&self, project: &Project) -> StoreResult<()> {
        let mut guard = self.lock()?;
        let transaction = guard.transaction()?;
        let changed = transaction
            .execute(
                "UPDATE projects SET name=?2, description=?3, directory=?4, updated_at=?5 \
                 WHERE id=?1",
                params![
                    project.id,
                    project.name,
                    project.description,
                    project.directory,
                    stamp(&project.updated_at),
                ],
            )
            .map_err(|error| {
                if error.to_string().contains("UNIQUE") {
                    VaultaError::Conflict(format!("project `{}` already exists", project.name))
                } else {
                    VaultaError::Storage(error.to_string())
                }
            })?;
        if changed == 0 {
            return Err(VaultaError::not_found("project", &project.id).into());
        }
        write_relations(&transaction, project)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn delete_project_impl(&self, id: &str) -> StoreResult<()> {
        let guard = self.lock()?;
        let changed = guard.execute("DELETE FROM projects WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(VaultaError::not_found("project", id).into());
        }
        Ok(())
    }

    pub(crate) fn get_project_impl(&self, id: &str) -> StoreResult<Option<Project>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {PROJECT_COLUMNS} FROM projects WHERE id = ?1"
        ))?;
        let mut rows = statement.query_map(params![id], project_from_row)?;
        let Some(row) = rows.next() else {
            return Ok(None);
        };
        let mut project = row?;
        load_relations(&guard, std::slice::from_mut(&mut project))?;
        Ok(Some(project))
    }

    pub(crate) fn get_project_by_name_impl(&self, name: &str) -> StoreResult<Option<Project>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {PROJECT_COLUMNS} FROM projects WHERE name = ?1 COLLATE NOCASE LIMIT 1"
        ))?;
        let mut rows = statement.query_map(params![name], project_from_row)?;
        let Some(row) = rows.next() else {
            return Ok(None);
        };
        let mut project = row?;
        load_relations(&guard, std::slice::from_mut(&mut project))?;
        Ok(Some(project))
    }

    pub(crate) fn find_project_by_directory_impl(
        &self,
        directory: &str,
    ) -> StoreResult<Option<Project>> {
        let projects = self.list_projects_impl()?;
        let wanted = normalize_directory(directory);
        // Prefer exact match, otherwise the deepest (longest-prefix) registered ancestor.
        let mut best: Option<(usize, Project)> = None;
        for project in projects {
            let Some(candidate) = project.directory.as_deref().map(normalize_directory) else {
                continue;
            };
            if candidate.is_empty() {
                continue;
            }
            if candidate == wanted {
                return Ok(Some(project));
            }
            let is_parent = wanted
                .strip_prefix(&candidate)
                .is_some_and(|rest| rest.starts_with('/'));
            if is_parent {
                let len = candidate.len();
                if best.as_ref().is_none_or(|(best_len, _)| len > *best_len) {
                    best = Some((len, project));
                }
            }
        }
        Ok(best.map(|(_, project)| project))
    }

    pub(crate) fn list_projects_impl(&self) -> StoreResult<Vec<Project>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {PROJECT_COLUMNS} FROM projects ORDER BY name COLLATE NOCASE"
        ))?;
        let rows = statement.query_map([], project_from_row)?;
        let mut projects = Vec::new();
        for row in rows {
            projects.push(row?);
        }
        load_relations(&guard, &mut projects)?;
        Ok(projects)
    }

    #[allow(dead_code)]
    pub(crate) fn touch_project(&self, id: &str) -> StoreResult<()> {
        let guard = self.lock()?;
        guard.execute(
            "UPDATE projects SET updated_at = ?2 WHERE id = ?1",
            params![id, stamp(&now())],
        )?;
        Ok(())
    }
}
