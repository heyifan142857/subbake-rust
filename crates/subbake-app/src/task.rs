use std::sync::Arc;
use subbake_core::{CancellationGuard, NoopProgress, SharedProgress};

#[derive(Clone)]
pub struct TaskContext {
    pub cancellation: CancellationGuard,
    pub progress: SharedProgress,
}

impl Default for TaskContext {
    fn default() -> Self {
        Self {
            cancellation: CancellationGuard::never(),
            progress: Arc::new(NoopProgress),
        }
    }
}
