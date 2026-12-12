//! Export/import and encrypted sync behaviour across two independent installs.

use std::sync::Arc;

use chrono::{Duration, Utc};
use vaulta_core::models::{Command, CommandSource, NewCommand, Risk};
use vaulta_core::repo::VaultStore;
use vaulta_core::snapshot::Snapshot;
use vaulta_core::{Config, Paths, Vaulta};
use vaulta_search::HybridSearch;
use vaulta_storage::SqliteStore;
use vaulta_sync::archive::{self, Archive};
use vaulta_sync::merge::{import_snapshot, ImportOptions};
use vaulta_sync::{pull, push, ImportReport, SyncOptions};

struct Install {
    _temp: tempfile::TempDir,
    service: Vaulta,
    store: Arc<SqliteStore>,
}

fn install() -> Install {
    let temp = tempfile::tempdir().unwrap();
    let paths = Paths::for_base(temp.path()).unwrap();
    paths.ensure().unwrap();
    let store = Arc::new(SqliteStore::open(&paths.db_path).unwrap());
    let config = Config::default();
    let service = Vaulta::new(
        store.clone(),
        Arc::new(HybridSearch::from_config(&config)),
        config,
        paths,
    );
    Install {
        _temp: temp,
        service,
        store,
    }
}

fn command(id: &str, name: &str, text: &str, updated_at: chrono::DateTime<Utc>) -> Command {
    Command {
        id: id.into(),
        name: name.into(),
        command: text.into(),
        description: String::new(),
        explanation: String::new(),
        category: "general".into(),
        shell: None,
        cwd: None,
        env: vec![],
        example: String::new(),
        notes: String::new(),
        tags: vec!["shared".into()],
        technologies: vec!["docker".into()],
        projects: vec![],
        risk: Risk::Normal,
        source: CommandSource::Manual,
        favorite: false,
        usage_count: 0,
        created_at: updated_at,
        updated_at,
        last_used_at: None,
    }
}

fn seed(service: &Vaulta) {
    service.ensure_project("Techverse").unwrap();
    service
        .add_command(NewCommand {
            command: "docker compose up -d --build".into(),
            name: Some("Rebuild".into()),
            tags: vec!["docker".into(), "compose".into()],
            projects: vec!["Techverse".into()],
            ..NewCommand::default()
        })
        .unwrap();
    service
        .add_command(NewCommand {
            command: "git log --oneline --graph".into(),
            name: Some("Graph".into()),
            ..NewCommand::default()
        })
        .unwrap();
    let template = service
        .add_template(vaulta_core::CommandTemplate {
            id: String::new(),
            name: "Logs".into(),
            content: "docker logs -f {{container}}".into(),
            description: String::new(),
            category: "containers".into(),
            shell: None,
            variables: vec![],
            tags: vec!["docker".into()],
            technologies: vec!["docker".into()],
            favorite: true,
            usage_count: 0,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            last_used_at: None,
        })
        .unwrap();
    assert_eq!(template.variables.len(), 1);
    let mut project = service.ensure_project("Techverse").unwrap();
    project.directory = Some("/work/techverse".into());
    service.store().update_project(&project).unwrap();
}

fn archive_bytes(service: &Vaulta, include_captures: bool, passphrase: Option<&str>) -> Vec<u8> {
    let snapshot = service.snapshot(include_captures).unwrap();
    let bytes = archive::to_json(&Archive::new(snapshot), true).unwrap();
    match passphrase {
        Some(passphrase) => vaulta_security::encrypt(&bytes, passphrase).unwrap(),
        None => bytes,
    }
}

#[test]
fn encrypted_export_round_trips_every_relationship() {
    let source = install();
    seed(&source.service);
    let bytes = archive_bytes(&source.service, false, Some("correct horse"));
    assert!(vaulta_security::is_encrypted(&bytes));

    let target = install();
    let archive = archive::from_bytes(&bytes, Some("correct horse")).unwrap();
    let report = import_snapshot(
        target.store.as_ref(),
        &archive.snapshot,
        &ImportOptions::default(),
    )
    .unwrap();
    assert_eq!(report.added_commands, 2);
    assert_eq!(report.added_templates, 1);
    assert_eq!(report.added_projects, 1);
    assert!(report.conflicts.is_empty());

    let commands = target.service.list_commands(&Default::default()).unwrap();
    assert_eq!(commands.len(), 2);
    let rebuild = commands
        .iter()
        .find(|command| command.name == "Rebuild")
        .unwrap();
    assert_eq!(rebuild.projects, vec!["Techverse"]);
    assert!(rebuild.tags.contains(&"compose".to_string()));
    let templates = target.service.list_templates().unwrap();
    assert_eq!(templates[0].variables.len(), 1);
    assert_eq!(templates[0].tags, vec!["docker"]);
    let project = target
        .service
        .project_by_name("Techverse")
        .unwrap()
        .unwrap();
    assert_eq!(project.directory.as_deref(), Some("/work/techverse"));

    // Re-importing the same archive changes nothing.
    let second = import_snapshot(
        target.store.as_ref(),
        &archive.snapshot,
        &ImportOptions::default(),
    )
    .unwrap();
    assert_eq!(second.added_commands, 0);
    assert_eq!(second.updated_commands, 0);
    assert_eq!(second.skipped_commands, 2);
    assert!(second.conflicts.is_empty());
}

#[test]
fn wrong_passphrase_is_reported_as_such() {
    let source = install();
    seed(&source.service);
    let bytes = archive_bytes(&source.service, false, Some("right passphrase"));
    let error = archive::from_bytes(&bytes, Some("wrong passphrase")).unwrap_err();
    assert!(error.to_string().to_lowercase().contains("passphrase"));
}

#[test]
fn plain_export_excludes_capture_history_by_default() {
    let source = install();
    source
        .service
        .ingest_capture(vaulta_core::CaptureInput {
            command: "git status".into(),
            shell: vaulta_core::Shell::Bash,
            cwd: None,
            executed_at: None,
            exit_code: Some(0),
        })
        .unwrap();
    let snapshot = source.service.snapshot(false).unwrap();
    assert!(snapshot.captures.is_empty());
    let with_captures = source.service.snapshot(true).unwrap();
    assert_eq!(with_captures.captures.len(), 1);
}

#[test]
fn selective_export_filters_commands_by_project() {
    let source = install();
    seed(&source.service);
    let mut snapshot = source.service.snapshot(false).unwrap();
    archive::filter_by_projects(&mut snapshot, &["techverse".to_string()]);
    assert_eq!(snapshot.commands.len(), 1);
    assert_eq!(snapshot.commands[0].name, "Rebuild");
}

#[test]
fn newer_incoming_wins_and_older_becomes_a_conflict() {
    let target = install();
    let now = Utc::now();
    target
        .store
        .insert_command(&command("shared", "Mine", "git status", now))
        .unwrap();

    let older = now - Duration::minutes(5);
    let mut snapshot = Snapshot::new("device-remote");
    snapshot
        .commands
        .push(command("shared", "Theirs", "git status --short", older));
    let report =
        import_snapshot(target.store.as_ref(), &snapshot, &ImportOptions::default()).unwrap();
    assert_eq!(report.skipped_commands, 1);
    assert_eq!(report.conflicts.len(), 1);
    assert_eq!(
        report.conflicts[0].resolution,
        vaulta_sync::Resolution::KeptLocal
    );
    assert_eq!(
        target.store.get_command("shared").unwrap().unwrap().name,
        "Mine"
    );

    let mut newer_snapshot = Snapshot::new("device-remote");
    newer_snapshot.commands.push(command(
        "shared",
        "Theirs",
        "git status --short",
        now + Duration::minutes(5),
    ));
    let report = import_snapshot(
        target.store.as_ref(),
        &newer_snapshot,
        &ImportOptions::default(),
    )
    .unwrap();
    assert_eq!(report.updated_commands, 1);
    assert_eq!(
        target.store.get_command("shared").unwrap().unwrap().name,
        "Theirs"
    );
}

#[test]
fn equal_timestamp_divergence_is_not_silently_overwritten() {
    let target = install();
    let stamp = Utc::now();
    target
        .store
        .insert_command(&command("same", "Local", "git status", stamp))
        .unwrap();
    let mut snapshot = Snapshot::new("device-remote");
    snapshot
        .commands
        .push(command("same", "Remote", "git diff", stamp));
    let report =
        import_snapshot(target.store.as_ref(), &snapshot, &ImportOptions::default()).unwrap();
    assert_eq!(
        report.conflicts[0].resolution,
        vaulta_sync::Resolution::KeptLocalAmbiguous
    );
    assert_eq!(
        target.store.get_command("same").unwrap().unwrap().name,
        "Local"
    );
}

#[test]
fn sync_pushes_pulls_and_propagates_deletions() {
    let remote = tempfile::tempdir().unwrap();
    let a = install();
    let b = install();
    seed(&a.service);
    let options = SyncOptions::new(remote.path(), "shared passphrase");

    let pushed = push(a.store.as_ref(), &options).unwrap();
    assert_eq!(pushed.commands, 2);
    assert!(std::path::Path::new(remote.path())
        .join(&pushed.key)
        .exists());

    let pulled = pull(b.store.as_ref(), &options).unwrap();
    assert_eq!(pulled.devices.len(), 1);
    assert_eq!(pulled.import.added_commands, 2);
    assert_eq!(
        b.service.list_commands(&Default::default()).unwrap().len(),
        2
    );

    // Deleting on A propagates as a tombstone to B.
    let target = a
        .service
        .list_commands(&Default::default())
        .unwrap()
        .into_iter()
        .find(|command| command.name == "Graph")
        .unwrap();
    a.service.delete_command(&target.id).unwrap();
    push(a.store.as_ref(), &options).unwrap();
    let pulled = pull(b.store.as_ref(), &options).unwrap();
    assert_eq!(pulled.import.deleted_entities, 1);
    assert_eq!(
        b.service.list_commands(&Default::default()).unwrap().len(),
        1
    );

    let status = vaulta_sync::status(b.store.as_ref(), &options).unwrap();
    assert_eq!(status.provider, "filesystem");
    assert_eq!(status.remote_devices.len(), 1);
    assert!(status.last_pull.is_some());
}

#[test]
fn sync_requires_a_passphrase_and_rejects_corrupt_snapshots() {
    let remote = tempfile::tempdir().unwrap();
    let a = install();
    let bad = SyncOptions::new(remote.path(), "   ");
    assert!(push(a.store.as_ref(), &bad).is_err());

    let options = SyncOptions::new(remote.path(), "passphrase");
    push(a.store.as_ref(), &options).unwrap();
    let b = install();
    // Corrupt another device's snapshot.
    let key = vaulta_sync::snapshot_key("other-device");
    std::fs::create_dir_all(remote.path().join("snapshots")).unwrap();
    std::fs::write(remote.path().join(&key), b"not an archive").unwrap();
    assert!(pull(b.store.as_ref(), &options).is_err());
}

#[test]
fn importing_captures_preserves_redaction_state() {
    let source = install();
    source
        .service
        .ingest_capture(vaulta_core::CaptureInput {
            command: "export API_KEY=ghp_abcdefghijklmnopqrstuvwxyz0123456789".into(),
            shell: vaulta_core::Shell::Zsh,
            cwd: Some("/work".into()),
            executed_at: None,
            exit_code: Some(1),
        })
        .unwrap();
    let snapshot = source.service.snapshot(true).unwrap();
    let target = install();
    let report =
        import_snapshot(target.store.as_ref(), &snapshot, &ImportOptions::default()).unwrap();
    assert_eq!(report.added_captures, 1);
    let captures = target.service.list_captures(None, 10).unwrap();
    assert_eq!(captures.len(), 1);
    assert!(captures[0].redacted);
    assert!(!captures[0]
        .command
        .contains("ghp_abcdefghijklmnopqrstuvwxyz0123456789"));
}

#[test]
fn import_report_serializes_for_machine_output() {
    let report = ImportReport {
        source_device: "device".into(),
        conflicts: vec![],
        ..ImportReport::default()
    };
    let json = serde_json::to_string(&report).unwrap();
    assert!(json.contains("\"source_device\":\"device\""));
}
