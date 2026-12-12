//! Optional semantic provider interface.
//!
//! Vaulta ships no embedding model and never pretends lexical matches are
//! semantic ones. A provider is only used when one is explicitly configured;
//! otherwise search falls back to lexical + fuzzy + intent and says so.

use vaulta_core::errors::{Result, VaultaError};

pub trait SemanticProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn embed(&self, text: &str) -> Result<Vec<f32>>;
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut norm_a = 0.0f64;
    let mut norm_b = 0.0f64;
    for (left, right) in a.iter().zip(b) {
        let left = *left as f64;
        let right = *right as f64;
        dot += left * right;
        norm_a += left * left;
        norm_b += right * right;
    }
    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }
    (dot / (norm_a.sqrt() * norm_b.sqrt())).clamp(-1.0, 1.0)
}

/// A provider that always fails. Useful for tests and for surfacing honest
/// fallback behaviour when "semantic" is enabled in configuration.
pub struct UnavailableProvider {
    pub reason: String,
}

impl SemanticProvider for UnavailableProvider {
    fn name(&self) -> &'static str {
        "unavailable"
    }

    fn embed(&self, _text: &str) -> Result<Vec<f32>> {
        Err(VaultaError::Config(format!(
            "no embedding provider is configured: {}",
            self.reason
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosine_of_identical_vectors_is_one() {
        let score = cosine_similarity(&[1.0, 2.0, 3.0], &[1.0, 2.0, 3.0]);
        assert!((score - 1.0).abs() < 1e-9);
    }

    #[test]
    fn cosine_of_orthogonal_vectors_is_zero() {
        assert_eq!(cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]), 0.0);
    }

    #[test]
    fn mismatched_dimensions_score_zero() {
        assert_eq!(cosine_similarity(&[1.0], &[1.0, 2.0]), 0.0);
    }
}
