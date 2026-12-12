//! Template repository.

use std::collections::HashMap;

use rusqlite::{params, Connection, Row};

use vaulta_core::errors::VaultaError;
use vaulta_core::models::{now, CommandTemplate, Shell, TemplateVariable};

use crate::util::{
    optional_stamp, parse_time, stamp, template_variable_from_row, StoreResult, TEMPLATE_COLUMNS,
};

fn template_from_row(row: &Row<'_>) -> rusqlite::Result<CommandTemplate> {
    let shell: Option<String> = row.get("shell")?;
    Ok(CommandTemplate {
        id: row.get("id")?,
        name: row.get("name")?,
        content: row.get("content")?,
        description: row.get("description")?,
        category: row.get("category")?,
        shell: shell.and_then(|value| value.parse::<Shell>().ok()),
        variables: Vec::new(),
        tags: Vec::new(),
        technologies: Vec::new(),
        favorite: row.get::<_, i64>("favorite")? != 0,
        usage_count: row.get("usage_count")?,
        created_at: parse_time(&row.get::<_, String>("created_at")?),
        updated_at: parse_time(&row.get::<_, String>("updated_at")?),
        last_used_at: row
            .get::<_, Option<String>>("last_used_at")?
            .map(|value| parse_time(&value)),
    })
}

fn write_template_relations(conn: &Connection, template: &CommandTemplate) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM template_tags WHERE template_id = ?1",
        params![template.id],
    )?;
    for tag in &template.tags {
        let id = crate::util::tag_id(conn, tag)?;
        conn.execute(
            "INSERT OR IGNORE INTO template_tags (template_id, tag_id) VALUES (?1, ?2)",
            params![template.id, id],
        )?;
    }
    conn.execute(
        "DELETE FROM template_technologies WHERE template_id = ?1",
        params![template.id],
    )?;
    for technology in &template.technologies {
        let id = crate::util::technology_id(conn, technology)?;
        conn.execute(
            "INSERT OR IGNORE INTO template_technologies (template_id, technology_id) \
             VALUES (?1, ?2)",
            params![template.id, id],
        )?;
    }
    Ok(())
}

fn write_variables(
    conn: &Connection,
    template_id: &str,
    variables: &[TemplateVariable],
) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM template_variables WHERE template_id = ?1",
        params![template_id],
    )?;
    for (position, variable) in variables.iter().enumerate() {
        let choices = serde_json::to_string(&variable.choices).unwrap_or_else(|_| "[]".into());
        conn.execute(
            "INSERT INTO template_variables \
             (template_id, name, label, default_value, required, kind, pattern, choices, position) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                template_id,
                variable.name,
                variable.label,
                variable.default,
                variable.required as i64,
                variable.kind.as_str(),
                variable.pattern,
                choices,
                position as i64,
            ],
        )?;
    }
    Ok(())
}

pub(crate) fn load_variables(
    conn: &Connection,
    templates: &mut [CommandTemplate],
) -> rusqlite::Result<()> {
    if templates.is_empty() {
        return Ok(());
    }
    let mut grouped: HashMap<String, Vec<TemplateVariable>> = HashMap::new();
    let mut statement = conn.prepare(
        "SELECT template_id, name, label, default_value, required, kind, pattern, choices \
         FROM template_variables ORDER BY template_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, template_variable_from_row(row)?))
    })?;
    for row in rows {
        let (template_id, variable) = row?;
        grouped.entry(template_id).or_default().push(variable);
    }
    for template in templates.iter_mut() {
        template.variables = grouped.remove(&template.id).unwrap_or_default();
    }
    let mut tags: HashMap<String, Vec<String>> = HashMap::new();
    let mut statement = conn.prepare(
        "SELECT tt.template_id, t.name FROM template_tags tt JOIN tags t ON t.id = tt.tag_id \
         ORDER BY t.name",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (template_id, name) = row?;
        tags.entry(template_id).or_default().push(name);
    }
    let mut technologies: HashMap<String, Vec<String>> = HashMap::new();
    let mut statement = conn.prepare(
        "SELECT tt.template_id, t.name FROM template_technologies tt \
         JOIN technologies t ON t.id = tt.technology_id ORDER BY t.name",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (template_id, name) = row?;
        technologies.entry(template_id).or_default().push(name);
    }
    for template in templates.iter_mut() {
        template.tags = tags.remove(&template.id).unwrap_or_default();
        template.technologies = technologies.remove(&template.id).unwrap_or_default();
    }
    Ok(())
}

impl crate::SqliteStore {
    pub(crate) fn insert_template_impl(&self, template: &CommandTemplate) -> StoreResult<()> {
        let mut guard = self.lock()?;
        let transaction = guard.transaction()?;
        transaction.execute(
            "INSERT INTO templates (id, name, content, description, category, shell, favorite, \
             usage_count, created_at, updated_at, last_used_at) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                template.id,
                template.name,
                template.content,
                template.description,
                template.category,
                template.shell.map(|shell| shell.as_str()),
                template.favorite as i64,
                template.usage_count,
                stamp(&template.created_at),
                stamp(&template.updated_at),
                optional_stamp(template.last_used_at),
            ],
        )?;
        write_variables(&transaction, &template.id, &template.variables)?;
        write_template_relations(&transaction, template)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn update_template_impl(&self, template: &CommandTemplate) -> StoreResult<()> {
        let mut guard = self.lock()?;
        let transaction = guard.transaction()?;
        let changed = transaction.execute(
            "UPDATE templates SET name=?2, content=?3, description=?4, category=?5, shell=?6, \
             favorite=?7, usage_count=?8, updated_at=?9, last_used_at=?10 WHERE id=?1",
            params![
                template.id,
                template.name,
                template.content,
                template.description,
                template.category,
                template.shell.map(|shell| shell.as_str()),
                template.favorite as i64,
                template.usage_count,
                stamp(&template.updated_at),
                optional_stamp(template.last_used_at),
            ],
        )?;
        if changed == 0 {
            return Err(VaultaError::not_found("template", &template.id).into());
        }
        write_variables(&transaction, &template.id, &template.variables)?;
        write_template_relations(&transaction, template)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn delete_template_impl(&self, id: &str) -> StoreResult<()> {
        let guard = self.lock()?;
        let changed = guard.execute("DELETE FROM templates WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(VaultaError::not_found("template", id).into());
        }
        Ok(())
    }

    pub(crate) fn get_template_impl(&self, id: &str) -> StoreResult<Option<CommandTemplate>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {TEMPLATE_COLUMNS} FROM templates t WHERE t.id = ?1"
        ))?;
        let mut rows = statement.query_map(params![id], template_from_row)?;
        let Some(row) = rows.next() else {
            return Ok(None);
        };
        let mut template = row?;
        load_variables(&guard, std::slice::from_mut(&mut template))?;
        Ok(Some(template))
    }

    pub(crate) fn find_template_by_prefix_impl(
        &self,
        prefix: &str,
    ) -> StoreResult<CommandTemplate> {
        if let Some(template) = self.get_template_impl(prefix)? {
            return Ok(template);
        }
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {TEMPLATE_COLUMNS} FROM templates t WHERE t.id LIKE ?1 LIMIT 2"
        ))?;
        let rows = statement.query_map(params![format!("{prefix}%")], template_from_row)?;
        let mut found = Vec::new();
        for row in rows {
            found.push(row?);
        }
        match found.len() {
            0 => Err(VaultaError::not_found("template", prefix).into()),
            1 => {
                let mut template = found.pop().expect("exactly one template");
                load_variables(&guard, std::slice::from_mut(&mut template))?;
                Ok(template)
            }
            _ => Err(VaultaError::Ambiguous {
                id: prefix.to_string(),
                candidates: 2,
            }
            .into()),
        }
    }

    pub(crate) fn find_template_by_name_impl(
        &self,
        name: &str,
    ) -> StoreResult<Option<CommandTemplate>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {TEMPLATE_COLUMNS} FROM templates t WHERE t.name = ?1 COLLATE NOCASE LIMIT 1"
        ))?;
        let mut rows = statement.query_map(params![name], template_from_row)?;
        let Some(row) = rows.next() else {
            return Ok(None);
        };
        let mut template = row?;
        load_variables(&guard, std::slice::from_mut(&mut template))?;
        Ok(Some(template))
    }

    pub(crate) fn list_templates_impl(&self) -> StoreResult<Vec<CommandTemplate>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {TEMPLATE_COLUMNS} FROM templates t ORDER BY t.updated_at DESC"
        ))?;
        let rows = statement.query_map([], template_from_row)?;
        let mut templates = Vec::new();
        for row in rows {
            templates.push(row?);
        }
        load_variables(&guard, &mut templates)?;
        Ok(templates)
    }

    pub(crate) fn record_template_use_impl(&self, id: &str) -> StoreResult<()> {
        let guard = self.lock()?;
        let changed = guard.execute(
            "UPDATE templates SET usage_count = usage_count + 1, last_used_at = ?2 WHERE id = ?1",
            params![id, stamp(&now())],
        )?;
        if changed == 0 {
            return Err(VaultaError::not_found("template", id).into());
        }
        Ok(())
    }
}
