//! Search contracts. Ranking types live here so both interfaces share them;
//! implementations live in `vaulta-search`.

use serde::{Deserialize, Serialize};

use crate::errors::Result;
use crate::models::{Command, Shell};
use crate::repo::VaultStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortBy {
    #[default]
    Relevance,
    Recent,
    Frequency,
    Created,
}

impl SortBy {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "relevance" | "score" => Some(SortBy::Relevance),
            "recent" | "last-used" => Some(SortBy::Recent),
            "frequency" | "frequent" | "most-used" => Some(SortBy::Frequency),
            "created" | "newest" => Some(SortBy::Created),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SortBy::Relevance => "relevance",
            SortBy::Recent => "recent",
            SortBy::Frequency => "frequency",
            SortBy::Created => "created",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchQuery {
    pub text: String,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub technology: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub shell: Option<Shell>,
    #[serde(default)]
    pub favorites_only: bool,
    #[serde(default)]
    pub sort: SortBy,
    pub limit: usize,
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self {
            text: String::new(),
            project: None,
            technology: None,
            tag: None,
            shell: None,
            favorites_only: false,
            sort: SortBy::Relevance,
            limit: 20,
        }
    }
}

impl SearchQuery {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }

    /// True when only filters are set and there is no text to score.
    pub fn is_filter_only(&self) -> bool {
        self.text.trim().is_empty()
    }

    pub fn matches_filters(&self, command: &Command) -> bool {
        if self.favorites_only && !command.favorite {
            return false;
        }
        if let Some(project) = &self.project {
            let project = project.to_lowercase();
            if !command
                .projects
                .iter()
                .any(|value| value.to_lowercase() == project)
            {
                return false;
            }
        }
        if let Some(technology) = &self.technology {
            let technology = technology.to_lowercase();
            if !command
                .technologies
                .iter()
                .any(|value| value.to_lowercase() == technology)
            {
                return false;
            }
        }
        if let Some(tag) = &self.tag {
            let tag = tag.to_lowercase();
            if !command.tags.iter().any(|value| value.to_lowercase() == tag) {
                return false;
            }
        }
        if let Some(shell) = self.shell {
            if let Some(command_shell) = command.shell {
                if command_shell != shell {
                    return false;
                }
            }
        }
        true
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    pub exact: f64,
    pub fulltext: f64,
    pub fuzzy: f64,
    pub intent: f64,
    pub metadata: f64,
    pub usage: f64,
    pub recency: f64,
    pub favorite: f64,
    /// Only non-zero when a real embedding provider produced a similarity.
    #[serde(default)]
    pub semantic: f64,
}

impl ScoreBreakdown {
    pub fn total(&self) -> f64 {
        self.exact
            + self.fulltext
            + self.fuzzy
            + self.intent
            + self.metadata
            + self.usage
            + self.recency
            + self.favorite
    }

    /// Human-readable contributions, strongest first. Used by `--explain`.
    pub fn reasons(&self) -> Vec<String> {
        let mut entries = vec![
            ("exact", self.exact),
            ("full-text", self.fulltext),
            ("fuzzy", self.fuzzy),
            ("intent", self.intent),
            ("metadata", self.metadata),
            ("usage", self.usage),
            ("recency", self.recency),
            ("favorite", self.favorite),
            ("semantic", self.semantic),
        ];
        entries.sort_by(|a, b| b.1.total_cmp(&a.1));
        entries
            .into_iter()
            .filter(|(_, value)| *value > 0.0)
            .map(|(name, value)| format!("{name} +{value:.2}"))
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub command: Command,
    pub score: f64,
    pub breakdown: ScoreBreakdown,
    #[serde(default)]
    pub reasons: Vec<String>,
    /// Short excerpt from the full-text index when available.
    #[serde(default)]
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub took_ms: u64,
    pub engine: String,
    /// Set when the engine degraded (for example fuzzy disabled or no FTS index).
    #[serde(default)]
    pub notes: Vec<String>,
}

pub trait SearchEngine: Send + Sync {
    fn search(&self, store: &dyn VaultStore, query: &SearchQuery) -> Result<SearchResponse>;
    fn name(&self) -> &'static str;
}
