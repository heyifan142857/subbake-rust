use crate::{AppResult, TaskContext};
pub use subbake_adapters::{
    MemoryAction, MemoryOutcome, MemoryRequest, ProviderCheckOutcome, ProviderCheckRequest,
    RuntimeAction, RuntimeCleanOutcome, RuntimeOutcome, RuntimeRequest,
};

pub fn check_provider(
    request: ProviderCheckRequest,
    context: &TaskContext,
) -> AppResult<ProviderCheckOutcome> {
    subbake_adapters::check_provider_cancellable(request, &context.cancellation)
}

pub fn manage_memory(request: MemoryRequest) -> AppResult<MemoryOutcome> {
    subbake_adapters::manage_memory(request)
}

pub fn run_runtime(request: RuntimeRequest) -> AppResult<RuntimeOutcome> {
    subbake_adapters::run_runtime(request)
}
