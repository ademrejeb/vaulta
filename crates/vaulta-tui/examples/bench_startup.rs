//! Measures TUI state startup without a terminal.
//!
//!     cargo run --release -p vaulta-tui --example bench_startup

use std::sync::Arc;
use std::time::Instant;

use vaulta_core::models::{NewCommand, Shell};
use vaulta_core::{Config, Paths, Vaulta};
use vaulta_search::HybridSearch;
use vaulta_storage::SqliteStore;
use vaulta_tui::state::App;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let paths = Paths::for_base(temp.path())?;
    paths.ensure()?;
    let store = Arc::new(SqliteStore::open(&paths.db_path)?);
    let config = Config::default();
    let vaulta = Arc::new(Vaulta::new(
        store,
        Arc::new(HybridSearch::from_config(&config)),
        config,
        paths,
    ));
    vaulta.add_command(NewCommand {
        command: "docker compose up -d --build".into(),
        name: Some("Rebuild".into()),
        shell: Some(Shell::Bash),
        ..NewCommand::default()
    })?;

    let mut samples = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        let app = App::new(vaulta.clone())?;
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        drop(app);
    }
    samples.sort_by(f64::total_cmp);
    let avg = samples.iter().sum::<f64>() / samples.len() as f64;
    println!("TUI state startup (no terminal), 20 runs");
    println!("avg   {avg:.2} ms");
    println!("p50   {:.2} ms", samples[samples.len() / 2]);
    println!("max   {:.2} ms", samples.last().unwrap_or(&0.0));
    Ok(())
}
