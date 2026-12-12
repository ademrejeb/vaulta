//! Renders every screen and modal into a test buffer. Catches layout panics and
//! verifies the surfaces actually show the data they claim to.

use std::sync::Arc;

use ratatui::backend::TestBackend;
use ratatui::Terminal;
use vaulta_core::models::{new_id, now, NewCommand, Workflow, WorkflowStep};
use vaulta_core::{Config, Paths, Vaulta};
use vaulta_search::HybridSearch;
use vaulta_storage::SqliteStore;
use vaulta_tui::state::{App, Modal, Palette, Screen};

struct Fixture {
    _temp: tempfile::TempDir,
    app: App,
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let paths = Paths::for_base(temp.path()).unwrap();
    paths.ensure().unwrap();
    let store = Arc::new(SqliteStore::open(&paths.db_path).unwrap());
    let config = Config::default();
    let vaulta = Arc::new(Vaulta::new(
        store,
        Arc::new(HybridSearch::from_config(&config)),
        config,
        paths,
    ));
    vaulta
        .add_command(NewCommand {
            command: "docker compose up -d --build".into(),
            name: Some("Rebuild stack".into()),
            projects: vec!["Techverse".into()],
            ..NewCommand::default()
        })
        .unwrap();
    let saved = vaulta
        .add_command(NewCommand {
            command: "git reset --soft HEAD~1".into(),
            name: Some("Undo commit".into()),
            ..NewCommand::default()
        })
        .unwrap();
    vaulta.set_favorite(&saved.command.id, true).unwrap();

    let template = vaulta
        .add_template(vaulta_core::models::CommandTemplate {
            id: String::new(),
            name: "Container logs".into(),
            content: "docker logs -f {{container}}".into(),
            description: "follow logs".into(),
            category: "containers".into(),
            shell: None,
            variables: vec![],
            tags: vec!["docker".into()],
            technologies: vec!["docker".into()],
            favorite: false,
            usage_count: 0,
            created_at: now(),
            updated_at: now(),
            last_used_at: None,
        })
        .unwrap();
    assert_eq!(template.variables.len(), 1);

    vaulta
        .add_workflow(Workflow {
            id: new_id(),
            name: "Restart stack".into(),
            description: "stop, build, start".into(),
            continue_on_error: false,
            created_at: now(),
            updated_at: now(),
            last_run_at: None,
            last_status: None,
            steps: vec![WorkflowStep {
                id: new_id(),
                position: 0,
                name: "Build".into(),
                command: "cargo build".into(),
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
    vaulta.ensure_project("Techverse").unwrap();
    let mut app = App::new(vaulta).unwrap();
    app.stats = app.vaulta.stats().unwrap();
    Fixture { _temp: temp, app }
}

fn render(app: &mut App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| vaulta_tui::ui::draw(frame, app))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    let width = buffer.area.width as usize;
    let mut output = String::new();
    for (index, cell) in buffer.content.iter().enumerate() {
        output.push_str(cell.symbol());
        if (index + 1) % width == 0 {
            output.push('\n');
        }
    }
    output
}

#[test]
fn dashboard_renders_counts_and_branding() {
    let mut fixture = fixture();
    let screen = render(&mut fixture.app, 120, 36);
    assert!(screen.contains("VAULTA"));
    assert!(screen.contains("Overview"));
    assert!(screen.contains("Commands"));
    assert!(screen.contains("2")); // command count
    assert!(screen.contains("ready"));
}

#[test]
fn commands_screen_lists_and_previews_commands() {
    let mut fixture = fixture();
    fixture.app.switch_screen(Screen::Commands).unwrap();
    let screen = render(&mut fixture.app, 140, 40);
    assert!(screen.contains("Rebuild stack"));
    assert!(screen.contains("Undo commit"));
    assert!(screen.contains("docker compose up -d --build"));
    assert!(screen.contains("Preview"));
    assert!(screen.contains("What it does"));
}

#[test]
fn search_results_and_detail_render() {
    let mut fixture = fixture();
    fixture.app.switch_screen(Screen::Commands).unwrap();
    fixture.app.query = "undo last commit".into();
    fixture.app.load_commands().unwrap();
    let screen = render(&mut fixture.app, 140, 40);
    assert!(screen.contains("Undo commit"));
    fixture.app.detail_open = true;
    let screen = render(&mut fixture.app, 140, 40);
    assert!(screen.contains("Undo commit"));
    assert!(screen.contains("What it does"));
    assert!(screen.contains("git reset --soft"));
}

#[test]
fn every_screen_renders_at_two_sizes() {
    let mut fixture = fixture();
    for screen in Screen::ALL {
        fixture.app.switch_screen(screen).unwrap();
        for (width, height) in [(80, 24), (120, 40)] {
            let output = render(&mut fixture.app, width, height);
            assert!(
                output.contains(screen.label())
                    || output.contains("VAULTA")
                    || output.contains("Templates"),
                "{screen:?} at {width}x{height} produced:\n{output}"
            );
        }
    }
}

#[test]
fn templates_workflows_projects_and_capture_render_data() {
    let mut fixture = fixture();
    fixture.app.switch_screen(Screen::Templates).unwrap();
    let screen = render(&mut fixture.app, 120, 36);
    assert!(screen.contains("Container logs"));
    assert!(screen.contains("Variables"));

    fixture.app.switch_screen(Screen::Workflows).unwrap();
    let screen = render(&mut fixture.app, 120, 36);
    assert!(screen.contains("Restart stack"));
    assert!(screen.contains("Build"));

    fixture.app.switch_screen(Screen::Projects).unwrap();
    let screen = render(&mut fixture.app, 120, 36);
    assert!(screen.contains("Techverse"));

    fixture.app.switch_screen(Screen::Technologies).unwrap();
    let screen = render(&mut fixture.app, 120, 36);
    assert!(screen.contains("Technologies"));
    assert!(screen.contains("docker"));
}

#[test]
fn modals_and_palette_render() {
    let mut fixture = fixture();
    fixture.app.modal = Some(Modal::Help);
    let screen = render(&mut fixture.app, 120, 40);
    assert!(screen.contains("Keyboard shortcuts"));
    assert!(screen.contains("Ctrl+K"));

    fixture.app.modal = None;
    fixture.app.palette = Some(Palette::new());
    let screen = render(&mut fixture.app, 120, 40);
    assert!(screen.contains("Command palette"));
    assert!(screen.contains("Add a command"));

    fixture.app.palette = None;
    fixture.app.modal = Some(Modal::Input(vaulta_tui::state::InputModal {
        title: "New command".into(),
        prompt: "Command text".into(),
        value: "docker ps".into(),
        action: vaulta_tui::state::InputAction::AddCommand,
    }));
    let screen = render(&mut fixture.app, 120, 40);
    assert!(screen.contains("New command"));
    assert!(screen.contains("docker ps"));
}

#[test]
fn tiny_terminal_gets_a_readable_message() {
    let mut fixture = fixture();
    let screen = render(&mut fixture.app, 60, 15);
    assert!(screen.contains("too small"));
    assert!(screen.contains("72x20"));
}

#[test]
fn settings_shows_paths_and_configuration() {
    let mut fixture = fixture();
    fixture.app.switch_screen(Screen::Settings).unwrap();
    let screen = render(&mut fixture.app, 120, 40);
    assert!(screen.contains("Configuration"));
    assert!(screen.contains("vaulta.db"));
    assert!(screen.contains("capture enabled"));
    assert!(screen.contains("device id"));
}
