//! Command templates: `{{variable}}` parsing, validation and safe rendering.

use std::collections::BTreeMap;

use crate::errors::{Result, VaultaError};
use crate::models::Shell;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Literal(String),
    Variable(String),
}

fn split(content: &str) -> Result<Vec<Part>> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut rest = content;

    while let Some(start) = rest.find("{{") {
        literal.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after
            .find("}}")
            .ok_or_else(|| VaultaError::invalid("unterminated template variable: missing `}}`"))?;
        let name = after[..end].trim();
        validate_name(name)?;
        if !literal.is_empty() {
            parts.push(Part::Literal(std::mem::take(&mut literal)));
        }
        parts.push(Part::Variable(name.to_string()));
        rest = &after[end + 2..];
    }
    literal.push_str(rest);
    if !literal.is_empty() {
        parts.push(Part::Literal(literal));
    }
    Ok(parts)
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(VaultaError::invalid("empty template variable name"));
    }
    let valid = name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
    if !valid || name.starts_with(|ch: char| ch.is_ascii_digit()) {
        return Err(VaultaError::invalid(format!(
            "invalid template variable name `{name}`: use letters, digits, `_` or `-`, starting with a letter"
        )));
    }
    Ok(())
}

/// Variable names in order of first appearance, deduplicated.
pub fn variable_names(content: &str) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for part in split(content)? {
        if let Part::Variable(name) = part {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    Ok(names)
}

/// Render every variable. Missing variables are an error listing all of them.
pub fn render(content: &str, values: &BTreeMap<String, String>) -> Result<String> {
    let parts = split(content)?;
    let missing: Vec<String> = parts
        .iter()
        .filter_map(|part| match part {
            Part::Variable(name) if !values.contains_key(name) => Some(name.clone()),
            _ => None,
        })
        .collect();
    if !missing.is_empty() {
        let mut unique: Vec<String> = Vec::new();
        for name in missing {
            if !unique.contains(&name) {
                unique.push(name);
            }
        }
        return Err(VaultaError::invalid(format!(
            "missing template variable(s): {}",
            unique.join(", ")
        )));
    }
    let mut output = String::with_capacity(content.len());
    for part in parts {
        match part {
            Part::Literal(text) => output.push_str(&text),
            Part::Variable(name) => output.push_str(&values[&name]),
        }
    }
    Ok(output)
}

/// POSIX single-quote a value so it cannot be interpreted as shell syntax.
pub fn quote_posix(value: &str) -> String {
    if value.is_empty() {
        return "''".to_string();
    }
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('\'');
    for ch in value.chars() {
        if ch == '\'' {
            quoted.push_str("'\\''");
        } else {
            quoted.push(ch);
        }
    }
    quoted.push('\'');
    quoted
}

/// PowerShell single-quote a value (single quotes escape by doubling).
pub fn quote_powershell(value: &str) -> String {
    if value.is_empty() {
        return "''".to_string();
    }
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('\'');
    for ch in value.chars() {
        if ch == '\'' {
            quoted.push_str("''");
        } else {
            quoted.push(ch);
        }
    }
    quoted.push('\'');
    quoted
}

pub fn quote_for_shell(value: &str, shell: Option<Shell>) -> String {
    match shell {
        Some(Shell::Powershell) => quote_powershell(value),
        Some(Shell::Fish) => quote_posix(value),
        _ => quote_posix(value),
    }
}

/// Render a template for execution through a shell: values are quoted so they
/// stay data. Only use this when the template itself contains shell operators;
/// otherwise prefer [`render`] plus direct argv execution.
pub fn render_quoted(
    content: &str,
    values: &BTreeMap<String, String>,
    shell: Option<Shell>,
) -> Result<String> {
    let quoted: BTreeMap<String, String> = values
        .iter()
        .map(|(name, value)| (name.clone(), quote_for_shell(value, shell)))
        .collect();
    render(content, &quoted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn finds_variables_in_order() {
        let names =
            variable_names("docker logs -f {{container}} && echo {{container}} {{tail}}").unwrap();
        assert_eq!(names, vec!["container", "tail"]);
    }

    #[test]
    fn renders_values() {
        let output = render(
            "ssh {{user}}@{{host}} -p {{port}}",
            &values(&[("user", "deploy"), ("host", "db.local"), ("port", "2222")]),
        )
        .unwrap();
        assert_eq!(output, "ssh deploy@db.local -p 2222");
    }

    #[test]
    fn missing_values_are_reported() {
        let error = render("echo {{a}} {{b}}", &values(&[("a", "1")])).unwrap_err();
        assert!(error.to_string().contains("b"));
    }

    #[test]
    fn unterminated_variable_is_rejected() {
        assert!(variable_names("echo {{a").is_err());
    }

    #[test]
    fn invalid_names_are_rejected() {
        assert!(variable_names("echo {{bad name}}").is_err());
        assert!(variable_names("echo {{1abc}}").is_err());
    }

    #[test]
    fn quoting_blocks_shell_injection() {
        assert_eq!(quote_posix("a'b"), "'a'\\''b'");
        assert_eq!(quote_powershell("a'b"), "'a''b'");
        let rendered = render_quoted(
            "cat {{path}}",
            &values(&[("path", "/tmp/x; rm -rf /")]),
            Some(Shell::Bash),
        )
        .unwrap();
        assert_eq!(rendered, "cat '/tmp/x; rm -rf /'");
    }
}
