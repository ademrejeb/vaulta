//! Search/retrieval benchmark on 10,000 commands.
//!
//!     cargo run --release -p vaulta-cli --example bench_search

use std::time::Instant;

use vaulta_core::models::{new_id, now, Command, CommandSource, Risk};
use vaulta_core::repo::VaultStore;
use vaulta_core::search::{SearchEngine, SearchQuery};
use vaulta_search::HybridSearch;
use vaulta_storage::SqliteStore;

fn sample_command(index: usize) -> Command {
    let (text, tech, tags): (String, &str, Vec<&str>) = match index % 8 {
        0 => (
            format!("docker compose -f compose-{index}.yml up -d --build"),
            "docker",
            vec!["docker", "compose", "build"],
        ),
        1 => (
            "git log --oneline --graph --decorate --all".to_string(),
            "git",
            vec!["git", "history"],
        ),
        2 => (
            "kubectl get pods -A -o wide".to_string(),
            "kubernetes",
            vec!["kubernetes", "pods"],
        ),
        3 => (
            "cargo build --release".to_string(),
            "rust",
            vec!["rust", "build"],
        ),
        4 => (
            "npm install --save-dev typescript".to_string(),
            "nodejs",
            vec!["nodejs", "install"],
        ),
        5 => (
            "pg_dump -U postgres app > backup.sql".to_string(),
            "postgresql",
            vec!["database", "backup"],
        ),
        6 => (
            "systemctl restart nginx".to_string(),
            "systemd",
            vec!["systemd", "restart"],
        ),
        _ => (
            "Get-Process | Sort-Object CPU -Descending | Select-Object -First 10".to_string(),
            "powershell",
            vec!["powershell", "processes"],
        ),
    };
    let stamp = now();
    Command {
        id: new_id(),
        name: format!("{tech} command {}", index % 100),
        command: text,
        description: format!("{tech} operation generated for the benchmark"),
        explanation: String::new(),
        category: tech.to_string(),
        shell: None,
        cwd: None,
        env: vec![],
        example: String::new(),
        notes: String::new(),
        tags: tags.iter().map(|tag| tag.to_string()).collect(),
        technologies: vec![tech.to_string()],
        projects: vec![if index % 2 == 0 {
            "Techverse"
        } else {
            "Django"
        }
        .to_string()],
        risk: Risk::Normal,
        source: CommandSource::Manual,
        favorite: index % 25 == 0,
        usage_count: (index % 40) as i64,
        created_at: stamp,
        updated_at: stamp,
        last_used_at: if index % 3 == 0 { Some(stamp) } else { None },
    }
}

fn percentile(values: &mut [f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    let index = ((values.len() - 1) as f64 * p).round() as usize;
    values[index]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let store = SqliteStore::open(temp.path().join("bench.db"))?;
    let count = 10_000;

    let insert_start = Instant::now();
    for index in 0..count {
        store.insert_command(&sample_command(index))?;
    }
    let insert_elapsed = insert_start.elapsed();

    let engine = HybridSearch::new(true, true);
    let queries = [
        "rebuild docker containers",
        "undo last commit but keep changes",
        "check which ports are occupied",
        "list kubernetes pods",
        "backup postgres database",
        "rust build release",
        "docker compose",
        "logs",
        "systemctl restart service",
        "top processes by cpu",
    ];

    // Warm up the page cache and FTS index.
    let _ = engine.search(&store, &SearchQuery::new("docker compose").with_limit(20))?;

    let mut latencies = Vec::new();
    let mut result_counts = Vec::new();
    for _round in 0..5 {
        for query in queries {
            let started = Instant::now();
            let response = engine.search(&store, &SearchQuery::new(query).with_limit(20))?;
            latencies.push(started.elapsed().as_secs_f64() * 1000.0);
            result_counts.push(response.hits.len());
        }
    }

    let retrieval_start = Instant::now();
    let prefix_source = store
        .all_commands()?
        .into_iter()
        .take(100)
        .map(|command| command.id[..8].to_string())
        .collect::<Vec<_>>();
    for prefix in &prefix_source {
        let _ = store.find_command_by_prefix(prefix)?;
    }
    let retrieval_per_call = retrieval_start.elapsed().as_secs_f64() * 1000.0 / 100.0;

    let avg = latencies.iter().sum::<f64>() / latencies.len() as f64;
    let sorted = latencies.clone();
    println!("Vaulta benchmark — release build");
    println!("commands           {count}");
    println!(
        "index build        {:.2} s ({:.1} ms/command)",
        insert_elapsed.as_secs_f64(),
        insert_elapsed.as_secs_f64() * 1000.0 / count as f64
    );
    println!("search samples     {}", latencies.len());
    println!("search avg         {avg:.2} ms");
    println!(
        "search p50         {:.2} ms",
        percentile(&mut sorted.clone(), 0.50)
    );
    println!(
        "search p95         {:.2} ms",
        percentile(&mut sorted.clone(), 0.95)
    );
    println!(
        "search max         {:.2} ms",
        percentile(&mut sorted.clone(), 1.0)
    );
    println!(
        "avg results        {:.1}",
        result_counts.iter().sum::<usize>() as f64 / result_counts.len() as f64
    );
    println!("retrieval avg      {retrieval_per_call:.2} ms (prefix lookup)");
    println!("database           {}", store.path().display());
    println!(
        "database bytes     {}",
        std::fs::metadata(store.path())
            .map(|meta| meta.len())
            .unwrap_or(0)
    );
    Ok(())
}
