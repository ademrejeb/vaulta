//! CLI integration tests: real binary, temporary VAULTA_HOME, JSON shapes and
//! exit codes. No test touches the developer's own database or profiles.

use std::path::Path;
use std::process::{Command, Output};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::Value;
use tempfile::TempDir;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_vaulta")
}

fn home() -> TempDir {
    tempfile::tempdir().unwrap()
}

fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(bin())
        .env("VAULTA_HOME", home)
        .env_remove("VAULTA_DB")
        .env_remove("VAULTA_CONFIG")
        .env_remove("VAULTA_PASSPHRASE")
        .env_remove("VAULTA_SYNC_DIR")
        .env("NO_COLOR", "1")
        .args(args)
        .output()
        .unwrap()
}

fn ok(home: &Path, args: &[&str]) -> Output {
    let output = run(home, args);
    assert!(
        output.status.success(),
        "command {:?} failed with {:?}\nstdout: {}\nstderr: {}",
        args,
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn json(output: Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "invalid JSON ({error}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

fn seed(home: &Path) {
    ok(
        home,
        &[
            "add",
            "docker compose up -d --build",
            "--name",
            "Rebuild stack",
            "--project",
            "Techverse",
        ],
    );
    ok(
        home,
        &["add", "git reset --soft HEAD~1", "--name", "Undo commit"],
    );
}

#[test]
fn help_lists_every_documented_command() {
    let home = home();
    let output = ok(home.path(), &["--help"]);
    let text = String::from_utf8_lossy(&output.stdout);
    for command in [
        "add", "search", "template", "workflow", "capture", "init", "export", "import", "sync",
        "doctor", "config",
    ] {
        assert!(text.contains(command), "missing {command} in help");
    }
}

#[test]
fn add_list_and_json_are_stable() {
    let home = home();
    seed(home.path());
    let listed = json(ok(home.path(), &["list", "--json"]));
    assert_eq!(listed["count"], 2);
    let commands = listed["commands"].as_array().unwrap();
    assert!(commands
        .iter()
        .any(|command| command["name"] == "Rebuild stack"));
    assert_eq!(commands[0]["risk"], "normal");

    let human = ok(home.path(), &["list"]);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains("Rebuild stack"));
    assert!(text.contains("docker compose up -d --build"));
}

#[test]
fn search_finds_intent_and_returns_reasons() {
    let home = home();
    seed(home.path());
    let response = json(ok(
        home.path(),
        &["search", "undo last commit but keep changes", "--json"],
    ));
    assert_eq!(response["hits"][0]["command"]["name"], "Undo commit");
    let reasons = response["hits"][0]["reasons"].as_array().unwrap();
    assert!(reasons
        .iter()
        .any(|reason| reason.as_str().unwrap_or("").contains("intent")));

    let human = ok(
        home.path(),
        &["search", "rebuild docker containers", "--explain"],
    );
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains("Rebuild stack"));
    assert!(text.contains("intent:"));
}

#[test]
fn search_without_query_or_filter_is_a_usage_error() {
    let home = home();
    let output = run(home.path(), &["search"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("provide a query"));
}

#[test]
fn missing_command_exits_3_with_json_error_on_stderr() {
    let home = home();
    let output = run(home.path(), &["show", "deadbeef", "--json"]);
    assert_eq!(output.status.code(), Some(3));
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "not_found");
    assert!(error["error"]["hint"]
        .as_str()
        .unwrap()
        .contains("vaulta list"));
}

#[test]
fn favorite_unfavorite_and_delete_round_trip() {
    let home = home();
    seed(home.path());
    let first = json(ok(home.path(), &["list", "--json"]))["commands"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(home.path(), &["favorite", &first]);
    let favorites = json(ok(home.path(), &["list", "--favorite", "--json"]));
    assert_eq!(favorites["count"], 1);
    ok(home.path(), &["unfavorite", &first]);
    ok(home.path(), &["delete", &first, "--yes"]);
    let listed = json(ok(home.path(), &["list", "--json"]));
    assert_eq!(listed["count"], 1);
}

#[test]
fn destructive_commands_need_force_and_dry_run_never_executes() {
    let home = home();
    ok(
        home.path(),
        &["add", "rm -rf /tmp/vaulta-test", "--name", "Danger"],
    );
    let listed = json(ok(home.path(), &["list", "--json"]));
    let id = listed["commands"][0]["id"].as_str().unwrap().to_string();

    let refused = run(home.path(), &["run", &id, "--yes"]);
    assert_eq!(refused.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--force"));

    let dry = ok(
        home.path(),
        &["run", &id, "--yes", "--force", "--dry-run", "--json"],
    );
    let dry_json = json(dry);
    assert_eq!(dry_json["dry_run"], true);
}

#[test]
fn templates_resolve_defaults_and_report_missing_values() {
    let home = home();
    ok(
        home.path(),
        &[
            "template",
            "add",
            "--name",
            "Logs",
            "--content",
            "docker logs -f {{container}}",
            "--variable",
            "container=api",
        ],
    );
    let resolved = json(ok(
        home.path(),
        &["template", "use", "Logs", "--print", "--json"],
    ));
    assert_eq!(resolved["command"], "docker logs -f api");

    ok(
        home.path(),
        &[
            "template",
            "add",
            "--name",
            "SSH",
            "--content",
            "ssh {{user}}@{{host}}",
            "--variable",
            "user",
            "--variable",
            "host",
        ],
    );
    let missing = run(home.path(), &["template", "use", "SSH", "--json"]);
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("missing variable"));
}

#[test]
fn workflows_run_with_yes_and_persist_history() {
    let home = home();
    ok(
        home.path(),
        &[
            "workflow",
            "add",
            "--name",
            "Smoke",
            "--step",
            "Version::git --version",
        ],
    );
    ok(home.path(), &["workflow", "run", "Smoke", "--yes"]);
    let runs = json(ok(home.path(), &["workflow", "runs", "--json"]));
    assert_eq!(runs["count"], 1);
    assert_eq!(runs["runs"][0]["status"], "success");
    assert!(runs["runs"][0]["steps"][0]["stdout"]
        .as_str()
        .unwrap()
        .contains("git"));
}

#[test]
fn config_get_set_and_unknown_keys() {
    let home = home();
    ok(home.path(), &["config", "init"]);
    ok(home.path(), &["config", "set", "search.max_results", "42"]);
    let value = ok(home.path(), &["config", "get", "search.max_results"]);
    assert_eq!(String::from_utf8_lossy(&value.stdout).trim(), "42");
    let invalid = run(home.path(), &["config", "set", "nope.nope", "1"]);
    assert_eq!(invalid.status.code(), Some(2));
    let bad_shell = run(
        home.path(),
        &["config", "set", "general.default_shell", "tcsh"],
    );
    assert_eq!(bad_shell.status.code(), Some(2));
}

#[test]
fn capture_ingests_spool_redacts_and_promotes() {
    let home = home();
    let spool = home.path().join("spool");
    std::fs::create_dir_all(&spool).unwrap();
    let command = "export API_KEY=ghp_abcdefghijklmnopqrstuvwxyz0123456789";
    let line = format!(
        "{}|bash|0|{}|{}",
        chrono::Utc::now().to_rfc3339(),
        STANDARD.encode("/work/app"),
        STANDARD.encode(command)
    );
    std::fs::write(spool.join("bash.spool"), format!("{line}\n")).unwrap();

    let listed = json(ok(home.path(), &["capture", "list", "--json"]));
    assert_eq!(listed["ingested"], 1);
    let captures = listed["captures"].as_array().unwrap();
    assert_eq!(captures[0]["redacted"], true);
    assert!(!captures[0]["command"]
        .as_str()
        .unwrap()
        .contains("ghp_abcdefghijklmnopqrstuvwxyz0123456789"));
    let id = captures[0]["id"].as_str().unwrap().to_string();
    ok(
        home.path(),
        &["capture", "promote", &id, "--name", "API key test"],
    );
    let commands = json(ok(home.path(), &["list", "--json"]));
    assert_eq!(commands["count"], 1);
    assert_eq!(commands["commands"][0]["source"], "captured");
}

#[test]
fn encrypted_export_imports_into_a_second_install() {
    let source = home();
    let target = home();
    seed(source.path());
    let export_path = source.path().join("backup.vaulta");
    let output = ok(
        source.path(),
        &[
            "export",
            "--output",
            export_path.to_str().unwrap(),
            "--encrypted",
            "--passphrase",
            "correct horse",
            "--json",
        ],
    );
    let summary = json(output);
    assert_eq!(summary["encrypted"], true);
    assert_eq!(summary["commands"], 2);

    let wrong = run(
        target.path(),
        &[
            "import",
            export_path.to_str().unwrap(),
            "--passphrase",
            "wrong passphrase",
        ],
    );
    assert_eq!(wrong.status.code(), Some(6));

    let imported = json(ok(
        target.path(),
        &[
            "import",
            export_path.to_str().unwrap(),
            "--passphrase",
            "correct horse",
            "--json",
        ],
    ));
    assert_eq!(imported["report"]["added_commands"], 2);
    let commands = json(ok(target.path(), &["list", "--json"]));
    assert_eq!(commands["count"], 2);
    let rebuild = commands["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|command| command["name"] == "Rebuild stack")
        .unwrap();
    assert_eq!(rebuild["projects"][0], "Techverse");
}

#[test]
fn export_refuses_to_overwrite_and_import_reports_dry_run() {
    let home_dir = home();
    seed(home_dir.path());
    let path = home_dir.path().join("export.vaulta");
    ok(
        home_dir.path(),
        &["export", "--output", path.to_str().unwrap()],
    );
    let again = run(
        home_dir.path(),
        &["export", "--output", path.to_str().unwrap()],
    );
    assert_eq!(again.status.code(), Some(2));

    let dry = json(ok(
        home_dir.path(),
        &["import", path.to_str().unwrap(), "--dry-run", "--json"],
    ));
    assert_eq!(dry["report"]["added_commands"], 0);
    assert_eq!(dry["report"]["skipped_commands"], 2);
}

#[test]
fn shell_integration_prints_marked_blocks() {
    let home = home();
    let output = ok(home.path(), &["init", "bash", "--print"]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("# >>> vaulta integration >>>"));
    assert!(text.contains("capture.enabled"));
    assert!(text.contains("VAULTA_HOME="));
}

#[test]
fn doctor_reports_checks_as_json() {
    let home = home();
    seed(home.path());
    let output = run(home.path(), &["doctor", "--json"]);
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let checks = value["checks"].as_array().unwrap();
    assert!(checks
        .iter()
        .any(|check| check["name"] == "database integrity" && check["ok"] == true));
    assert!(checks
        .iter()
        .any(|check| check["name"] == "full-text index"));
    // Exit code is 1 when shell hooks are absent; the JSON must still be valid.
    assert!(matches!(output.status.code(), Some(0) | Some(1)));
}

#[test]
fn json_error_shape_is_machine_readable() {
    let home = home();
    let output = run(home.path(), &["template", "show", "missing", "--json"]);
    let value: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(value["error"]["code"], "not_found");
    assert!(value["error"]["message"].is_string());
}

#[test]
fn stats_and_history_are_available() {
    let home = home();
    seed(home.path());
    ok(home.path(), &["search", "docker"]);
    let stats = json(ok(home.path(), &["stats", "--json"]));
    assert_eq!(stats["commands"], 2);
    let history = json(ok(home.path(), &["history", "--json"]));
    assert_eq!(history["searches"].as_array().unwrap().len(), 1);
    ok(home.path(), &["history", "--clear"]);
    let history = json(ok(home.path(), &["history", "--json"]));
    assert!(history["searches"].as_array().unwrap().is_empty());
}

#[test]
fn suggestions_and_stale_lists_are_available() {
    let home = home();
    seed(home.path());
    ok(home.path(), &["project", "use", "Techverse"]);
    let suggestions = json(ok(home.path(), &["suggest", "--json"]));
    assert!(!suggestions["commands"].as_array().unwrap().is_empty());
    let stale = json(ok(home.path(), &["stale", "--days", "0", "--json"]));
    assert_eq!(stale["count"], 2);
}

#[test]
fn project_context_and_filters_work() {
    let home = home();
    ok(
        home.path(),
        &["project", "add", "Techverse", "--tech", "rust,docker"],
    );
    ok(home.path(), &["project", "use", "Techverse"]);
    let current = ok(home.path(), &["project", "current"]);
    assert_eq!(String::from_utf8_lossy(&current.stdout).trim(), "Techverse");
    seed(home.path());
    let filtered = json(ok(
        home.path(),
        &["search", "", "--project", "Techverse", "--json"],
    ));
    assert_eq!(filtered["hits"].as_array().unwrap().len(), 1);
}

fn contains_key(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(map) => {
            map.contains_key(key) || map.values().any(|item| contains_key(item, key))
        }
        Value::Array(items) => items.iter().any(|item| contains_key(item, key)),
        _ => false,
    }
}

fn seed_advise_knowledge(home: &Path) {
    ok(
        home,
        &[
            "add",
            "docker compose up -d --build",
            "--name",
            "Rebuild stack",
            "--project",
            "Techverse",
            "--description",
            "Rebuild the docker compose stack",
        ],
    );
    ok(
        home,
        &[
            "template",
            "add",
            "--name",
            "Docker logs",
            "--content",
            "docker logs -f {{container}}",
            "--variable",
            "container",
        ],
    );
    ok(
        home,
        &[
            "workflow",
            "add",
            "--name",
            "Rebuild docker stack",
            "--step",
            "Build::docker compose build",
            "--step",
            "Up::docker compose up -d --build",
        ],
    );
}

#[test]
fn advise_returns_one_valid_read_only_bundle() {
    let home = home();
    seed_advise_knowledge(home.path());
    let output = ok(
        home.path(),
        &[
            "advise",
            "rebuild docker stack",
            "--project",
            "Techverse",
            "--json",
        ],
    );
    let bundle = json(output);
    assert_eq!(bundle["schema"], "vaulta.advise/v1");
    assert_eq!(bundle["task"], "rebuild docker stack");
    assert_eq!(bundle["project"], "Techverse");
    assert!(bundle["summary"].as_str().unwrap().contains("Rebuild"));
    assert_eq!(bundle["workflow"]["name"], "Rebuild docker stack");
    assert!(!bundle["workflow"]["steps"].as_array().unwrap().is_empty());
    let commands = bundle["commands"].as_array().unwrap();
    assert!(commands
        .iter()
        .any(|command| command["name"] == "Rebuild stack"));
    let templates = bundle["templates"].as_array().unwrap();
    assert!(templates.iter().any(|template| {
        template["name"] == "Docker logs"
            && template["variables"][0]["name"] == "container"
            && template["variables"][0]["required"] == true
            && template["variables"][0]["default"].is_null()
    }));
    assert!(!bundle["suggested_next"].as_array().unwrap().is_empty());
    assert!(bundle["warnings"].is_array());
    for key in ["run", "executed", "stdout", "stderr"] {
        assert!(
            !contains_key(&bundle, key),
            "advise bundle must not contain execution key `{key}`"
        );
    }
}

#[test]
fn advise_respects_token_budget_and_marks_truncation() {
    let home = home();
    seed_advise_knowledge(home.path());
    let bundle = json(ok(
        home.path(),
        &[
            "advise",
            "rebuild docker stack with compose and logs",
            "--budget",
            "200",
            "--json",
        ],
    ));
    assert_eq!(bundle["schema"], "vaulta.advise/v1");
    assert_eq!(bundle["truncated"], true);
    let estimated = bundle["estimated_tokens"].as_u64().unwrap();
    assert!(estimated <= 220, "estimated_tokens = {estimated}");
    assert!(bundle["workflow"].is_null() || bundle["workflow"].is_object());
    assert!(bundle["commands"].is_array());
    assert!(bundle["templates"].is_array());
}

#[test]
fn advise_empty_task_is_a_usage_error() {
    let home = home();
    let output = run(home.path(), &["advise", "   ", "--json"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("provide a task"));
}

#[test]
fn capability_manifest_is_read_only_and_machine_readable() {
    let home = home();
    let output = ok(home.path(), &["capabilities"]);
    let payload = json(output);
    assert_eq!(payload["schema_version"], 1);
    assert_eq!(payload["name"], "vaulta");
    assert_eq!(payload["safety"]["executes_commands"], false);
    let commands = payload["commands"].as_array().unwrap();
    assert!(commands.iter().any(|command| command["name"] == "search"));
    let advise = commands
        .iter()
        .find(|command| command["name"] == "advise")
        .unwrap();
    assert_eq!(advise["read_only"], true);
    assert_eq!(advise["argv"][2], "{{task}}");
    for field in ["task", "project", "tech", "budget"] {
        assert!(advise["input_schema"]["properties"].get(field).is_some());
    }
    assert!(commands.iter().all(|command| command["read_only"] == true));
}

#[test]
fn auto_detects_syncs_and_is_idempotent() {
    let home = home();
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("pnpm-lock.yaml"), "lockfileVersion: 9\n").unwrap();
    std::fs::write(
        repo.path().join("package.json"),
        r#"{
            "name": "zero-entry-app",
            "scripts": { "dev": "next dev", "test": "vitest" }
        }"#,
    )
    .unwrap();
    std::fs::write(
        repo.path().join("docker-compose.yml"),
        "services:\n  api:\n    image: node:22\n  db:\n    image: postgres:16\n",
    )
    .unwrap();
    let dir = repo.path().to_str().unwrap();

    // 1. suggest works on a completely empty DB
    let suggested = json(ok(home.path(), &["suggest", "--dir", dir, "--json"]));
    assert_eq!(suggested["project"], "zero-entry-app");
    assert!(suggested["commands"].as_array().unwrap().is_empty());
    let detected = suggested["detected"].as_array().unwrap();
    assert!(detected.iter().any(|c| c["command"] == "pnpm dev"));
    assert!(detected
        .iter()
        .any(|c| c["command"] == "docker compose up -d --build"));

    // 2. advise works on an empty DB using workspace auto-detection
    let advice = json(ok(
        home.path(),
        &["advise", "run tests", "--dir", dir, "--json"],
    ));
    assert_eq!(advice["schema"], "vaulta.advise/v1");
    assert_eq!(advice["project"], "zero-entry-app");
    assert!(advice["commands"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["command"] == "pnpm test"));
    for key in ["run", "executed", "stdout", "stderr"] {
        assert!(!contains_key(&advice, key));
    }

    // 3. auto --dry-run does not save anything
    let dry = json(ok(
        home.path(),
        &["auto", "--dir", dir, "--dry-run", "--json"],
    ));
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["workspace"]["name"], "zero-entry-app");
    let listed = json(ok(home.path(), &["list", "--json"]));
    assert_eq!(listed["count"], 0);

    // 4. auto registers project and saves commands
    let first = json(ok(home.path(), &["auto", "--dir", dir, "--json"]));
    assert_eq!(first["workspace"]["project_created"], true);
    assert_eq!(first["workspace"]["project"]["name"], "zero-entry-app");
    let added = first["workspace"]["commands_added"]
        .as_array()
        .unwrap()
        .len();
    assert!(added >= 6);

    // 5. second auto is completely idempotent
    let second = json(ok(home.path(), &["auto", "--dir", dir, "--json"]));
    assert_eq!(second["workspace"]["project_created"], false);
    assert_eq!(
        second["workspace"]["commands_added"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(second["workspace"]["commands_skipped"], added);
}
