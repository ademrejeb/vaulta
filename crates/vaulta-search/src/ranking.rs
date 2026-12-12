//! Ranking math. Every component is reported so a result can explain itself.

use chrono::{DateTime, Utc};
use vaulta_core::models::Command;
use vaulta_core::search::ScoreBreakdown;

#[derive(Debug, Clone, Copy)]
pub struct Weights {
    pub exact: f64,
    pub fulltext: f64,
    pub fuzzy: f64,
    pub intent: f64,
    pub metadata: f64,
    pub usage: f64,
    pub recency: f64,
    pub favorite: f64,
    pub semantic: f64,
}

pub const DEFAULT_WEIGHTS: Weights = Weights {
    exact: 3.0,
    fulltext: 2.2,
    fuzzy: 1.8,
    intent: 1.2,
    metadata: 0.8,
    usage: 0.6,
    recency: 0.4,
    favorite: 0.3,
    semantic: 2.0,
};

pub fn usage_score(usage_count: i64) -> f64 {
    ((1.0 + usage_count.max(0) as f64).ln() / 50.0f64.ln()).clamp(0.0, 1.0)
}

/// Half-life of 30 days, counted from the last use (or last edit).
pub fn recency_score(last_used: Option<DateTime<Utc>>, updated: DateTime<Utc>) -> f64 {
    let reference = last_used.unwrap_or(updated);
    let days = (Utc::now() - reference).num_seconds() as f64 / 86_400.0;
    if days <= 0.0 {
        return 1.0;
    }
    0.5f64.powf(days / 30.0)
}

/// Match query words against tags, technologies, projects, category and shell.
pub fn metadata_score(command: &Command, query_words: &[String]) -> f64 {
    if query_words.is_empty() {
        return 0.0;
    }
    let mut matched = 0usize;
    for word in query_words {
        let hit = command
            .tags
            .iter()
            .chain(command.technologies.iter())
            .chain(command.projects.iter())
            .chain(std::iter::once(&command.category))
            .any(|value| value.to_lowercase().contains(word.as_str()))
            || command
                .shell
                .map(|shell| shell.as_str().contains(word.as_str()))
                .unwrap_or(false);
        if hit {
            matched += 1;
        }
    }
    matched as f64 / query_words.len() as f64
}

/// Exact-match quality plus the labels explaining it.
pub fn exact_score(command: &Command, phrase: &str, query_words: &[String]) -> (f64, Vec<String>) {
    if phrase.is_empty() {
        return (0.0, Vec::new());
    }
    let text = command.command.trim().to_lowercase();
    let name = command.name.trim().to_lowercase();
    let mut reasons = Vec::new();
    let mut score: f64 = 0.0;

    if text == phrase {
        return (1.0, vec!["identical command text".to_string()]);
    }
    if name == phrase {
        score = score.max(0.92);
        reasons.push("identical command name".to_string());
    }
    if phrase.chars().count() >= 4 {
        if text.starts_with(phrase) {
            score = score.max(0.88);
            reasons.push("command starts with the query".to_string());
        } else if text.contains(phrase) {
            score = score.max(0.78);
            reasons.push("command contains the query".to_string());
        }
        if name.contains(phrase) {
            score = score.max(0.72);
            reasons.push("name contains the query".to_string());
        }
    }
    if !query_words.is_empty() {
        let mut haystack = format!("{text} {name}");
        for tag in &command.tags {
            haystack.push(' ');
            haystack.push_str(&tag.to_lowercase());
        }
        let matched = query_words
            .iter()
            .filter(|word| haystack.contains(word.as_str()))
            .count();
        if matched > 0 {
            let coverage = matched as f64 / query_words.len() as f64;
            if coverage > score {
                score = coverage * 0.7;
                reasons.push(format!(
                    "{matched}/{} query words present",
                    query_words.len()
                ));
            }
        }
    }
    (score, reasons)
}

pub fn total(breakdown: &ScoreBreakdown, weights: &Weights) -> f64 {
    breakdown.exact * weights.exact
        + breakdown.fulltext * weights.fulltext
        + breakdown.fuzzy * weights.fuzzy
        + breakdown.intent * weights.intent
        + breakdown.metadata * weights.metadata
        + breakdown.usage * weights.usage
        + breakdown.recency * weights.recency
        + breakdown.favorite * weights.favorite
        + breakdown.semantic * weights.semantic
}

/// Split a query into lowercase alphanumeric words.
pub fn query_words(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric() && ch != '-' && ch != '_')
        .filter(|word| !word.is_empty())
        .map(ToString::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaulta_core::models::{new_id, now, CommandSource, Risk};

    fn command(name: &str, text: &str, tags: &[&str], technologies: &[&str]) -> Command {
        Command {
            id: new_id(),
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
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            technologies: technologies.iter().map(|tech| tech.to_string()).collect(),
            projects: vec![],
            risk: Risk::Normal,
            source: CommandSource::Manual,
            favorite: false,
            usage_count: 0,
            created_at: now(),
            updated_at: now(),
            last_used_at: None,
        }
    }

    #[test]
    fn exact_scores_beat_partial_matches() {
        let words = query_words("docker compose up");
        let exact = command("x", "docker compose up", &[], &[]);
        let partial = command("x", "docker compose down", &[], &[]);
        let (exact_quality, _) = exact_score(&exact, "docker compose up", &words);
        let (partial_quality, _) = exact_score(&partial, "docker compose up", &words);
        assert!(exact_quality > partial_quality);
    }

    #[test]
    fn metadata_score_reads_tags_and_technologies() {
        let command = command("x", "docker ps", &["containers"], &["docker"]);
        assert_eq!(
            metadata_score(&command, &query_words("docker containers")),
            1.0
        );
        assert_eq!(metadata_score(&command, &query_words("kubernetes")), 0.0);
    }

    #[test]
    fn usage_and_recency_are_bounded() {
        assert_eq!(usage_score(0), 0.0);
        assert!((0.0..=1.0).contains(&usage_score(100)));
        assert!((0.0..=1.0).contains(&recency_score(None, now())));
    }
}
