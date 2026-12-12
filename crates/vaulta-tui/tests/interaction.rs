//! Keyboard-level interaction tests: no terminal required, exercises the same
//! handlers the event loop calls.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use vaulta_core::models::NewCommand;
use vaulta_core::{Config, Paths, Vaulta};
use vaulta_search::HybridSearch;
use vaulta_storage::SqliteStore;
use vaulta_tui::state::{App, Modal, Screen};

fn app_with_commands() -> (tempfile::TempDir, App) {
    let temp = tempfile::tempdir().unwrap();
    let paths = Paths::for_base(temp.path()).unwrap();
    paths.ensure().unwrap();
    let config = Config::default();
    let vaulta = Arc::new(Vaulta::new(
        Arc::new(SqliteStore::open(&paths.db_path).unwrap()),
        Arc::new(HybridSearch::from_config(&config)),
        config,
        paths,
    ));
    vaulta
        .add_command(NewCommand {
            command: "docker compose up -d".into(),
            name: Some("Up".into()),
            ..NewCommand::default()
        })
        .unwrap();
    vaulta
        .add_command(NewCommand {
            command: "git status".into(),
            name: Some("Status".into()),
            ..NewCommand::default()
        })
        .unwrap();
    let app = App::new(vaulta).unwrap();
    (temp, app)
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn type_text(app: &mut App, text: &str) {
    for ch in text.chars() {
        app.on_key(key(KeyCode::Char(ch))).unwrap();
    }
}

#[test]
fn q_quits_and_navigation_moves_selection() {
    let (_temp, mut app) = app_with_commands();
    app.switch_screen(Screen::Commands).unwrap();
    app.on_key(key(KeyCode::Char('j'))).unwrap();
    assert_eq!(app.selected, 1);
    app.on_key(key(KeyCode::Char('k'))).unwrap();
    assert_eq!(app.selected, 0);
    app.on_key(key(KeyCode::Char('G'))).unwrap();
    assert_eq!(app.selected, 1);
    app.on_key(key(KeyCode::Char('q'))).unwrap();
    assert!(app.should_quit);
}

#[test]
fn slash_focuses_search_and_typing_filters() {
    let (_temp, mut app) = app_with_commands();
    app.switch_screen(Screen::Dashboard).unwrap();
    app.on_key(key(KeyCode::Char('/'))).unwrap();
    assert_eq!(app.screen, Screen::Commands);
    assert!(app.search_focus);
    type_text(&mut app, "git");
    assert_eq!(app.query, "git");
    assert_eq!(app.commands.len(), 1);
    assert_eq!(app.commands[0].name, "Status");
    app.on_key(key(KeyCode::Enter)).unwrap();
    assert!(app.detail_open);
    app.on_key(key(KeyCode::Esc)).unwrap();
    assert!(!app.detail_open);
}

#[test]
fn add_command_modal_saves_a_command() {
    let (_temp, mut app) = app_with_commands();
    app.on_key(key(KeyCode::Char('n'))).unwrap();
    assert!(matches!(app.modal, Some(Modal::Input(_))));
    type_text(&mut app, "kubectl get pods -A");
    app.on_key(key(KeyCode::Enter)).unwrap();
    let commands = app.vaulta.list_commands(&Default::default()).unwrap();
    assert_eq!(commands.len(), 3);
    assert!(commands
        .iter()
        .any(|command| command.command == "kubectl get pods -A"));
}

#[test]
fn delete_requires_confirmation_and_removes_the_command() {
    let (_temp, mut app) = app_with_commands();
    app.switch_screen(Screen::Commands).unwrap();
    app.on_key(key(KeyCode::Char('d'))).unwrap();
    assert!(matches!(app.modal, Some(Modal::Confirm(_))));
    assert_eq!(app.commands.len(), 2);
    app.on_key(key(KeyCode::Char('y'))).unwrap();
    assert_eq!(app.commands.len(), 1);
}

#[test]
fn favorite_and_palette_actions_work() {
    let (_temp, mut app) = app_with_commands();
    app.switch_screen(Screen::Commands).unwrap();
    app.on_key(key(KeyCode::Char('f'))).unwrap();
    assert!(app.commands[app.selected].favorite);
    app.on_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL))
        .unwrap();
    assert!(app.palette.is_some());
    type_text(&mut app, "favorites");
    app.on_key(key(KeyCode::Enter)).unwrap();
    assert_eq!(app.screen, Screen::Favorites);
    assert_eq!(app.commands.len(), 1);
}

#[test]
fn palette_filters_and_closes_on_escape() {
    let (_temp, mut app) = app_with_commands();
    app.on_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL))
        .unwrap();
    type_text(&mut app, "settings");
    let palette = app.palette.as_ref().unwrap();
    assert_eq!(palette.filtered().len(), 1);
    app.on_key(key(KeyCode::Esc)).unwrap();
    assert!(app.palette.is_none());
}

#[test]
fn tab_cycles_screens_and_numbers_jump() {
    let (_temp, mut app) = app_with_commands();
    app.on_key(key(KeyCode::Tab)).unwrap();
    assert_eq!(app.screen, Screen::Commands);
    app.on_key(key(KeyCode::Char('5'))).unwrap();
    assert_eq!(app.screen, Screen::Templates);
    app.on_key(key(KeyCode::BackTab)).unwrap();
    assert_eq!(app.screen, Screen::Recent);
}

#[test]
fn template_use_prompts_for_variables() {
    let (_temp, mut app) = app_with_commands();
    let template = app
        .vaulta
        .add_template(vaulta_core::models::CommandTemplate {
            id: String::new(),
            name: "Logs".into(),
            content: "docker logs -f {{container}}".into(),
            description: String::new(),
            category: "containers".into(),
            shell: None,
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
    app.switch_screen(Screen::Templates).unwrap();
    app.on_key(key(KeyCode::Char('u'))).unwrap();
    assert!(matches!(app.modal, Some(Modal::Input(_))));
    type_text(&mut app, "api");
    app.on_key(key(KeyCode::Enter)).unwrap();
    assert!(matches!(app.modal, Some(Modal::Output(_))));
    if let Some(Modal::Output(output)) = &app.modal {
        assert!(output.lines[0].contains("docker logs -f api"));
    }
}

#[test]
fn capture_screen_promotes_after_name_prompt() {
    let (_temp, mut app) = app_with_commands();
    app.vaulta
        .ingest_capture(vaulta_core::CaptureInput {
            command: "cargo test --workspace".into(),
            shell: vaulta_core::Shell::Bash,
            cwd: None,
            executed_at: None,
            exit_code: Some(0),
        })
        .unwrap();
    app.switch_screen(Screen::Capture).unwrap();
    assert_eq!(app.captures.len(), 1);
    app.on_key(key(KeyCode::Char('p'))).unwrap();
    assert!(matches!(app.modal, Some(Modal::Input(_))));
    if let Some(Modal::Input(input)) = &mut app.modal {
        input.value = "Run tests".into();
    }
    app.on_key(key(KeyCode::Enter)).unwrap();
    assert!(app
        .vaulta
        .list_commands(&Default::default())
        .unwrap()
        .iter()
        .any(|command| command.name == "Run tests"));
}

#[test]
fn workflow_run_requires_explicit_confirmation() {
    let (_temp, mut app) = app_with_commands();
    app.vaulta
        .add_workflow(vaulta_core::models::Workflow {
            id: String::new(),
            name: "Noop".into(),
            description: String::new(),
            continue_on_error: false,
            created_at: vaulta_core::now(),
            updated_at: vaulta_core::now(),
            last_run_at: None,
            last_status: None,
            steps: vec![vaulta_core::models::WorkflowStep {
                id: String::new(),
                position: 0,
                name: "One".into(),
                command: "cargo --version".into(),
                template_id: None,
                description: String::new(),
                cwd: None,
                env: vec![],
                confirm: true,
                continue_on_error: None,
                risk: vaulta_core::Risk::Normal,
            }],
        })
        .unwrap();
    app.switch_screen(Screen::Workflows).unwrap();
    app.on_key(key(KeyCode::Char('R'))).unwrap();
    assert!(matches!(app.modal, Some(Modal::Confirm(_))));
    assert!(!app.running);
    app.on_key(key(KeyCode::Esc)).unwrap();
    assert!(app.modal.is_none());
}
