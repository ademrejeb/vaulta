//! Automatic workspace detection: inspect the current directory (walking up to
//! a project root) and infer project name, technologies, package manager and
//! ready-to-use commands from repository manifests.
//!
//! Strictly read-only: never executes anything, never touches the network, and
//! never modifies files.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::models::{normalize_list, normalize_tag, Risk};
use crate::risk;
use crate::suggest;

const MAX_WALK_UP: usize = 8;
const MAX_SCRIPT_COMMANDS: usize = 40;
const MAX_MAKE_TARGETS: usize = 20;
const MAX_JUST_RECIPES: usize = 20;
const MAX_COMPOSE_SERVICES: usize = 10;

const ROOT_MARKERS: &[&str] = &[
    ".git",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "manage.py",
    "go.mod",
    "docker-compose.yml",
    "docker-compose.yaml",
    "compose.yml",
    "compose.yaml",
    "Makefile",
    "justfile",
    "Justfile",
    "prisma/schema.prisma",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DetectedCommand {
    pub name: String,
    pub command: String,
    pub description: String,
    pub category: String,
    pub tags: Vec<String>,
    pub technologies: Vec<String>,
    pub source: String,
    pub risk: Risk,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkspaceContext {
    pub root: PathBuf,
    pub name: String,
    pub technologies: Vec<String>,
    pub package_manager: Option<String>,
    pub sources: Vec<String>,
    pub commands: Vec<DetectedCommand>,
}

impl WorkspaceContext {
    pub fn is_empty(&self) -> bool {
        self.technologies.is_empty() && self.sources.is_empty() && self.commands.is_empty()
    }
}

/// Find the closest repository/project root starting from `start`.
///
/// Prefers the nearest ancestor containing `.git`, otherwise the nearest
/// ancestor containing any recognized project manifest.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    let mut first_manifest: Option<PathBuf> = None;
    let stop_at_home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let mut current = if start.is_file() {
        start.parent()?
    } else {
        start
    };
    for _ in 0..=MAX_WALK_UP {
        // Don't treat a stray .git or manifest directly in the user's home
        // directory as an ancestor project for unrelated folders like Temp/Downloads.
        let is_home = stop_at_home.as_deref().is_some_and(|home| home == current);
        if is_home && current != start {
            break;
        }
        if current.join(".git").exists() {
            return Some(current.to_path_buf());
        }
        if first_manifest.is_none() && has_manifest(current) {
            first_manifest = Some(current.to_path_buf());
        }
        match current.parent() {
            Some(parent) if parent != current => current = parent,
            _ => break,
        }
    }
    first_manifest
}

fn has_manifest(dir: &Path) -> bool {
    ROOT_MARKERS
        .iter()
        .filter(|marker| **marker != ".git")
        .any(|marker| dir.join(marker).exists())
}

/// Inspect `start` (walking up to its project root) and return detected
/// metadata and commands. Returns `None` when no recognized project exists.
pub fn detect(start: &Path) -> Option<WorkspaceContext> {
    let root = find_root(start)?;
    let mut techs: BTreeSet<String> = BTreeSet::new();
    let mut sources: BTreeSet<String> = BTreeSet::new();
    let mut commands: Vec<DetectedCommand> = Vec::new();
    let mut name: Option<String> = None;

    if root.join(".git").exists() {
        techs.insert("git".to_string());
    }

    let package_manager = detect_js_package_manager(&root);

    // 1. Rust (Cargo.toml)
    let cargo_path = root.join("Cargo.toml");
    if let Ok(text) = std::fs::read_to_string(&cargo_path) {
        techs.insert("rust".to_string());
        sources.insert("Cargo.toml".to_string());
        let parsed = toml::from_str::<toml::Value>(&text).ok();
        let is_workspace = parsed.as_ref().and_then(|v| v.get("workspace")).is_some();
        if name.is_none() {
            name = parsed
                .as_ref()
                .and_then(|v| v.get("package"))
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
                .map(ToString::to_string);
        }
        let has_bin = root.join("src/main.rs").is_file();
        push_cargo_commands(&mut commands, is_workspace, has_bin);
    }

    // 2. Node.js / TypeScript (package.json)
    let pkg_path = root.join("package.json");
    if let Ok(text) = std::fs::read_to_string(&pkg_path) {
        techs.insert("nodejs".to_string());
        sources.insert("package.json".to_string());
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
            if name.is_none() {
                name = value
                    .get("name")
                    .and_then(|n| n.as_str())
                    .map(|raw| raw.trim().to_string())
                    .filter(|raw| !raw.is_empty());
            }
            if has_js_dep(&value, "typescript") || root.join("tsconfig.json").is_file() {
                techs.insert("typescript".to_string());
            }
            if has_js_dep(&value, "next") {
                techs.insert("nextjs".to_string());
            }
            if has_js_dep(&value, "prisma") || has_js_dep(&value, "@prisma/client") {
                techs.insert("prisma".to_string());
            }
            if let Some(scripts) = value.get("scripts").and_then(|s| s.as_object()) {
                let pm = package_manager.as_deref().unwrap_or("npm");
                for (script_name, script_val) in scripts.iter().take(MAX_SCRIPT_COMMANDS) {
                    let Some(body) = script_val.as_str() else {
                        continue;
                    };
                    if script_name.trim().is_empty() || body.trim().is_empty() {
                        continue;
                    }
                    let cmd = format_pm_script(pm, script_name);
                    let description = format!(
                        "Runs package.json script `{script_name}` ({})",
                        truncate_inline(body, 60)
                    );
                    commands.push(make_detected(
                        &format!("{script_name} script"),
                        &cmd,
                        &description,
                        "package.json",
                        &["nodejs"],
                        &[script_name],
                    ));
                }
            }
        }
    }

    // 3. Prisma
    if root.join("prisma/schema.prisma").is_file() {
        techs.insert("prisma".to_string());
        sources.insert("prisma/schema.prisma".to_string());
        let exec = match package_manager.as_deref() {
            Some("pnpm") => "pnpm exec",
            Some("bun") => "bunx",
            Some("yarn") => "yarn",
            _ => "npx",
        };
        commands.push(make_detected(
            "Prisma migrate dev",
            &format!("{exec} prisma migrate dev"),
            "Create and apply development database migrations",
            "prisma/schema.prisma",
            &["prisma", "databases"],
            &["migrate", "database"],
        ));
        commands.push(make_detected(
            "Prisma generate",
            &format!("{exec} prisma generate"),
            "Regenerate the Prisma client from schema.prisma",
            "prisma/schema.prisma",
            &["prisma"],
            &["generate", "database"],
        ));
        commands.push(make_detected(
            "Prisma studio",
            &format!("{exec} prisma studio"),
            "Open the local Prisma database browser",
            "prisma/schema.prisma",
            &["prisma", "databases"],
            &["studio", "database"],
        ));
    }

    // 4. Python (pyproject.toml / requirements.txt / manage.py)
    let pyproject_path = root.join("pyproject.toml");
    let py_runner = if root.join("uv.lock").is_file() {
        Some("uv run ")
    } else if root.join("poetry.lock").is_file() {
        Some("poetry run ")
    } else {
        None
    };
    let mut is_python = false;
    let mut mentions_pytest = false;
    if let Ok(text) = std::fs::read_to_string(&pyproject_path) {
        is_python = true;
        techs.insert("python".to_string());
        sources.insert("pyproject.toml".to_string());
        mentions_pytest = text.to_ascii_lowercase().contains("pytest");
        if name.is_none() {
            if let Ok(parsed) = toml::from_str::<toml::Value>(&text) {
                name = parsed
                    .get("project")
                    .and_then(|p| p.get("name"))
                    .and_then(|n| n.as_str())
                    .or_else(|| {
                        parsed
                            .get("tool")
                            .and_then(|t| t.get("poetry"))
                            .and_then(|p| p.get("name"))
                            .and_then(|n| n.as_str())
                    })
                    .map(ToString::to_string);
            }
        }
    }
    if root.join("requirements.txt").is_file() {
        is_python = true;
        techs.insert("python".to_string());
        sources.insert("requirements.txt".to_string());
        if let Ok(text) = std::fs::read_to_string(root.join("requirements.txt")) {
            mentions_pytest = mentions_pytest || text.to_ascii_lowercase().contains("pytest");
        }
    }
    if root.join("manage.py").is_file() {
        techs.insert("python".to_string());
        techs.insert("django".to_string());
        sources.insert("manage.py".to_string());
        let prefix = py_runner.unwrap_or("python ");
        commands.push(make_detected(
            "Django runserver",
            &format!("{prefix}manage.py runserver"),
            "Start the Django development server",
            "manage.py",
            &["python", "django"],
            &["server", "dev"],
        ));
        commands.push(make_detected(
            "Django migrate",
            &format!("{prefix}manage.py migrate"),
            "Apply Django database migrations",
            "manage.py",
            &["python", "django"],
            &["migrate", "database"],
        ));
        commands.push(make_detected(
            "Django test",
            &format!("{prefix}manage.py test"),
            "Run Django tests",
            "manage.py",
            &["python", "django"],
            &["test"],
        ));
    } else if is_python && (mentions_pytest || root.join("tests").is_dir()) {
        let prefix = py_runner.unwrap_or("");
        commands.push(make_detected(
            "Pytest",
            &format!("{prefix}pytest -q"),
            "Run the Python test suite",
            "pyproject.toml",
            &["python"],
            &["test"],
        ));
    }

    // 5. Go (go.mod)
    let go_mod_path = root.join("go.mod");
    if let Ok(text) = std::fs::read_to_string(&go_mod_path) {
        techs.insert("go".to_string());
        sources.insert("go.mod".to_string());
        if name.is_none() {
            name = text
                .lines()
                .find_map(|line| line.strip_prefix("module "))
                .map(|module| module.trim().rsplit('/').next().unwrap_or(module.trim()))
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
        }
        commands.push(make_detected(
            "Go test",
            "go test ./...",
            "Run all Go package tests",
            "go.mod",
            &["go"],
            &["test"],
        ));
        commands.push(make_detected(
            "Go build",
            "go build ./...",
            "Build all Go packages",
            "go.mod",
            &["go"],
            &["build"],
        ));
        if root.join("main.go").is_file() {
            commands.push(make_detected(
                "Go run",
                "go run .",
                "Run the main Go program",
                "go.mod",
                &["go"],
                &["run"],
            ));
        }
    }

    // 6. Docker Compose
    if let Some(compose_file) = find_compose_file(&root) {
        techs.insert("docker".to_string());
        sources.insert(compose_file.clone());
        let compose_path = root.join(&compose_file);
        let text = std::fs::read_to_string(&compose_path).unwrap_or_default();
        let lower = text.to_ascii_lowercase();
        if lower.contains("postgres") {
            techs.insert("postgresql".to_string());
        }
        if lower.contains("redis") {
            techs.insert("redis".to_string());
        }
        if lower.contains("mysql") || lower.contains("mariadb") {
            techs.insert("mysql".to_string());
        }
        if lower.contains("mongo") {
            techs.insert("mongodb".to_string());
        }
        let services = parse_compose_services(&text);
        commands.push(make_detected(
            "Compose up (rebuild)",
            "docker compose up -d --build",
            "Build and start services defined in Docker Compose",
            &compose_file,
            &["docker"],
            &["up", "build", "start"],
        ));
        commands.push(make_detected(
            "Compose status",
            "docker compose ps",
            "List running Docker Compose services",
            &compose_file,
            &["docker"],
            &["status", "ps"],
        ));
        commands.push(make_detected(
            "Compose logs",
            "docker compose logs -f --tail 100",
            "Follow recent logs from all Compose services",
            &compose_file,
            &["docker"],
            &["logs"],
        ));
        commands.push(make_detected(
            "Compose down",
            "docker compose down",
            "Stop and remove Compose containers and network",
            &compose_file,
            &["docker"],
            &["stop", "down"],
        ));
        for service in services.into_iter().take(MAX_COMPOSE_SERVICES) {
            commands.push(make_detected(
                &format!("Logs: {service}"),
                &format!("docker compose logs -f --tail 100 {service}"),
                &format!("Follow logs for Compose service `{service}`"),
                &compose_file,
                &["docker"],
                &["logs", &service],
            ));
        }
    }

    // 7. Makefile
    for makefile in ["Makefile", "makefile", "GNUmakefile"] {
        let path = root.join(makefile);
        if let Ok(text) = std::fs::read_to_string(&path) {
            sources.insert(makefile.to_string());
            for target in parse_make_targets(&text).into_iter().take(MAX_MAKE_TARGETS) {
                commands.push(make_detected(
                    &format!("make {target}"),
                    &format!("make {target}"),
                    &format!("Run Makefile target `{target}`"),
                    makefile,
                    &["build"],
                    &["make", &target],
                ));
            }
            break;
        }
    }

    // 8. justfile
    for justfile in ["justfile", "Justfile"] {
        let path = root.join(justfile);
        if let Ok(text) = std::fs::read_to_string(&path) {
            sources.insert(justfile.to_string());
            for recipe in parse_just_recipes(&text).into_iter().take(MAX_JUST_RECIPES) {
                commands.push(make_detected(
                    &format!("just {recipe}"),
                    &format!("just {recipe}"),
                    &format!("Run justfile recipe `{recipe}`"),
                    justfile,
                    &["build"],
                    &["just", &recipe],
                ));
            }
            break;
        }
    }

    // 9. Helpful git shortcuts when inside a git repo
    if root.join(".git").exists() && commands.is_empty() {
        sources.insert(".git".to_string());
        commands.push(make_detected(
            "Git status",
            "git status",
            "Check working tree status",
            ".git",
            &["git"],
            &["status"],
        ));
        commands.push(make_detected(
            "Git recent commits",
            "git log --oneline -n 10",
            "Show the last 10 commits",
            ".git",
            &["git"],
            &["log", "history"],
        ));
    }

    dedupe_commands(&mut commands);

    let resolved_name = name
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            root.file_name()
                .and_then(|n| n.to_str())
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| "workspace".to_string());

    let context = WorkspaceContext {
        root,
        name: resolved_name,
        technologies: techs.into_iter().collect(),
        package_manager,
        sources: sources.into_iter().collect(),
        commands,
    };
    if context.is_empty() {
        None
    } else {
        Some(context)
    }
}

fn push_cargo_commands(commands: &mut Vec<DetectedCommand>, workspace: bool, has_bin: bool) {
    let scope = if workspace { " --workspace" } else { "" };
    commands.push(make_detected(
        "Cargo check",
        &format!("cargo check{scope}"),
        "Type-check Rust code without producing binaries",
        "Cargo.toml",
        &["rust"],
        &["check", "build"],
    ));
    commands.push(make_detected(
        "Cargo test",
        &format!("cargo test{scope}"),
        "Run the Rust test suite",
        "Cargo.toml",
        &["rust"],
        &["test"],
    ));
    commands.push(make_detected(
        "Cargo build",
        &format!("cargo build{scope}"),
        "Build the Rust project",
        "Cargo.toml",
        &["rust"],
        &["build"],
    ));
    if has_bin {
        commands.push(make_detected(
            "Cargo run",
            "cargo run",
            "Build and run the main Rust binary",
            "Cargo.toml",
            &["rust"],
            &["run"],
        ));
    }
    commands.push(make_detected(
        "Cargo clippy",
        &format!("cargo clippy{scope} --all-targets -- -D warnings"),
        "Run Clippy lints strictly",
        "Cargo.toml",
        &["rust"],
        &["lint", "clippy"],
    ));
    commands.push(make_detected(
        "Cargo fmt check",
        "cargo fmt --all -- --check",
        "Check Rust formatting without modifying files",
        "Cargo.toml",
        &["rust"],
        &["format", "lint"],
    ));
}

fn detect_js_package_manager(root: &Path) -> Option<String> {
    if root.join("pnpm-lock.yaml").is_file() {
        Some("pnpm".to_string())
    } else if root.join("yarn.lock").is_file() {
        Some("yarn".to_string())
    } else if root.join("bun.lockb").is_file() || root.join("bun.lock").is_file() {
        Some("bun".to_string())
    } else if root.join("package-lock.json").is_file() || root.join("package.json").is_file() {
        Some("npm".to_string())
    } else {
        None
    }
}

fn format_pm_script(pm: &str, script: &str) -> String {
    match (pm, script) {
        ("npm", "test" | "start") => format!("npm {script}"),
        ("npm", _) => format!("npm run {script}"),
        ("pnpm", _) => format!("pnpm {script}"),
        ("yarn", _) => format!("yarn {script}"),
        ("bun", "test" | "start") => format!("bun {script}"),
        ("bun", _) => format!("bun run {script}"),
        _ => format!("{pm} run {script}"),
    }
}

fn has_js_dep(pkg: &serde_json::Value, dep: &str) -> bool {
    for section in ["dependencies", "devDependencies", "peerDependencies"] {
        if pkg
            .get(section)
            .and_then(|v| v.as_object())
            .is_some_and(|map| map.contains_key(dep))
        {
            return true;
        }
    }
    false
}

fn find_compose_file(root: &Path) -> Option<String> {
    [
        "compose.yml",
        "compose.yaml",
        "docker-compose.yml",
        "docker-compose.yaml",
    ]
    .iter()
    .find(|name| root.join(name).is_file())
    .map(|name| (*name).to_string())
}

/// Extract top-level service names under `services:` without a full YAML crate.
fn parse_compose_services(text: &str) -> Vec<String> {
    let mut in_services = false;
    let mut service_indent: Option<usize> = None;
    let mut services = Vec::new();
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw_line.chars().take_while(|ch| *ch == ' ').count();
        if indent == 0 {
            in_services = trimmed == "services:" || trimmed.starts_with("services: ");
            service_indent = None;
            continue;
        }
        if !in_services {
            continue;
        }
        let expected = *service_indent.get_or_insert(indent);
        if indent == expected {
            if let Some(key) = trimmed.strip_suffix(':') {
                let name = key.trim().trim_matches(|ch| ch == '"' || ch == '\'');
                if !name.is_empty()
                    && !name.starts_with("x-")
                    && name
                        .chars()
                        .all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '_')
                {
                    services.push(name.to_string());
                }
            }
        }
    }
    services
}

/// Extract non-internal named Makefile targets.
fn parse_make_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with('\t') || line.starts_with(' ') || line.starts_with('#') {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once(':') else {
            continue;
        };
        // Skip variable assignments (`FOO := bar`, `FOO ::= bar`).
        if rhs.starts_with('=') {
            continue;
        }
        let name = lhs.trim();
        if name.is_empty()
            || name.starts_with('.')
            || name.starts_with('_')
            || name.contains('%')
            || name.contains('$')
            || name.contains('=')
            || name.contains(' ')
            || name.contains('/')
        {
            continue;
        }
        if seen.insert(name.to_string()) {
            targets.push(name.to_string());
        }
    }
    targets
}

/// Extract top-level recipes from a `justfile`.
fn parse_just_recipes(text: &str) -> Vec<String> {
    let mut recipes = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in text.lines() {
        if raw.starts_with(' ')
            || raw.starts_with('\t')
            || raw.starts_with('#')
            || raw.starts_with('@')
        {
            continue;
        }
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("set ")
            || trimmed.starts_with("import")
            || trimmed.starts_with("alias ")
            || trimmed.starts_with("mod ")
            || trimmed.starts_with("export ")
        {
            continue;
        }
        let Some((lhs, _)) = trimmed.split_once(':') else {
            continue;
        };
        // Skip variable assignments (`foo := bar`).
        if lhs.ends_with('=') || trimmed.contains(":=") {
            continue;
        }
        let recipe = lhs.split_whitespace().next().unwrap_or("");
        if recipe.is_empty()
            || recipe.starts_with('_')
            || !recipe
                .chars()
                .all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '_')
        {
            continue;
        }
        if seen.insert(recipe.to_string()) {
            recipes.push(recipe.to_string());
        }
    }
    recipes
}

fn make_detected(
    name: &str,
    command: &str,
    description: &str,
    source: &str,
    extra_tech: &[&str],
    extra_tags: &[&str],
) -> DetectedCommand {
    let suggestion = suggest::suggest(command, None);
    let mut technologies: Vec<String> = suggestion.technologies;
    technologies.extend(extra_tech.iter().map(|t| (*t).to_string()));
    let technologies = normalize_list(technologies, true);

    let mut tags: Vec<String> = suggestion.tags;
    tags.push("detected".to_string());
    tags.extend(extra_tags.iter().map(|t| normalize_tag(t)));
    let tags = normalize_list(tags, true);

    let risk = risk::classify(command).risk;
    DetectedCommand {
        name: name.to_string(),
        command: command.to_string(),
        description: description.to_string(),
        category: suggestion.category,
        tags,
        technologies,
        source: source.to_string(),
        risk,
    }
}

fn dedupe_commands(commands: &mut Vec<DetectedCommand>) {
    let mut seen = BTreeSet::new();
    commands.retain(|cmd| seen.insert(cmd.command.trim().to_ascii_lowercase()));
}

fn truncate_inline(text: &str, width: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= width {
        single
    } else {
        let mut out: String = single.chars().take(width.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_rust_workspace_and_walks_up_from_subdir() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("crates/app/src");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/app\"]\n",
        )
        .unwrap();
        let ctx = detect(&nested).expect("workspace detected");
        assert_eq!(ctx.root, dir.path());
        assert!(ctx.technologies.contains(&"rust".to_string()));
        assert!(ctx
            .commands
            .iter()
            .any(|c| c.command == "cargo test --workspace"));
        assert!(ctx
            .commands
            .iter()
            .any(|c| c.command == "cargo clippy --workspace --all-targets -- -D warnings"));
    }

    #[test]
    fn detects_node_scripts_with_pnpm_and_nextjs() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pnpm-lock.yaml"), "lockfileVersion: 9\n").unwrap();
        std::fs::write(
            dir.path().join("package.json"),
            r#"{
                "name": "my-web",
                "dependencies": { "next": "16.0.0" },
                "devDependencies": { "typescript": "5.0.0" },
                "scripts": { "dev": "next dev", "build": "next build", "test": "vitest" }
            }"#,
        )
        .unwrap();
        let ctx = detect(dir.path()).unwrap();
        assert_eq!(ctx.name, "my-web");
        assert_eq!(ctx.package_manager.as_deref(), Some("pnpm"));
        assert!(ctx.technologies.contains(&"nextjs".to_string()));
        assert!(ctx.technologies.contains(&"typescript".to_string()));
        assert!(ctx.commands.iter().any(|c| c.command == "pnpm dev"));
        assert!(ctx.commands.iter().any(|c| c.command == "pnpm build"));
        assert!(ctx.commands.iter().any(|c| c.command == "pnpm test"));
    }

    #[test]
    fn detects_compose_services_and_databases() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("docker-compose.yml"),
            "services:\n  api:\n    image: node:22\n  db:\n    image: postgres:16\n  x-anchor:\n    restart: always\n",
        )
        .unwrap();
        let ctx = detect(dir.path()).unwrap();
        assert!(ctx.technologies.contains(&"docker".to_string()));
        assert!(ctx.technologies.contains(&"postgresql".to_string()));
        assert!(ctx
            .commands
            .iter()
            .any(|c| c.command == "docker compose up -d --build"));
        assert!(ctx
            .commands
            .iter()
            .any(|c| c.command == "docker compose logs -f --tail 100 api"));
        assert!(ctx
            .commands
            .iter()
            .any(|c| c.command == "docker compose logs -f --tail 100 db"));
        assert!(!ctx.commands.iter().any(|c| c.command.contains("x-anchor")));
    }

    #[test]
    fn detects_makefile_justfile_django_and_go() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("manage.py"), "# django\n").unwrap();
        std::fs::write(
            dir.path().join("Makefile"),
            "VAR := 1\n.PHONY: lint\n_internal:\n\techo hi\nlint:\n\tcargo clippy\nbuild: lint\n\tcargo build\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("justfile"),
            "set shell := [\"bash\", \"-c\"]\nfoo := \"bar\"\ndev:\n\tcargo run\n_hidden:\n\techo no\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("go.mod"), "module example.com/demo\n").unwrap();
        let ctx = detect(dir.path()).unwrap();
        assert!(ctx.technologies.contains(&"django".to_string()));
        assert!(ctx.technologies.contains(&"go".to_string()));
        assert!(ctx.commands.iter().any(|c| c.command == "make lint"));
        assert!(ctx.commands.iter().any(|c| c.command == "make build"));
        assert!(!ctx.commands.iter().any(|c| c.command.contains("_internal")));
        assert!(!ctx.commands.iter().any(|c| c.command.contains("VAR")));
        assert!(ctx.commands.iter().any(|c| c.command == "just dev"));
        assert!(!ctx.commands.iter().any(|c| c.command.contains("_hidden")));
        assert!(ctx.commands.iter().any(|c| c.command == "go test ./..."));
    }

    #[test]
    fn empty_directory_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        let got = detect(dir.path());
        assert!(
            got.is_none(),
            "expected None for {}, got {got:?}",
            dir.path().display()
        );
    }
}
