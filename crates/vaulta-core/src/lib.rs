//! Vaulta domain layer.
//!
//! Everything in this crate is interface-agnostic: the CLI and the TUI both call
//! the same [`Vaulta`] service over the same [`VaultStore`] trait. Storage lives
//! in `vaulta-storage`, search in `vaulta-search`; this crate owns the models,
//! validation, risk classification, explanations and execution planning.

pub mod advise;
pub mod config;
pub mod detect;
pub mod duplicates;
pub mod errors;
pub mod execution;
pub mod explain;
pub mod models;
pub mod paths;
pub mod repo;
pub mod risk;
pub mod search;
pub mod service;
pub mod snapshot;
pub mod suggest;
pub mod template;
pub mod time;

pub use advise::{
    AdviseBundle, AdviseOptions, AdvisedCommand, AdvisedStep, AdvisedTemplate, AdvisedVariable,
    AdvisedWorkflow, SCHEMA as ADVISE_SCHEMA,
};
pub use config::{Config, SearchSettings};
pub use detect::{DetectedCommand, WorkspaceContext};
pub use duplicates::{find_similar, DuplicateCandidate};
pub use errors::{Result, VaultaError};
pub use execution::{ExecOptions, ExecResult, Invocation};
pub use explain::{Confidence, Explanation};
pub use models::{
    new_id, now, CaptureStatus, CapturedEntry, Command, CommandFilter, CommandSource,
    CommandTemplate, CountedName, NewCommand, Project, Risk, RunStatus, SearchHistoryEntry, Shell,
    Stats, TemplateVariable, UsageAction, UsageEvent, VariableKind, Workflow, WorkflowRun,
    WorkflowRunStep, WorkflowStep,
};
pub use paths::Paths;
pub use repo::{FtsHit, IntegrityReport, VaultStore};
pub use risk::{classify as classify_risk, RiskAssessment};
pub use search::{ScoreBreakdown, SearchEngine, SearchHit, SearchQuery, SearchResponse, SortBy};
pub use service::{
    AddResult, CaptureInput, CaptureOutcome, DoctorCheck, ResolvedCommand, StepDecision,
    SuggestionsBundle, Vaulta, WorkflowObserver, WorkflowRunOptions, WorkspaceSyncResult,
};
pub use snapshot::{Snapshot, Tombstone, SNAPSHOT_FORMAT_VERSION};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
