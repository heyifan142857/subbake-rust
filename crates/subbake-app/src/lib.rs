//! Synchronous, presentation-independent use cases shared by the CLI and desktop.
//! Frontends decide where to schedule work and how to present the result.
pub mod configuration;
pub mod inspection;
pub mod management;
mod task;
pub mod transcription;
pub mod translation;

pub use subbake_adapters::{AdapterError as AppError, AdapterResult as AppResult};
pub use subbake_core::{
    CancellationGuard, CancellationToken, ProgressEvent, ProgressSink, ProgressUnit, QualityGate,
    TaskKind, TaskState,
};
pub use task::TaskContext;
pub mod layout;
pub mod models;
pub mod proofreading;
pub mod queue;
pub mod season_memory;
pub mod workspace;
