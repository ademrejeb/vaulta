//! Metadata inference. Suggestions are always editable; nothing is hidden.

use crate::models::{normalize_list, normalize_tag, Risk, Shell};
use crate::risk;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub name: String,
    pub technologies: Vec<String>,
    pub tags: Vec<String>,
    pub category: String,
    pub risk: Risk,
}

const TECHNOLOGY_RULES: &[(&[&str], &str, &str)] = &[
    (
        &["docker", "docker-compose", "docker.exe"],
        "docker",
        "containers",
    ),
    (&["docker-compose"], "docker", "containers"),
    (
        &["kubectl", "helm", "k9s", "minikube", "kind"],
        "kubernetes",
        "kubernetes",
    ),
    (&["git", "gh"], "git", "version-control"),
    (
        &["cargo", "rustc", "rustup", "rustfmt", "clippy-driver"],
        "rust",
        "rust",
    ),
    (
        &["node", "npm", "pnpm", "yarn", "npx", "bun", "deno"],
        "nodejs",
        "javascript",
    ),
    (
        &[
            "python",
            "python3",
            "pip",
            "pip3",
            "uv",
            "poetry",
            "pytest",
            "django-admin",
        ],
        "python",
        "python",
    ),
    (
        &[
            "psql",
            "pg_dump",
            "pg_restore",
            "postgres",
            "createdb",
            "dropdb",
        ],
        "postgresql",
        "databases",
    ),
    (&["mysql", "mysqldump", "mariadb"], "mysql", "databases"),
    (&["redis-cli", "redis-server"], "redis", "databases"),
    (&["sqlite3"], "sqlite", "databases"),
    (&["mongo", "mongosh"], "mongodb", "databases"),
    (&["terraform", "tofu"], "terraform", "infrastructure"),
    (
        &["ansible", "ansible-playbook"],
        "ansible",
        "infrastructure",
    ),
    (&["aws", "az", "gcloud", "doctl"], "cloud", "cloud"),
    (&["ssh", "scp", "rsync", "ssh-keygen"], "ssh", "networking"),
    (&["curl", "wget", "http", "httpie"], "http", "networking"),
    (
        &["systemctl", "journalctl", "service", "sc"],
        "systemd",
        "system",
    ),
    (
        &[
            "powershell",
            "pwsh",
            "get-process",
            "get-childitem",
            "get-service",
            "get-content",
        ],
        "powershell",
        "system",
    ),
    (&["tar", "zip", "unzip", "7z", "gzip"], "archives", "files"),
    (&["jq", "yq"], "json", "files"),
    (&["rg", "ripgrep", "fd", "fzf"], "search", "files"),
    (&["go"], "go", "go"),
    (&["dotnet"], "dotnet", "dotnet"),
    (&["prisma"], "prisma", "databases"),
    (&["next", "vite", "vitest"], "nodejs", "javascript"),
    (&["mvn", "gradle", "gradlew"], "java", "build"),
    (&["php", "composer"], "php", "php"),
    (&["ruby", "bundle", "rails"], "ruby", "ruby"),
    (&["flutter", "dart"], "flutter", "mobile"),
    (&["make", "cmake", "ninja", "just"], "build", "build"),
];

fn executable_of(command: &str) -> String {
    let first = command.split_whitespace().next().unwrap_or("").to_string();
    let cleaned = first
        .trim_matches(|ch| ch == '"' || ch == '\'')
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(&first)
        .to_ascii_lowercase();
    cleaned
        .trim_end_matches(".exe")
        .trim_end_matches(".cmd")
        .trim_end_matches(".bat")
        .to_string()
}

pub fn technology_for_extended(executable: &str) -> Option<(&'static str, &'static str)> {
    TECHNOLOGY_RULES
        .iter()
        .find(|(names, _, _)| names.contains(&executable))
        .map(|(_, technology, category)| (*technology, *category))
}

/// Infer technology, category, tags, name and risk from a command string.
pub fn suggest(command: &str, shell: Option<Shell>) -> Suggestion {
    let executable = executable_of(command);
    let (technology, category) = technology_for_extended(&executable)
        .map(|(technology, category)| (Some(technology), category))
        .unwrap_or((None, "general"));

    let mut technologies = Vec::new();
    if let Some(technology) = technology {
        technologies.push(technology.to_string());
    }

    let mut tags: Vec<String> = Vec::new();
    if !technologies.is_empty() {
        tags.push(technologies[0].clone());
    }
    tags.push(category.to_string());
    // Notable intent words become tags so filtering is useful immediately.
    for word in [
        "backup", "restore", "deploy", "build", "test", "logs", "cleanup", "prune", "status",
        "migrate", "restart", "debug",
    ] {
        if command.to_ascii_lowercase().contains(word) {
            tags.push(word.to_string());
        }
    }
    if let Some(shell) = shell {
        tags.push(shell.as_str().to_string());
    }
    let tags = normalize_list(tags, true)
        .into_iter()
        .map(|tag| normalize_tag(&tag))
        .collect::<Vec<_>>();

    let assessment = risk::classify(command);
    Suggestion {
        name: suggested_name(command),
        technologies,
        tags: normalize_list(tags, true),
        category: category.to_string(),
        risk: assessment.risk,
    }
}

/// Short, readable default name derived from the command itself.
pub fn suggested_name(command: &str) -> String {
    let mut words: Vec<&str> = command.split_whitespace().collect();
    if words.is_empty() {
        return "Untitled command".to_string();
    }
    // Drop a leading command wrapper so the name starts at the tool.
    let first = words[0].trim_matches(|ch| ch == '"' || ch == '\'');
    let executable = first
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(first)
        .trim_end_matches(".exe");
    let mut name = match executable.chars().next() {
        Some(ch) => ch.to_uppercase().collect::<String>() + &executable[ch.len_utf8()..],
        None => "Untitled command".to_string(),
    };
    words.remove(0);
    let mut meaningful: Vec<String> = Vec::new();
    for word in words.iter().take(6) {
        if word.starts_with('-') && !meaningful.is_empty() {
            break;
        }
        if word.starts_with('-') {
            continue;
        }
        if word.contains("{{")
            || word.contains('|')
            || word.contains('&')
            || word.contains(';')
            || word.contains('>')
            || word.contains('<')
        {
            break;
        }
        meaningful.push(word.trim_matches(|ch| ch == '"' || ch == '\'').to_string());
    }
    if !meaningful.is_empty() {
        name.push(' ');
        name.push_str(&meaningful.join(" "));
    }
    let name = name.trim().to_string();
    if name.chars().count() > 60 {
        let truncated: String = name.chars().take(57).collect();
        format!("{truncated}...")
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docker_metadata_is_inferred() {
        let suggestion = suggest("docker compose up -d --build", Some(Shell::Bash));
        assert_eq!(suggestion.technologies, vec!["docker"]);
        assert_eq!(suggestion.category, "containers");
        assert!(suggestion.tags.contains(&"docker".to_string()));
        assert!(suggestion.tags.contains(&"build".to_string()));
        assert!(suggestion.tags.contains(&"bash".to_string()));
    }

    #[test]
    fn names_are_readable() {
        let name = suggested_name("docker compose up -d --build");
        assert_eq!(name, "Docker compose up");
        let name = suggested_name("Get-Process | Sort-Object CPU");
        assert_eq!(name, "Get-Process");
    }

    #[test]
    fn windows_paths_use_the_executable() {
        let suggestion = suggest("C:\\tools\\kubectl.exe get pods -A", None);
        assert_eq!(suggestion.technologies, vec!["kubernetes"]);
    }

    #[test]
    fn unknown_tools_fall_back_to_general() {
        let suggestion = suggest("my-tool --frobnicate", None);
        assert!(suggestion.technologies.is_empty());
        assert_eq!(suggestion.category, "general");
    }
}
