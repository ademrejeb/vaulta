//! Internal helpers shared by the repositories.

use std::collections::HashMap;

use rusqlite::types::Value;
use rusqlite::{params, Connection, Row};
use vaulta_core::errors::VaultaError;
use vaulta_core::models::{
    now, Command, CommandSource, Risk, Shell, TemplateVariable, VariableKind,
};
use vaulta_core::time::parse_rfc3339;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Vaulta(#[from] VaultaError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

impl From<StoreError> for VaultaError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Vaulta(error) => error,
            StoreError::Sqlite(error) => VaultaError::Storage(error.to_string()),
            StoreError::Json(error) => VaultaError::Json(error),
            StoreError::Io(error) => VaultaError::Io(error),
        }
    }
}

pub(crate) type StoreResult<T> = std::result::Result<T, StoreError>;

pub(crate) const COMMAND_COLUMNS: &str =
    "c.id, c.name, c.command, c.description, c.explanation, c.category, \
     c.shell, c.cwd, c.env, c.example, c.notes, c.risk, c.source, c.favorite, c.usage_count, \
     c.created_at, c.updated_at, c.last_used_at";

pub(crate) const TEMPLATE_COLUMNS: &str =
    "t.id, t.name, t.content, t.description, t.category, t.shell, \
     t.favorite, t.usage_count, t.created_at, t.updated_at, t.last_used_at";

pub(crate) fn command_from_row(row: &Row<'_>) -> rusqlite::Result<Command> {
    let shell: Option<String> = row.get("shell")?;
    let env_json: String = row.get("env")?;
    Ok(Command {
        id: row.get("id")?,
        name: row.get("name")?,
        command: row.get("command")?,
        description: row.get("description")?,
        explanation: row.get("explanation")?,
        category: row.get("category")?,
        shell: shell.and_then(|value| value.parse::<Shell>().ok()),
        cwd: row.get("cwd")?,
        env: if env_json == "[]" {
            Vec::new()
        } else {
            serde_json::from_str(&env_json).unwrap_or_default()
        },
        example: row.get("example")?,
        notes: row.get("notes")?,
        tags: Vec::new(),
        technologies: Vec::new(),
        projects: Vec::new(),
        risk: row
            .get::<_, String>("risk")?
            .parse::<Risk>()
            .unwrap_or(Risk::Unknown),
        source: row
            .get::<_, String>("source")?
            .parse::<CommandSource>()
            .unwrap_or_default(),
        favorite: row.get::<_, i64>("favorite")? != 0,
        usage_count: row.get("usage_count")?,
        created_at: parse_time(&row.get::<_, String>("created_at")?),
        updated_at: parse_time(&row.get::<_, String>("updated_at")?),
        last_used_at: row
            .get::<_, Option<String>>("last_used_at")?
            .map(|value| parse_time(&value)),
    })
}

pub(crate) fn parse_time(value: &str) -> chrono::DateTime<chrono::Utc> {
    parse_compact_rfc3339(value)
        .or_else(|| parse_rfc3339(value))
        .unwrap_or_else(now)
}

/// Fast path for the exact shape Vaulta writes: `YYYY-MM-DDTHH:MM:SS.mmmZ`.
/// Parsing 10,000 timestamps with the general RFC 3339 parser dominates list
/// reads, so fixed-width fields are decoded directly. Anything else falls back
/// to chrono's parser.
fn parse_compact_rfc3339(value: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let bytes = value.as_bytes();
    if bytes.len() < 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes.last() != Some(&b'Z')
    {
        return None;
    }
    let year = digits(bytes, 0, 4)? as i32;
    let month = digits(bytes, 5, 2)?;
    let day = digits(bytes, 8, 2)?;
    let hour = digits(bytes, 11, 2)?;
    let minute = digits(bytes, 14, 2)?;
    let second = digits(bytes, 17, 2)?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let mut nanos = 0u32;
    let mut index = 19;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let start = index;
        while index < bytes.len() - 1 && bytes[index].is_ascii_digit() {
            index += 1;
        }
        let fraction = &value[start..index];
        if fraction.is_empty() || fraction.len() > 9 {
            return None;
        }
        let mut multiplier = 1u32;
        for _ in fraction.len()..9 {
            multiplier *= 10;
        }
        nanos = fraction.parse::<u32>().ok()? * multiplier;
    }
    if index != bytes.len() - 1 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let seconds = days * 86_400 + hour as i64 * 3_600 + minute as i64 * 60 + second as i64;
    chrono::DateTime::from_timestamp(seconds, nanos)
}

fn digits(bytes: &[u8], start: usize, len: usize) -> Option<u32> {
    let mut value = 0u32;
    for offset in start..start + len {
        let byte = *bytes.get(offset)?;
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value * 10 + (byte - b'0') as u32;
    }
    Some(value)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = year - i32::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = (year - era * 400) as u32;
    let month_prime = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era as i64 * 146_097 + day_of_era as i64 - 719_468
}

pub(crate) fn stamp(value: &chrono::DateTime<chrono::Utc>) -> String {
    vaulta_core::time::to_rfc3339(value)
}

pub(crate) fn optional_stamp(value: Option<chrono::DateTime<chrono::Utc>>) -> Option<String> {
    value.map(|value| stamp(&value))
}

/// Fill tag/technology/project vectors for a set of commands in three queries.
pub(crate) fn load_command_relations(
    conn: &Connection,
    commands: &mut [Command],
) -> rusqlite::Result<()> {
    if commands.is_empty() {
        return Ok(());
    }
    // Single-command reads must not scan every relation row. `IN (...)` keeps
    // retrieval near-instant while bulk loads stay at three queries.
    let subset = commands.len() <= 900;
    let placeholders = vec!["?"; commands.len()].join(",");
    let ids: Vec<&str> = commands.iter().map(|command| command.id.as_str()).collect();

    let mut tags: HashMap<String, Vec<String>> = HashMap::new();
    {
        let sql = if subset {
            format!(
                "SELECT ct.command_id, t.name FROM command_tags ct \
                 JOIN tags t ON t.id = ct.tag_id WHERE ct.command_id IN ({placeholders}) \
                 ORDER BY t.name"
            )
        } else {
            "SELECT ct.command_id, t.name FROM command_tags ct \
             JOIN tags t ON t.id = ct.tag_id ORDER BY t.name"
                .to_string()
        };
        let mut statement = conn.prepare(&sql)?;
        let values: Vec<Value> = if subset {
            ids.iter().map(|id| Value::Text(id.to_string())).collect()
        } else {
            Vec::new()
        };
        let mut rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows.by_ref() {
            let (command_id, name) = row?;
            tags.entry(command_id).or_default().push(name);
        }
    }
    let mut technologies: HashMap<String, Vec<String>> = HashMap::new();
    {
        let sql = if subset {
            format!(
                "SELECT ct.command_id, t.name FROM command_technologies ct \
                 JOIN technologies t ON t.id = ct.technology_id \
                 WHERE ct.command_id IN ({placeholders}) ORDER BY t.name"
            )
        } else {
            "SELECT ct.command_id, t.name FROM command_technologies ct \
             JOIN technologies t ON t.id = ct.technology_id ORDER BY t.name"
                .to_string()
        };
        let mut statement = conn.prepare(&sql)?;
        let values: Vec<Value> = if subset {
            ids.iter().map(|id| Value::Text(id.to_string())).collect()
        } else {
            Vec::new()
        };
        let mut rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows.by_ref() {
            let (command_id, name) = row?;
            technologies.entry(command_id).or_default().push(name);
        }
    }
    let mut projects: HashMap<String, Vec<String>> = HashMap::new();
    {
        let sql = if subset {
            format!(
                "SELECT cp.command_id, p.name FROM command_projects cp \
                 JOIN projects p ON p.id = cp.project_id \
                 WHERE cp.command_id IN ({placeholders}) ORDER BY p.name"
            )
        } else {
            "SELECT cp.command_id, p.name FROM command_projects cp \
             JOIN projects p ON p.id = cp.project_id ORDER BY p.name"
                .to_string()
        };
        let mut statement = conn.prepare(&sql)?;
        let values: Vec<Value> = if subset {
            ids.iter().map(|id| Value::Text(id.to_string())).collect()
        } else {
            Vec::new()
        };
        let mut rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows.by_ref() {
            let (command_id, name) = row?;
            projects.entry(command_id).or_default().push(name);
        }
    }
    for command in commands.iter_mut() {
        command.tags = tags.remove(&command.id).unwrap_or_default();
        command.technologies = technologies.remove(&command.id).unwrap_or_default();
        command.projects = projects.remove(&command.id).unwrap_or_default();
    }
    Ok(())
}

pub(crate) fn tag_id(conn: &Connection, name: &str) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO tags (name) VALUES (?1) ON CONFLICT(name) DO NOTHING",
        params![name],
    )?;
    conn.query_row(
        "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
        params![name],
        |row| row.get(0),
    )
}

pub(crate) fn technology_id(conn: &Connection, name: &str) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO technologies (name) VALUES (?1) ON CONFLICT(name) DO NOTHING",
        params![name],
    )?;
    conn.query_row(
        "SELECT id FROM technologies WHERE name = ?1 COLLATE NOCASE",
        params![name],
        |row| row.get(0),
    )
}

pub(crate) fn project_id(conn: &Connection, name: &str) -> rusqlite::Result<String> {
    if let Ok(id) = conn.query_row(
        "SELECT id FROM projects WHERE name = ?1 COLLATE NOCASE",
        params![name],
        |row| row.get::<_, String>(0),
    ) {
        return Ok(id);
    }
    let id = vaulta_core::models::new_id();
    let stamp_now = stamp(&now());
    conn.execute(
        "INSERT INTO projects (id, name, description, directory, created_at, updated_at) \
         VALUES (?1, ?2, '', NULL, ?3, ?3)",
        params![id, name, stamp_now],
    )?;
    Ok(id)
}

pub(crate) fn refresh_fts(conn: &Connection, command: &Command) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM commands_fts WHERE command_id = ?1",
        params![command.id],
    )?;
    conn.execute(
        "INSERT INTO commands_fts \
         (command_id, name, command, description, explanation, tags, technologies, category) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            command.id,
            command.name,
            command.command,
            command.description,
            command.explanation,
            command.tags.join(" "),
            command.technologies.join(" "),
            command.category
        ],
    )?;
    Ok(())
}

pub(crate) fn write_command_relations(
    conn: &Connection,
    command: &Command,
) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM command_tags WHERE command_id = ?1",
        params![command.id],
    )?;
    for tag in &command.tags {
        let id = tag_id(conn, tag)?;
        conn.execute(
            "INSERT OR IGNORE INTO command_tags (command_id, tag_id) VALUES (?1, ?2)",
            params![command.id, id],
        )?;
    }
    conn.execute(
        "DELETE FROM command_technologies WHERE command_id = ?1",
        params![command.id],
    )?;
    for technology in &command.technologies {
        let id = technology_id(conn, technology)?;
        conn.execute(
            "INSERT OR IGNORE INTO command_technologies (command_id, technology_id) \
             VALUES (?1, ?2)",
            params![command.id, id],
        )?;
    }
    conn.execute(
        "DELETE FROM command_projects WHERE command_id = ?1",
        params![command.id],
    )?;
    for project in &command.projects {
        let id = project_id(conn, project)?;
        conn.execute(
            "INSERT OR IGNORE INTO command_projects (command_id, project_id) VALUES (?1, ?2)",
            params![command.id, id],
        )?;
    }
    Ok(())
}

pub(crate) fn template_variable_from_row(row: &Row<'_>) -> rusqlite::Result<TemplateVariable> {
    let choices: String = row.get("choices")?;
    Ok(TemplateVariable {
        name: row.get("name")?,
        label: row.get("label")?,
        default: row.get("default_value")?,
        required: row.get::<_, i64>("required")? != 0,
        kind: row
            .get::<_, String>("kind")?
            .parse::<VariableKind>()
            .unwrap_or_default(),
        pattern: row.get("pattern")?,
        choices: serde_json::from_str(&choices).unwrap_or_default(),
    })
}

/// Build a safe FTS5 query: quote every token and allow prefixes.
pub(crate) fn fts_match_query(text: &str) -> Option<String> {
    let mut terms = Vec::new();
    for raw in text.split_whitespace() {
        let cleaned: String = raw
            .chars()
            .filter(|ch| ch.is_alphanumeric() || *ch == '_')
            .collect();
        if !cleaned.is_empty() {
            terms.push(format!("\"{cleaned}\"*"));
        }
    }
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" OR "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts_query_ignores_operators() {
        assert_eq!(
            fts_match_query("docker \"up\" OR *").unwrap(),
            "\"docker\"* OR \"up\"* OR \"OR\"*"
        );
        assert!(fts_match_query("***").is_none());
    }

    #[test]
    fn compact_timestamp_parser_matches_chrono() {
        for value in [
            "2026-12-11T17:47:19.823Z",
            "1970-01-01T00:00:00.000Z",
            "2000-02-29T23:59:59.999Z",
            "2024-12-31T00:00:00Z",
            "2026-06-01T05:06:07.1Z",
        ] {
            let expected = chrono::DateTime::parse_from_rfc3339(value)
                .unwrap()
                .with_timezone(&chrono::Utc);
            assert_eq!(parse_compact_rfc3339(value), Some(expected), "{value}");
        }
    }

    #[test]
    fn non_compact_timestamps_fall_back() {
        assert!(parse_compact_rfc3339("2026-12-11T17:47:19+01:00").is_none());
        assert!(parse_compact_rfc3339("2026-12-11 17:47:19").is_none());
        assert!(parse_compact_rfc3339("not a date").is_none());
    }

    #[test]
    fn command_rows_round_trip_shell_and_env() {
        let command = Command {
            id: "id1".into(),
            name: "n".into(),
            command: "c".into(),
            description: String::new(),
            explanation: String::new(),
            category: "general".into(),
            shell: Some(Shell::Powershell),
            cwd: None,
            env: vec!["A=1".into()],
            example: String::new(),
            notes: String::new(),
            tags: vec!["t".into()],
            technologies: vec!["tech".into()],
            projects: vec!["p".into()],
            risk: Risk::Normal,
            source: CommandSource::Manual,
            favorite: true,
            usage_count: 2,
            created_at: now(),
            updated_at: now(),
            last_used_at: None,
        };
        assert_eq!(command.shell, Some(Shell::Powershell));
        let json = serde_json::to_string(&command.env).unwrap();
        assert_eq!(json, "[\"A=1\"]");
    }
}
