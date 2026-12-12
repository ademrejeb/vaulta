//! Vaulta terminal user interface.
//!
//! A keyboard-first dashboard over the same application services as the CLI.
//! Child processes and workflows run on worker threads; the event loop only
//! renders state and answers confirmation dialogs.

pub mod background;
pub mod events;
pub mod state;
pub mod ui;

use std::io::stdout;
use std::sync::Arc;
use std::time::Duration;

use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use vaulta_core::{Result, Vaulta};

use crate::state::App;

type Tui = Terminal<CrosstermBackend<std::io::Stdout>>;

pub fn run(vaulta: Arc<Vaulta>) -> Result<()> {
    install_panic_hook();
    let mut app = App::new(vaulta)?;
    enable_raw_mode()?;
    let mut out = stdout();
    execute!(out, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(out);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;
    let result = event_loop(&mut terminal, &mut app);
    restore_terminal(&mut terminal);
    result
}

fn event_loop(terminal: &mut Tui, app: &mut App) -> Result<()> {
    loop {
        terminal.draw(|frame| ui::draw(frame, app))?;
        if event::poll(Duration::from_millis(80))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    if let Err(error) = app.on_key(key) {
                        app.set_error(error.to_string());
                    }
                }
                Event::Resize(_, _) => {}
                _ => {}
            }
        }
        app.poll_background();
        if app.should_quit {
            break;
        }
    }
    Ok(())
}

fn restore_terminal(terminal: &mut Tui) {
    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), LeaveAlternateScreen);
        previous(info);
    }));
}
