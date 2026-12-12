//! Fuzzy matching helpers built on `fuzzy-matcher`.

use fuzzy_matcher::skim::SkimMatcherV2;
use fuzzy_matcher::FuzzyMatcher;

/// Normalized fuzzy score in `0.0..=1.0` for one text field.
///
/// The raw matcher score is divided by the score of a perfect match of the same
/// pattern, which keeps the value comparable across query lengths.
pub fn score(query: &str, text: &str) -> f64 {
    let query = query.trim().to_lowercase();
    let text = text.trim().to_lowercase();
    if query.is_empty() || text.is_empty() {
        return 0.0;
    }
    if text == query {
        return 1.0;
    }
    let matcher = SkimMatcherV2::default().ignore_case();
    let whole = match matcher.fuzzy_match(&text, &query) {
        Some(raw) => {
            let perfect = matcher.fuzzy_match(&query, &query).unwrap_or(1).max(1);
            (raw as f64 / perfect as f64).clamp(0.0, 1.0)
        }
        None => 0.0,
    };
    // Token-level matching keeps typos searchable even when a multi-word query
    // is not a subsequence of a long command.
    let query_tokens: Vec<&str> = query.split_whitespace().collect();
    if query_tokens.len() <= 1 {
        return whole;
    }
    let candidate_tokens: Vec<&str> = text
        .split(|ch: char| !ch.is_alphanumeric() && ch != '-' && ch != '_')
        .filter(|token| !token.is_empty())
        .collect();
    if candidate_tokens.is_empty() {
        return whole;
    }
    let mut total = 0.0;
    for token in &query_tokens {
        let perfect = matcher.fuzzy_match(token, token).unwrap_or(1).max(1) as f64;
        let best = candidate_tokens
            .iter()
            .filter_map(|candidate| matcher.fuzzy_match(candidate, token))
            .map(|raw| (raw as f64 / perfect).clamp(0.0, 1.0))
            .fold(0.0f64, f64::max);
        total += best;
    }
    let token_average = total / query_tokens.len() as f64;
    whole.max(token_average)
}

/// Best fuzzy score across the searchable fields, preferring the name.
pub fn best_field_score(query: &str, name: &str, command: &str, description: &str) -> f64 {
    let name_score = score(query, name) * 1.0;
    let command_score = score(query, command) * 0.95;
    let description_score = score(query, description) * 0.7;
    name_score.max(command_score).max(description_score)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_match_scores_one() {
        assert!((score("docker ps", "docker ps") - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn typos_still_match() {
        let score = score("dockr rebuild", "docker compose up -d --build");
        assert!(score > 0.4, "score {score}");
    }

    #[test]
    fn unrelated_text_scores_zero() {
        assert_eq!(score("kubernetes pods", "git status"), 0.0);
    }

    #[test]
    fn name_matches_beat_description_matches() {
        let name = best_field_score("logs", "Container logs", "docker logs -f app", "shows logs");
        let description = best_field_score("logs", "Inspect", "docker ps", "shows logs");
        assert!(name > description);
    }

    #[test]
    fn empty_query_is_zero() {
        assert_eq!(score("", "docker ps"), 0.0);
    }
}
