//! End-to-end backend tests across core services, SQLite storage and search.

use std::collections::BTreeMap;
use std::sync::Arc;

use vaulta_core::models::{
    CaptureStatus, CommandFilter, CommandTemplate, NewCommand, Shell, TemplateVariable,
    UsageAction, VariableKind, Workflow, WorkflowStep,
};
use vaulta_core::repo::VaultStore;
use vaulta_core::{CaptureInput, Config, Paths, SearchQuery, Vaulta};
use vaulta_search::HybridSearch;
use vaulta_storage::SqliteStore;

struct Harness {
    _temp: tempfile::TempDir,
    service: Vaulta,
    store: Arc<SqliteStore>,
}

fn harness() -> Harness {
    let temp = tempfile::tempdir().unwrap();
    let paths = Paths::for_base(temp.path()).unwrap();
    paths.ensure().unwrap();
    let store = Arc::new(SqliteStore::open(&paths.db_path).unwrap());
    let config = Config::default();
    let search = Arc::new(HybridSearch::from_config(&config));
    let service = Vaulta::new(store.clone(), search, config, paths);
    Harness {
        _temp: temp,
        service,
        store,
    }
}

fn add(service: &Vaulta, command: &str, name: &str, tags: &[&str], projects: &[&str]) {
    let result = service
        .add_command(NewCommand {
            command: command.into(),
            name: Some(name.into()),
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            projects: projects.iter().map(|project| project.to_string()).collect(),
            ..NewCommand::default()
        })
        .unwrap();
    assert_eq!(result.command.name, name);
}

#[test]
fn commands_can_be_added_edited_favorited_and_deleted() {
    let h = harness();
    let added = h
        .service
        .add_command(NewCommand {
            command: "docker compose up -d --build".into(),
            ..NewCommand::default()
        })
        .unwrap();
    let command = added.command;
    assert_eq!(command.technologies, vec!["docker"]);
    assert_eq!(command.category, "containers");
    assert!(command.tags.contains(&"build".to_string()));

    let fetched = h.service.get_command(&command.id[..8]).unwrap();
    assert_eq!(fetched.id, command.id);

    let mut edited = fetched.clone();
    edited.description = "Rebuild the local stack".into();
    edited.tags = vec!["docker".into(), "local".into()];
    h.service.save_command(edited.clone()).unwrap();
    let reloaded = h.service.get_command(&command.id).unwrap();
    assert_eq!(reloaded.description, "Rebuild the local stack");
    assert!(reloaded.tags.contains(&"local".to_string()));

    h.service.set_favorite(&command.id, true).unwrap();
    assert!(h.service.get_command(&command.id).unwrap().favorite);

    let deleted = h.service.delete_command(&command.id).unwrap();
    assert_eq!(deleted.id, command.id);
    assert!(h.service.get_command(&command.id).is_err());
}

#[test]
fn fuzzy_edit_reclassifies_risk() {
    let h = harness();
    let added = h
        .service
        .add_command(NewCommand {
            command: "git status".into(),
            ..NewCommand::default()
        })
        .unwrap();
    let mut command = added.command;
    command.command = "git reset --hard HEAD~1".into();
    let saved = h.service.save_command(command).unwrap();
    assert_eq!(saved.risk, vaulta_core::Risk::Destructive);
}

#[test]
fn search_understands_intent_and_filters() {
    let h = harness();
    add(
        &h.service,
        "docker compose up -d --build",
        "Rebuild the stack",
        &["docker"],
        &["Techverse"],
    );
    add(
        &h.service,
        "git reset --soft HEAD~1",
        "Undo last commit and keep changes",
        &["git"],
        &["Techverse"],
    );
    add(
        &h.service,
        "pg_dump -U postgres my_database > backup.sql",
        "Backup PostgreSQL",
        &["database"],
        &["Django AI Platform"],
    );
    add(
        &h.service,
        "Get-Process | Sort-Object CPU -Descending | Select-Object -First 10",
        "Top processes by CPU",
        &["powershell"],
        &[],
    );

    let intent = h
        .service
        .search(&SearchQuery::new("undo last git commit but keep changes"))
        .unwrap();
    assert_eq!(intent.hits[0].command.command, "git reset --soft HEAD~1");
    assert!(intent.hits[0]
        .reasons
        .iter()
        .any(|reason| reason.starts_with("intent:")));

    let backup = h
        .service
        .search(&SearchQuery::new("backup postgres database"))
        .unwrap();
    assert_eq!(
        backup.hits[0].command.command,
        "pg_dump -U postgres my_database > backup.sql"
    );

    let rebuild = h
        .service
        .search(&SearchQuery::new("rebuild docker containers"))
        .unwrap();
    assert_eq!(
        rebuild.hits[0].command.command,
        "docker compose up -d --build"
    );

    let fuzzy = h
        .service
        .search(&SearchQuery::new("dockr compose up"))
        .unwrap();
    assert_eq!(
        fuzzy.hits[0].command.command,
        "docker compose up -d --build"
    );

    let filtered = h
        .service
        .search(&SearchQuery {
            project: Some("Techverse".into()),
            ..SearchQuery::new("")
        })
        .unwrap();
    assert_eq!(filtered.hits.len(), 2);
    assert!(filtered
        .hits
        .iter()
        .all(|hit| hit.command.projects.contains(&"Techverse".to_string())));

    let filtered_tech = h
        .service
        .search(&SearchQuery {
            technology: Some("docker".into()),
            ..SearchQuery::new("")
        })
        .unwrap();
    assert_eq!(filtered_tech.hits.len(), 1);

    let history = h.service.search_history(10).unwrap();
    assert!(!history.is_empty());
}

#[test]
fn listing_and_stats_reflect_usage() {
    let h = harness();
    add(&h.service, "git status", "Status", &[], &[]);
    add(&h.service, "git log --oneline", "Log", &[], &[]);
    let commands = h.service.list_commands(&CommandFilter::default()).unwrap();
    assert_eq!(commands.len(), 2);

    let first = &commands[0];
    h.service
        .mark_used(&first.id, UsageAction::Copy, Some(Shell::Bash), None, None)
        .unwrap();
    let stats = h.service.stats().unwrap();
    assert_eq!(stats.commands, 2);
    assert_eq!(stats.total_uses, 1);
    assert!(!h.service.recent_commands(5).unwrap().is_empty());
    let usage = h.service.usage_history(&first.id, 10).unwrap();
    assert_eq!(usage.len(), 1);
}

#[test]
fn templates_validate_and_resolve() {
    let h = harness();
    let template = h
        .service
        .add_template(CommandTemplate {
            id: String::new(),
            name: "Container logs".into(),
            content: "docker logs -f {{container}}".into(),
            description: String::new(),
            category: "containers".into(),
            shell: Some(Shell::Bash),
            variables: vec![],
            tags: vec!["docker".into()],
            technologies: vec!["docker".into()],
            favorite: false,
            usage_count: 0,
            created_at: vaulta_core::now(),
            updated_at: vaulta_core::now(),
            last_used_at: None,
        })
        .unwrap();
    assert_eq!(template.variables.len(), 1);
    assert_eq!(template.variables[0].name, "container");

    let resolved = h
        .service
        .resolve_template(
            &template.id,
            BTreeMap::from([("container".to_string(), "api".to_string())]),
        )
        .unwrap();
    assert_eq!(resolved.command, "docker logs -f api");
    assert_eq!(resolved.risk, vaulta_core::Risk::Informational);

    let missing = h.service.resolve_template(&template.id, BTreeMap::new());
    assert!(missing.is_err());

    let mut with_port = template.clone();
    with_port.id = String::new();
    with_port.name = "SSH".into();
    with_port.content = "ssh {{user}}@{{host}} -p {{port}}".into();
    with_port.variables = vec![
        TemplateVariable {
            name: "user".into(),
            label: "User".into(),
            default: Some("deploy".into()),
            required: true,
            kind: VariableKind::Text,
            pattern: None,
            choices: vec![],
        },
        TemplateVariable {
            name: "host".into(),
            label: "Host".into(),
            default: None,
            required: true,
            kind: VariableKind::Text,
            pattern: None,
            choices: vec![],
        },
        TemplateVariable {
            name: "port".into(),
            label: "Port".into(),
            default: Some("22".into()),
            required: true,
            kind: VariableKind::Port,
            pattern: None,
            choices: vec![],
        },
    ];
    let saved = h.service.add_template(with_port).unwrap();
    let resolved = h
        .service
        .resolve_template(
            &saved.id,
            BTreeMap::from([("host".to_string(), "db.local".to_string())]),
        )
        .unwrap();
    assert_eq!(resolved.command, "ssh deploy@db.local -p 22");

    let invalid_port = h.service.resolve_template(
        &saved.id,
        BTreeMap::from([
            ("host".to_string(), "db.local".to_string()),
            ("port".to_string(), "99999".to_string()),
        ]),
    );
    assert!(invalid_port.is_err());

    let cloned = h.service.clone_template(&saved.id, None).unwrap();
    assert!(cloned.name.contains("copy"));
    assert_ne!(cloned.id, saved.id);
}

fn echo_command(text: &str) -> String {
    if cfg!(windows) {
        format!("cmd /c echo {text}")
    } else {
        format!("echo {text}")
    }
}

fn failing_command() -> &'static str {
    if cfg!(windows) {
        "cmd /c exit 1"
    } else {
        "false"
    }
}

#[test]
fn workflows_run_in_order_and_stop_on_error() {
    let h = harness();
    let workflow = h
        .service
        .add_workflow(Workflow {
            id: String::new(),
            name: "Smoke".into(),
            description: String::new(),
            continue_on_error: false,
            created_at: vaulta_core::now(),
            updated_at: vaulta_core::now(),
            last_run_at: None,
            last_status: None,
            steps: vec![
                WorkflowStep {
                    id: String::new(),
                    position: 0,
                    name: "First".into(),
                    command: echo_command("one"),
                    template_id: None,
                    description: String::new(),
                    cwd: None,
                    env: vec![],
                    confirm: false,
                    continue_on_error: None,
                    risk: vaulta_core::Risk::Normal,
                },
                WorkflowStep {
                    id: String::new(),
                    position: 1,
                    name: "Second".into(),
                    command: echo_command("two"),
                    template_id: None,
                    description: String::new(),
                    cwd: None,
                    env: vec![],
                    confirm: false,
                    continue_on_error: None,
                    risk: vaulta_core::Risk::Normal,
                },
            ],
        })
        .unwrap();

    let mut observer = vaulta_core::service::AutoApprove;
    let run = h
        .service
        .run_workflow(
            &workflow.id,
            &vaulta_core::WorkflowRunOptions::default(),
            &mut observer,
        )
        .unwrap();
    assert_eq!(run.status, vaulta_core::RunStatus::Success);
    assert_eq!(run.steps.len(), 2);
    assert!(run
        .steps
        .iter()
        .all(|step| step.status == vaulta_core::RunStatus::Success));
    assert!(run.steps.iter().any(|step| step.stdout.contains("two")));

    let failing = h
        .service
        .add_workflow(Workflow {
            id: String::new(),
            name: "Fails".into(),
            description: String::new(),
            continue_on_error: false,
            created_at: vaulta_core::now(),
            updated_at: vaulta_core::now(),
            last_run_at: None,
            last_status: None,
            steps: vec![
                WorkflowStep {
                    id: String::new(),
                    position: 0,
                    name: "Broken".into(),
                    command: failing_command().into(),
                    template_id: None,
                    description: String::new(),
                    cwd: None,
                    env: vec![],
                    confirm: false,
                    continue_on_error: None,
                    risk: vaulta_core::Risk::Normal,
                },
                WorkflowStep {
                    id: String::new(),
                    position: 1,
                    name: "Never".into(),
                    command: echo_command("never"),
                    template_id: None,
                    description: String::new(),
                    cwd: None,
                    env: vec![],
                    confirm: false,
                    continue_on_error: None,
                    risk: vaulta_core::Risk::Normal,
                },
            ],
        })
        .unwrap();
    let run = h
        .service
        .run_workflow(
            &failing.id,
            &vaulta_core::WorkflowRunOptions::default(),
            &mut vaulta_core::service::AutoApprove,
        )
        .unwrap();
    assert_eq!(run.status, vaulta_core::RunStatus::Failed);
    assert_eq!(run.steps[0].status, vaulta_core::RunStatus::Failed);
    assert_eq!(run.steps[1].status, vaulta_core::RunStatus::Skipped);

    let stored = h.service.workflow_runs(Some(&workflow.id), 5).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].status, vaulta_core::RunStatus::Success);
}

#[test]
fn capture_redacts_secrets_and_promotes() {
    let h = harness();
    let outcome = h
        .service
        .ingest_capture(CaptureInput {
            command: "curl -H 'Authorization: Bearer abcdefghijklmnopqrstuvwx' https://api".into(),
            shell: Shell::Bash,
            cwd: None,
            executed_at: None,
            exit_code: Some(0),
        })
        .unwrap();
    assert!(outcome.stored);
    assert!(outcome.redacted);

    let pending = h
        .service
        .list_captures(Some(CaptureStatus::New), 10)
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert!(!pending[0].command.contains("abcdefghijklmnopqrstuvwx"));
    assert!(pending[0].redacted);

    let duplicate = h
        .service
        .ingest_capture(CaptureInput {
            command: pending[0].command.clone(),
            shell: Shell::Bash,
            cwd: None,
            executed_at: Some(pending[0].executed_at),
            exit_code: Some(0),
        })
        .unwrap();
    assert!(!duplicate.stored);

    let promoted = h
        .service
        .promote_capture(&pending[0].id, Some("API request".into()))
        .unwrap();
    assert_eq!(promoted.name, "API request");
    assert_eq!(promoted.source, vaulta_core::CommandSource::Captured);
    let capture = h.service.get_capture(&pending[0].id).unwrap();
    assert_eq!(capture.status, CaptureStatus::Promoted);
    assert_eq!(capture.promoted_command_id, Some(promoted.id));
}

#[test]
fn capture_exclusions_are_honoured() {
    let temp = tempfile::tempdir().unwrap();
    let paths = Paths::for_base(temp.path()).unwrap();
    paths.ensure().unwrap();
    let store = Arc::new(SqliteStore::open(&paths.db_path).unwrap());
    let mut config = Config::default();
    config.capture.exclude_patterns = vec![r"(?i)secret".to_string()];
    let service = Vaulta::new(
        store,
        Arc::new(HybridSearch::from_config(&config)),
        config,
        paths,
    );
    let outcome = service
        .ingest_capture(CaptureInput {
            command: "echo secret-value".into(),
            shell: Shell::Bash,
            cwd: None,
            executed_at: None,
            exit_code: Some(0),
        })
        .unwrap();
    assert!(!outcome.stored);
    assert!(outcome.skipped_reason.is_some());
}

#[test]
fn projects_are_created_and_resolved_from_directories() {
    let h = harness();
    let project = h.service.ensure_project("Techverse").unwrap();
    assert_eq!(project.name, "Techverse");

    let mut updated = project.clone();
    updated.directory = Some("C:/work/techverse".into());
    h.store.update_project(&updated).unwrap();

    let found = h
        .service
        .project_for_directory("C:\\work\\techverse")
        .unwrap()
        .unwrap();
    assert_eq!(found.name, "Techverse");

    h.service.set_current_project(Some("Techverse")).unwrap();
    assert_eq!(
        h.service.current_project().unwrap().unwrap().name,
        "Techverse"
    );
    h.service.set_current_project(None).unwrap();
    assert!(h.service.current_project().unwrap().is_none());
}

#[test]
fn doctor_reports_a_healthy_installation() {
    let h = harness();
    let checks = h.service.doctor().unwrap();
    assert!(checks.iter().all(|check| check.ok), "{checks:?}");
    assert!(checks
        .iter()
        .any(|check| check.name == "database integrity"));
}

#[test]
fn json_output_is_stable() {
    let h = harness();
    add(&h.service, "docker ps", "Containers", &["docker"], &[]);
    let responses = h.service.search(&SearchQuery::new("containers")).unwrap();
    let json = serde_json::to_string(&responses).unwrap();
    assert!(json.contains("\"engine\":\"hybrid\""));
    assert!(json.contains("\"breakdown\""));
    assert!(json.contains("\"snippet\""));
}
