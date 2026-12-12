//! Vaulta hybrid search.
//!
//! Layers, strongest first:
//! 1. exact command/name/tag matching,
//! 2. SQLite FTS5 (bm25-ordered, prefix queries),
//! 3. fuzzy matching over name/command/description,
//! 4. deterministic intent phrases ("undo last commit"),
//! 5. optional semantic embeddings when a provider is configured.
//!
//! Ranking is a weighted sum; every contribution is returned with the hit so
//! `vaulta search --explain` can show *why* something matched.

pub mod fuzzy;
pub mod intent;
pub mod ranking;
pub mod semantic;

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use vaulta_core::config::Config;
use vaulta_core::errors::Result;
use vaulta_core::models::Command;
use vaulta_core::repo::VaultStore;
use vaulta_core::search::{
    ScoreBreakdown, SearchEngine, SearchHit, SearchQuery, SearchResponse, SortBy,
};

pub use semantic::{cosine_similarity, SemanticProvider, UnavailableProvider};

pub struct HybridSearch {
    fuzzy_enabled: bool,
    intent_enabled: bool,
    semantic_requested: bool,
    provider: Option<Box<dyn SemanticProvider>>,
    weights: ranking::Weights,
}

impl Default for HybridSearch {
    fn default() -> Self {
        Self::new(true, true)
    }
}

impl HybridSearch {
    pub fn new(fuzzy_enabled: bool, intent_enabled: bool) -> Self {
        Self {
            fuzzy_enabled,
            intent_enabled,
            semantic_requested: false,
            provider: None,
            weights: ranking::DEFAULT_WEIGHTS,
        }
    }

    /// Build from configuration. Enabling `search.semantic_enabled` without a
    /// provider is honest: the response notes the fallback instead of pretending.
    pub fn from_config(config: &Config) -> Self {
        Self {
            fuzzy_enabled: config.search.fuzzy_enabled,
            intent_enabled: config.search.intent_enabled,
            semantic_requested: config.search.semantic_enabled,
            provider: None,
            weights: ranking::DEFAULT_WEIGHTS,
        }
    }

    pub fn with_provider(mut self, provider: Box<dyn SemanticProvider>) -> Self {
        self.provider = Some(provider);
        self.semantic_requested = true;
        self
    }

    pub fn has_provider(&self) -> bool {
        self.provider.is_some()
    }
}

fn candidate_corpus(command: &Command) -> String {
    let mut corpus = String::with_capacity(command.command.len() + command.name.len() + 64);
    corpus.push_str(&command.name.to_lowercase());
    corpus.push(' ');
    corpus.push_str(&command.command.to_lowercase());
    corpus.push(' ');
    corpus.push_str(&command.description.to_lowercase());
    for tag in &command.tags {
        corpus.push(' ');
        corpus.push_str(&tag.to_lowercase());
    }
    for technology in &command.technologies {
        corpus.push(' ');
        corpus.push_str(&technology.to_lowercase());
    }
    corpus.push(' ');
    corpus.push_str(&command.category.to_lowercase());
    corpus
}

/// Cheap plausibility gate before running the fuzzy matcher.
///
/// Skim matching across 10,000 commands is the dominant cost of a text search.
/// Sharing at least one trigram with the query keeps typo tolerance while
/// skipping candidates that cannot possibly match.
fn plausible_fuzzy(words: &[String], searchable_lower: &str) -> bool {
    words.iter().any(|word| {
        let chars: Vec<char> = word.chars().collect();
        if chars.len() < 3 {
            return searchable_lower.contains(word.as_str());
        }
        chars
            .windows(3)
            .take(8)
            .any(|window| searchable_lower.contains(&window.iter().collect::<String>()))
    })
}

fn sort_hits(hits: &mut [SearchHit], sort: SortBy) {
    match sort {
        SortBy::Relevance => hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| b.command.updated_at.cmp(&a.command.updated_at))
        }),
        SortBy::Recent => hits.sort_by(|a, b| {
            let left = a.command.last_used_at.unwrap_or(a.command.updated_at);
            let right = b.command.last_used_at.unwrap_or(b.command.updated_at);
            right.cmp(&left).then_with(|| b.score.total_cmp(&a.score))
        }),
        SortBy::Frequency => hits.sort_by(|a, b| {
            b.command
                .usage_count
                .cmp(&a.command.usage_count)
                .then_with(|| b.score.total_cmp(&a.score))
        }),
        SortBy::Created => hits.sort_by_key(|hit| std::cmp::Reverse(hit.command.created_at)),
    }
}

impl SearchEngine for HybridSearch {
    fn search(&self, store: &dyn VaultStore, query: &SearchQuery) -> Result<SearchResponse> {
        let started = Instant::now();
        let limit = query.limit.clamp(1, 500);
        let text = query.text.trim();
        let phrase = text.to_lowercase();
        let words = ranking::query_words(text);
        let mut notes = Vec::new();

        if self.semantic_requested && self.provider.is_none() {
            notes.push(
                "search.semantic_enabled is on but no embedding provider is configured; using exact + full-text + fuzzy + intent"
                    .to_string(),
            );
        }
        if !self.fuzzy_enabled && !phrase.is_empty() {
            notes.push("fuzzy matching is disabled in configuration".to_string());
        }

        let fetch = limit.saturating_mul(6).max(60);
        let fts_hits = if phrase.is_empty() {
            Vec::new()
        } else {
            store.fts_search(text, fetch)?
        };
        let fts_total = fts_hits.len().max(1) as f64;
        let fts_map: HashMap<String, (f64, String)> = fts_hits
            .into_iter()
            .enumerate()
            .map(|(index, hit)| {
                let score = (1.0 - index as f64 / fts_total).max(0.15);
                (hit.command_id, (score, hit.snippet))
            })
            .collect();

        let signals = if self.intent_enabled && !words.is_empty() {
            intent::signals(text)
        } else {
            Vec::new()
        };

        let mut hits = Vec::new();
        for command in store.search_candidates(query)? {
            let mut breakdown = ScoreBreakdown::default();
            let mut reasons = Vec::new();
            let mut snippet = String::new();

            if !phrase.is_empty() {
                let (exact, exact_reasons) = ranking::exact_score(&command, &phrase, &words);
                breakdown.exact = exact;
                reasons.extend(exact_reasons);
                if let Some((score, fts_snippet)) = fts_map.get(&command.id) {
                    breakdown.fulltext = *score;
                    snippet = fts_snippet.clone();
                }
                let mut searchable = String::new();
                if !signals.is_empty() {
                    searchable = candidate_corpus(&command);
                }
                breakdown.metadata = ranking::metadata_score(&command, &words);
                if !signals.is_empty() {
                    for signal in &signals {
                        let score = intent::score(signal, &searchable);
                        if score > 0.0 {
                            breakdown.intent += score;
                            reasons.push(format!("intent: {}", signal.label));
                        }
                    }
                }
            }

            breakdown.usage = ranking::usage_score(command.usage_count);
            breakdown.recency = ranking::recency_score(command.last_used_at, command.updated_at);
            breakdown.favorite = if command.favorite { 1.0 } else { 0.0 };

            hits.push(SearchHit {
                command,
                score: 0.0,
                breakdown,
                reasons,
                snippet,
            });
        }

        // Semantic stage: only for relevance-ranked text queries, and only the
        // strongest lexical candidates so provider cost stays bounded.
        if let Some(provider) = &self.provider {
            if !phrase.is_empty() && query.sort == SortBy::Relevance {
                let mut lexical = hits
                    .iter()
                    .map(|hit| {
                        (
                            hit.command.id.clone(),
                            ranking::total(&hit.breakdown, &self.weights),
                        )
                    })
                    .collect::<Vec<_>>();
                lexical.sort_by(|a, b| b.1.total_cmp(&a.1));
                let shortlist: HashSet<String> =
                    lexical.iter().take(60).map(|(id, _)| id.clone()).collect();
                match provider.embed(text) {
                    Ok(query_embedding) => {
                        for hit in hits
                            .iter_mut()
                            .filter(|hit| shortlist.contains(&hit.command.id))
                        {
                            let text = format!("{} {}", hit.command.name, hit.command.command);
                            match provider.embed(&text) {
                                Ok(candidate) => {
                                    let similarity =
                                        cosine_similarity(&query_embedding, &candidate).max(0.0);
                                    hit.breakdown.semantic = similarity;
                                    if similarity > 0.5 {
                                        hit.reasons.push(format!(
                                            "semantic similarity {similarity:.2} ({})",
                                            provider.name()
                                        ));
                                    }
                                }
                                Err(error) => notes.push(format!(
                                    "semantic provider failed for one candidate: {error}"
                                )),
                            }
                        }
                    }
                    Err(error) => {
                        notes.push(format!("semantic provider unavailable: {error}"));
                    }
                }
            }
        }

        // Fuzzy matching is the most expensive layer. Run it for candidates that
        // already have a lexical signal, and fall back to scanning the rest only
        // when the lexical layers found too little (typo-only queries).
        if self.fuzzy_enabled && !phrase.is_empty() {
            let lexical_hits = hits
                .iter()
                .filter(|hit| {
                    hit.breakdown.exact > 0.0
                        || hit.breakdown.fulltext > 0.0
                        || hit.breakdown.metadata >= 0.5
                        || hit.breakdown.intent > 0.0
                })
                .count();
            let fallback = lexical_hits < limit;
            for hit in &mut hits {
                let has_signal = hit.breakdown.exact > 0.0
                    || hit.breakdown.fulltext > 0.0
                    || hit.breakdown.metadata >= 0.5
                    || hit.breakdown.intent > 0.0;
                if !has_signal && !fallback {
                    continue;
                }
                if hit.breakdown.fuzzy > 0.0 {
                    continue;
                }
                let haystack = format!(
                    "{} {}",
                    hit.command.name.to_lowercase(),
                    hit.command.command.to_lowercase()
                );
                if plausible_fuzzy(&words, &haystack) {
                    hit.breakdown.fuzzy = fuzzy::best_field_score(
                        &phrase,
                        &hit.command.name,
                        &hit.command.command,
                        &hit.command.description,
                    );
                }
            }
        }

        // Text queries should not rank unrelated commands just because they are
        // recent. A hit needs at least one real lexical signal.
        if !phrase.is_empty() {
            hits.retain(|hit| {
                hit.breakdown.exact > 0.0
                    || hit.breakdown.fulltext > 0.0
                    || hit.breakdown.fuzzy >= 0.45
                    || hit.breakdown.intent > 0.0
                    || hit.breakdown.metadata >= 0.5
                    || hit.breakdown.semantic >= 0.35
            });
        }

        for hit in &mut hits {
            hit.score = ranking::total(&hit.breakdown, &self.weights);
            for reason in hit.breakdown.reasons() {
                if !hit.reasons.contains(&reason) {
                    hit.reasons.push(reason);
                }
            }
            if hit.snippet.is_empty() && !hit.command.command.is_empty() {
                let mut excerpt: String = hit.command.command.chars().take(120).collect();
                if hit.command.command.chars().count() > 120 {
                    excerpt.push('…');
                }
                hit.snippet = excerpt;
            }
        }

        sort_hits(&mut hits, query.sort);
        hits.truncate(limit);

        // Candidates are lean; load full command records (metadata included)
        // for the final page only.
        let ids: Vec<String> = hits.iter().map(|hit| hit.command.id.clone()).collect();
        if !ids.is_empty() {
            let full = store.commands_by_ids(&ids)?;
            let by_id: HashMap<String, Command> = full
                .into_iter()
                .map(|command| (command.id.clone(), command))
                .collect();
            for hit in &mut hits {
                if let Some(command) = by_id.get(&hit.command.id) {
                    hit.command = command.clone();
                }
            }
        }

        Ok(SearchResponse {
            query: query.text.clone(),
            hits,
            took_ms: started.elapsed().as_millis() as u64,
            engine: self.name().to_string(),
            notes,
        })
    }

    fn name(&self) -> &'static str {
        match self.provider {
            Some(_) => "hybrid+semantic",
            None => "hybrid",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_corpus_includes_metadata() {
        let command = Command {
            id: "1".into(),
            name: "Rebuild".into(),
            command: "docker compose up -d --build".into(),
            description: "restart the stack".into(),
            explanation: String::new(),
            category: "containers".into(),
            shell: None,
            cwd: None,
            env: vec![],
            example: String::new(),
            notes: String::new(),
            tags: vec!["compose".into()],
            technologies: vec!["docker".into()],
            projects: vec![],
            risk: vaulta_core::models::Risk::Normal,
            source: vaulta_core::models::CommandSource::Manual,
            favorite: false,
            usage_count: 0,
            created_at: vaulta_core::models::now(),
            updated_at: vaulta_core::models::now(),
            last_used_at: None,
        };
        let corpus = candidate_corpus(&command);
        assert!(corpus.contains("compose"));
        assert!(corpus.contains("containers"));
    }
}
