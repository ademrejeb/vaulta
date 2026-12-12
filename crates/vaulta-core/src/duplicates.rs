//! Duplicate and similarity detection. Suggestions only — never automatic merges.

use serde::{Deserialize, Serialize};

use crate::models::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateCandidate {
    pub command_id: String,
    pub name: String,
    pub command: String,
    pub similarity: f64,
    pub reason: String,
}

/// Lowercase word tokens with punctuation trimmed. Quoted strings are kept as
/// separate tokens; `--flag=value` also yields `--flag`.
pub fn tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;

    for ch in text.chars() {
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            } else {
                current.push(ch);
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            continue;
        }
        if ch.is_whitespace() || matches!(ch, ';' | '|' | '&') {
            push_token(&mut tokens, &mut current);
        } else {
            current.push(ch);
        }
    }
    push_token(&mut tokens, &mut current);
    tokens
}

fn push_token(tokens: &mut Vec<String>, current: &mut String) {
    let token = current
        .trim()
        .trim_matches(|ch: char| matches!(ch, ',' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>'));
    if token.is_empty() {
        current.clear();
        return;
    }
    let lower = token.to_lowercase();
    if let Some((flag, _)) = lower.split_once('=') {
        if flag.starts_with('-') {
            tokens.push(flag.to_string());
        }
    }
    tokens.push(lower);
    current.clear();
}

fn token_set(text: &str) -> std::collections::BTreeSet<String> {
    tokens(text).into_iter().collect()
}

/// Jaccard similarity over tokens, with a bonus when one command is a prefix of
/// the other (common when a long command grows extra flags).
pub fn similarity(a: &str, b: &str) -> f64 {
    let left = token_set(a);
    let right = token_set(b);
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let intersection = left.intersection(&right).count() as f64;
    let union = left.union(&right).count() as f64;
    let mut score = intersection / union;
    let left_tokens: Vec<_> = left.iter().collect();
    let right_tokens: Vec<_> = right.iter().collect();
    let (shorter, longer) = if left_tokens.len() <= right_tokens.len() {
        (&left_tokens, &right_tokens)
    } else {
        (&right_tokens, &left_tokens)
    };
    if longer.starts_with(shorter.as_slice()) && !shorter.is_empty() {
        score = score.max(0.92);
    }
    score
}

pub fn find_similar(
    candidate: &str,
    existing: &[Command],
    threshold: f64,
    limit: usize,
) -> Vec<DuplicateCandidate> {
    let mut matches: Vec<DuplicateCandidate> = existing
        .iter()
        .filter_map(|command| {
            let score = similarity(candidate, &command.command);
            if score < threshold {
                return None;
            }
            let reason = if score >= 0.999 {
                "identical command".to_string()
            } else if score >= 0.8 {
                "nearly identical command".to_string()
            } else {
                "shares most command tokens".to_string()
            };
            Some(DuplicateCandidate {
                command_id: command.id.clone(),
                name: command.name.clone(),
                command: command.command.clone(),
                similarity: (score * 1000.0).round() / 1000.0,
                reason,
            })
        })
        .collect();
    matches.sort_by(|a, b| b.similarity.total_cmp(&a.similarity));
    matches.truncate(limit);
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_commands_score_one() {
        assert!(similarity("docker compose up -d", "docker compose up -d") >= 0.999);
    }

    #[test]
    fn extra_flags_stay_similar() {
        let score = similarity("docker compose up -d", "docker compose up -d --build");
        assert!(score > 0.7, "score was {score}");
    }

    #[test]
    fn unrelated_commands_score_low() {
        assert!(similarity("git status", "kubectl get pods") < 0.2);
    }

    #[test]
    fn equals_form_keeps_flag_token() {
        assert_eq!(
            tokens("git log --pretty=oneline"),
            vec!["git", "log", "--pretty", "--pretty=oneline"]
        );
    }
}
