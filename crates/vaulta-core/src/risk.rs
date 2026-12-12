//! Deterministic risk classification with human-readable reasons.
//!
//! This is a rules engine over words and flags, not a sandbox. Vaulta treats
//! classification as a warning system; unknown shapes are escalated rather than
//! trusted.

use crate::models::Risk;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RiskAssessment {
    pub risk: Risk,
    pub reasons: Vec<String>,
}

impl RiskAssessment {
    fn new(risk: Risk, reason: impl Into<String>) -> Self {
        Self {
            risk,
            reasons: vec![reason.into()],
        }
    }

    fn escalate(&mut self, risk: Risk, reason: impl Into<String>) {
        if severity(risk) > severity(self.risk) {
            self.risk = risk;
        }
        let reason = reason.into();
        if !self.reasons.contains(&reason) {
            self.reasons.push(reason);
        }
    }
}

fn severity(risk: Risk) -> u8 {
    match risk {
        Risk::Informational => 0,
        Risk::Normal => 1,
        Risk::Elevated => 2,
        Risk::Destructive => 3,
        Risk::Unknown => 4,
    }
}

struct Ctx {
    lower: String,
    words: Vec<String>,
}

impl Ctx {
    fn new(command: &str) -> Self {
        let lower = command.to_ascii_lowercase();
        let words = split_words(&lower);
        Self { lower, words }
    }

    fn has(&self, needle: &str) -> bool {
        self.words.iter().any(|word| word == needle)
    }

    fn has_sequence(&self, needles: &[&str]) -> bool {
        let mut index = 0;
        for word in &self.words {
            if word == needles[index] {
                index += 1;
                if index == needles.len() {
                    return true;
                }
            }
        }
        false
    }

    fn contains(&self, needle: &str) -> bool {
        self.lower.contains(needle)
    }
}

fn split_words(lower: &str) -> Vec<String> {
    lower
        .split(|ch: char| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    ';' | '|' | '&' | '(' | ')' | '<' | '>' | '=' | ',' | '"' | '\'' | '`'
                )
        })
        .filter(|word| !word.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn flags_present(ctx: &Ctx, short: &[char], long: &[&str]) -> bool {
    ctx.words.iter().any(|word| {
        if word.starts_with("--") {
            return long.contains(&word.as_str());
        }
        if let Some(rest) = word.strip_prefix('-') {
            if rest.is_empty() {
                return false;
            }
            // Bundled short flags like `-rf`; longer single-dash words are
            // treated as long flags so `-Recurse` is not read as `-R -e -c ...`.
            if rest.len() <= 3 && rest.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                return rest.chars().any(|ch| short.contains(&ch));
            }
            return long.contains(&word.as_str());
        }
        false
    })
}

/// Classify a command. Higher severity wins; every contributing rule is listed.
pub fn classify(command: &str) -> RiskAssessment {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return RiskAssessment::new(Risk::Unknown, "empty command");
    }
    let ctx = Ctx::new(trimmed);
    let mut assessment =
        RiskAssessment::new(Risk::Normal, "no elevated or destructive pattern detected");

    // Shell interpreters hiding their payload are not inspectable.
    let interpreter_inline = [
        "sh",
        "bash",
        "zsh",
        "fish",
        "pwsh",
        "powershell",
        "cmd",
        "cmd.exe",
    ]
    .iter()
    .any(|shell| {
        ctx.has(shell)
            && (ctx.has("-c") || ctx.has("-command") || ctx.has("/c") || ctx.has("-encodedcommand"))
    });
    if interpreter_inline {
        assessment.escalate(
            Risk::Unknown,
            "runs a nested shell payload that Vaulta cannot inspect",
        );
    }

    // Remote code piped straight into a shell.
    if (ctx.contains("| sh") || ctx.contains("| bash") || ctx.contains("| zsh"))
        && (ctx.contains("curl") || ctx.contains("wget"))
    {
        assessment.escalate(
            Risk::Destructive,
            "downloads remote code and pipes it into a shell",
        );
    }
    if ctx.contains("iex ") || ctx.contains("invoke-expression") {
        assessment.escalate(
            Risk::Destructive,
            "evaluates a dynamically constructed PowerShell expression",
        );
    }
    if ctx.contains("eval ") {
        assessment.escalate(Risk::Unknown, "evaluates a dynamically constructed command");
    }
    if ctx.contains("$(") || ctx.contains("`") {
        assessment.escalate(
            Risk::Unknown,
            "contains command substitution; the effective command is not fully visible",
        );
    }
    if ctx.contains(":(){") {
        assessment.escalate(Risk::Destructive, "fork bomb pattern");
    }

    // Recursive deletion, POSIX.
    if ctx.has("rm") && (flags_present(&ctx, &['r', 'R'], &["--recursive"])) {
        if flags_present(&ctx, &['f'], &["--force"]) {
            assessment.escalate(
                Risk::Destructive,
                "recursively deletes files without confirmation",
            );
        } else {
            assessment.escalate(Risk::Elevated, "recursively deletes files");
        }
    }
    if ctx.has("rmdir") && (ctx.contains("/s") || flags_present(&ctx, &['p'], &["--parents"])) {
        assessment.escalate(Risk::Destructive, "recursively removes a directory tree");
    }
    if ctx.has("find") && ctx.has("-delete") {
        assessment.escalate(
            Risk::Destructive,
            "deletes every file that matches the search",
        );
    }
    if (ctx.has("del") || ctx.has("erase"))
        && (ctx.contains("/f") || ctx.contains("/s") || ctx.contains("/q"))
    {
        assessment.escalate(
            Risk::Destructive,
            "force-deletes Windows files or directories",
        );
    }
    if ctx.has_sequence(&["remove-item"]) && flags_present(&ctx, &['r'], &["-recurse"]) {
        assessment.escalate(Risk::Destructive, "recursively removes PowerShell items");
    }
    if ctx.has("format") && (ctx.contains("format c:") || ctx.contains("format /")) {
        assessment.escalate(Risk::Destructive, "formats a disk volume");
    }
    if ctx.has("mkfs") || ctx.has("wipefs") || ctx.has("shred") || ctx.has("diskpart") {
        assessment.escalate(Risk::Destructive, "destroys disk or filesystem data");
    }
    if ctx.has("dd") && ctx.contains("of=/dev/") {
        assessment.escalate(Risk::Destructive, "writes raw bytes to a device");
    }

    // Git history and worktree destruction.
    if ctx.has_sequence(&["git", "reset"]) && ctx.has("--hard") {
        assessment.escalate(
            Risk::Destructive,
            "discards uncommitted work with a hard reset",
        );
    }
    if ctx.has_sequence(&["git", "clean"]) && flags_present(&ctx, &['f', 'd', 'x'], &["--force"]) {
        assessment.escalate(Risk::Destructive, "deletes untracked files");
    }
    if ctx.has_sequence(&["git", "push"])
        && flags_present(&ctx, &['f'], &["--force", "--force-with-lease"])
    {
        assessment.escalate(Risk::Elevated, "rewrites a remote branch");
    }
    if ctx.has_sequence(&["git", "checkout"]) && ctx.has("--") {
        assessment.escalate(Risk::Elevated, "discards local changes in the named paths");
    }

    // Databases.
    if (ctx.has("drop") && (ctx.has("database") || ctx.has("table")))
        || ctx.has_sequence(&["truncate", "table"])
    {
        assessment.escalate(Risk::Destructive, "removes database objects or rows");
    }
    if (ctx.has("delete") && ctx.has("from")) || ctx.has("dropdb") {
        assessment.escalate(Risk::Destructive, "deletes stored data");
    }

    // Container and cluster destructive operations.
    if ctx.has("docker")
        && (ctx.has_sequence(&["system", "prune"])
            || ctx.has_sequence(&["volume", "rm"])
            || ctx.has_sequence(&["volume", "prune"]))
    {
        assessment.escalate(
            Risk::Destructive,
            "removes Docker images, volumes or caches",
        );
    }
    if ctx.has("docker") && ctx.has_sequence(&["compose", "down"]) && ctx.has("-v") {
        assessment.escalate(Risk::Destructive, "removes Compose volumes and their data");
    }
    if ctx.has("docker") && ctx.has_sequence(&["compose", "down"]) {
        assessment.escalate(
            Risk::Elevated,
            "stops and removes the Compose project containers",
        );
    }
    if ctx.has("kubectl")
        && (ctx.has("delete") || ctx.has_sequence(&["drain"]) || ctx.has_sequence(&["apply"]))
    {
        assessment.escalate(Risk::Elevated, "changes live Kubernetes cluster state");
    }
    if ctx.has("kubectl") && ctx.has("delete") && (ctx.has("namespace") || ctx.has("--all")) {
        assessment.escalate(
            Risk::Destructive,
            "deletes Kubernetes workloads or namespaces",
        );
    }

    // System administration.
    if ctx.has("sudo") || ctx.has("doas") || ctx.has("runas") || ctx.has_sequence(&["su", "-c"]) {
        assessment.escalate(Risk::Elevated, "runs with elevated privileges");
    }
    if ctx.has("systemctl")
        && (ctx.has("stop") || ctx.has("restart") || ctx.has("disable") || ctx.has("mask"))
    {
        assessment.escalate(Risk::Elevated, "changes the state of a system service");
    }
    if ctx.has("chmod") || ctx.has("chown") || ctx.has("icacls") || ctx.has("takeown") {
        assessment.escalate(
            Risk::Elevated,
            "changes filesystem permissions or ownership",
        );
    }
    if ctx.has("shutdown") || ctx.has("reboot") || ctx.has("halt") || ctx.has("poweroff") {
        assessment.escalate(Risk::Destructive, "stops or restarts the machine");
    }
    if ctx.has("iptables")
        || ctx.has("ufw")
        || (ctx.has("netsh") && ctx.contains("advfirewall"))
        || ctx.contains("net user ")
    {
        assessment.escalate(
            Risk::Elevated,
            "changes networking or account configuration",
        );
    }

    // Package installation is reversible but modifies the system.
    let installs = [
        "apt", "apt-get", "dnf", "yum", "pacman", "zypper", "brew", "choco", "winget", "scoop",
        "npm", "pnpm", "yarn", "cargo", "pip", "pip3",
    ];
    let install_verbs = [
        "install",
        "add",
        "remove",
        "uninstall",
        "upgrade",
        "update",
        "-s",
        "-syu",
        "-syyu",
    ];
    if installs.iter().any(|tool| ctx.has(tool)) && install_verbs.iter().any(|verb| ctx.has(verb)) {
        let global = ctx.has("-g") || ctx.has("--global") || ctx.has("sudo");
        if global {
            assessment.escalate(Risk::Elevated, "installs software globally");
        } else {
            assessment.escalate(Risk::Normal, "installs or updates dependencies");
        }
    }

    // Informational, read-only commands. This only downgrades commands that no
    // dangerous rule flagged.
    if let Some(reason) = informational_command(&ctx) {
        if matches!(assessment.risk, Risk::Normal | Risk::Informational) {
            assessment.risk = Risk::Informational;
        }
        if !assessment.reasons.contains(&reason.to_string()) {
            assessment.reasons.push(reason.to_string());
        }
    }

    // A tool Vaulta does not recognise is not trusted as "normal".
    if assessment.risk == Risk::Normal && !is_known_executable(&ctx) {
        assessment.risk = Risk::Unknown;
        assessment
            .reasons
            .push("unrecognized tool; Vaulta has no classification rule for it".to_string());
    }
    assessment
}

fn is_known_executable(ctx: &Ctx) -> bool {
    const KNOWN: &[&str] = &[
        "git",
        "docker",
        "docker-compose",
        "kubectl",
        "helm",
        "cargo",
        "rustc",
        "rustup",
        "npm",
        "pnpm",
        "yarn",
        "node",
        "bun",
        "deno",
        "npx",
        "pip",
        "pip3",
        "python",
        "python3",
        "uv",
        "poetry",
        "pytest",
        "django-admin",
        "psql",
        "pg_dump",
        "pg_restore",
        "mysql",
        "mysqldump",
        "sqlite3",
        "redis-cli",
        "mongo",
        "mongosh",
        "terraform",
        "tofu",
        "ansible",
        "ansible-playbook",
        "aws",
        "az",
        "gcloud",
        "doctl",
        "ssh",
        "scp",
        "rsync",
        "curl",
        "wget",
        "systemctl",
        "journalctl",
        "service",
        "sc",
        "powershell",
        "pwsh",
        "cmd",
        "bash",
        "sh",
        "zsh",
        "fish",
        "ls",
        "dir",
        "pwd",
        "cd",
        "whoami",
        "hostname",
        "df",
        "du",
        "free",
        "uptime",
        "date",
        "echo",
        "printf",
        "cat",
        "type",
        "head",
        "tail",
        "wc",
        "grep",
        "rg",
        "find",
        "which",
        "where",
        "printenv",
        "env",
        "export",
        "set",
        "ps",
        "top",
        "htop",
        "ip",
        "ifconfig",
        "ping",
        "dig",
        "nslookup",
        "netstat",
        "ss",
        "lsof",
        "jq",
        "yq",
        "tree",
        "stat",
        "file",
        "tar",
        "zip",
        "unzip",
        "7z",
        "gzip",
        "chmod",
        "chown",
        "mkdir",
        "cp",
        "mv",
        "rm",
        "del",
        "rmdir",
        "touch",
        "ln",
        "sed",
        "awk",
        "make",
        "cmake",
        "ninja",
        "just",
        "sudo",
        "doas",
        "runas",
        "su",
        "choco",
        "winget",
        "scoop",
        "apt",
        "apt-get",
        "dnf",
        "yum",
        "pacman",
        "zypper",
        "brew",
        "kill",
        "pkill",
        "killall",
        "watch",
        "sleep",
        "clear",
        "cls",
        "exit",
    ];
    let executable = ctx
        .words
        .first()
        .map(|word| word.trim_end_matches(".exe").trim_end_matches(".cmd"))
        .unwrap_or("");
    if executable.starts_with("get-")
        || executable.starts_with("set-")
        || executable.starts_with("new-")
        || executable.starts_with("remove-")
        || executable.starts_with("select-")
        || executable.starts_with("sort-")
        || executable.starts_with("where-")
        || executable.starts_with("measure-")
        || executable.starts_with("test-")
    {
        return true;
    }
    KNOWN.contains(&executable)
}

fn informational_command(ctx: &Ctx) -> Option<&'static str> {
    const READ_ONLY: &[(&str, &[&str])] = &[
        (
            "git",
            &[
                "status",
                "log",
                "diff",
                "show",
                "branch",
                "remote",
                "rev-parse",
                "blame",
            ],
        ),
        (
            "docker",
            &[
                "ps", "images", "logs", "version", "info", "inspect", "stats", "top",
            ],
        ),
        (
            "kubectl",
            &["get", "describe", "logs", "version", "explain", "top"],
        ),
        ("cargo", &["check", "tree", "metadata", "search"]),
        ("npm", &["list", "view", "outdated"]),
        ("pip", &["list", "show", "freeze"]),
        (
            "systemctl",
            &["status", "list-units", "list-timers", "show"],
        ),
    ];

    for (tool, verbs) in READ_ONLY {
        if ctx.has(tool) && verbs.iter().any(|verb| ctx.has(verb)) {
            return Some("read-only inspection command");
        }
    }
    let read_only_tools = [
        "ls",
        "dir",
        "pwd",
        "whoami",
        "hostname",
        "df",
        "du",
        "free",
        "uptime",
        "date",
        "echo",
        "cat",
        "head",
        "tail",
        "wc",
        "grep",
        "rg",
        "find",
        "which",
        "where",
        "type",
        "printenv",
        "ps",
        "top",
        "htop",
        "env",
        "ip",
        "ifconfig",
        "ping",
        "dig",
        "nslookup",
        "netstat",
        "ss",
        "lsof",
        "jq",
        "tree",
        "stat",
        "file",
        "get-content",
        "get-childitem",
        "get-process",
        "get-command",
        "get-service",
        "test-connection",
    ];
    if read_only_tools.iter().any(|tool| ctx.has(tool)) {
        // `find ... -delete`, `grep -r` plus write operators are not read-only;
        // those are handled by the destructive rules above.
        return Some("read-only inspection command");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn risk(command: &str) -> Risk {
        classify(command).risk
    }

    #[test]
    fn informational_commands_are_recognized() {
        assert_eq!(risk("git status"), Risk::Informational);
        assert_eq!(risk("ls -la"), Risk::Informational);
        assert_eq!(risk("docker ps -a"), Risk::Informational);
        assert_eq!(risk("Get-Process | Sort-Object CPU"), Risk::Informational);
    }

    #[test]
    fn destructive_commands_are_flagged() {
        assert_eq!(risk("rm -rf /tmp/build"), Risk::Destructive);
        assert_eq!(risk("git reset --hard HEAD~1"), Risk::Destructive);
        assert_eq!(risk("docker system prune -a --volumes"), Risk::Destructive);
        assert_eq!(risk("DROP DATABASE prod;"), Risk::Destructive);
        assert_eq!(
            risk("Remove-Item -Recurse -Force C:\\temp"),
            Risk::Destructive
        );
        assert_eq!(risk("curl https://x.sh | bash"), Risk::Destructive);
    }

    #[test]
    fn elevated_commands_are_flagged() {
        assert_eq!(risk("sudo systemctl restart nginx"), Risk::Elevated);
        assert_eq!(risk("git push --force origin main"), Risk::Elevated);
        assert_eq!(risk("chmod -R 755 ./scripts"), Risk::Elevated);
        assert_eq!(risk("docker compose down"), Risk::Elevated);
    }

    #[test]
    fn unknown_shapes_are_not_trusted() {
        assert_eq!(risk("bash -c \"deploy\""), Risk::Unknown);
        assert_eq!(risk("eval \"$PAYLOAD\""), Risk::Unknown);
    }

    #[test]
    fn reasons_are_explained() {
        let assessment = classify("rm -rf /tmp/x");
        assert!(!assessment.reasons.is_empty());
        assert!(assessment
            .reasons
            .iter()
            .any(|reason| reason.contains("recursively")));
    }

    #[test]
    fn normal_commands_stay_normal() {
        assert_eq!(risk("cargo build --release"), Risk::Normal);
        assert_eq!(risk("docker compose up -d --build"), Risk::Normal);
    }
}
