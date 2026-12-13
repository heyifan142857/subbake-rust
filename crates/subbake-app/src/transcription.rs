use crate::{AppResult, QualityGate, TaskContext};
pub use adapters::{
    PipelineOutcome, PipelineRequest, TranscriptionFormat, TranscriptionOutcome,
    TranscriptionRequest, TranscriptionSettings, apply_asr_configuration,
};
use subbake_adapters as adapters;
pub use subbake_core::transcription::Segmentation;

pub fn pipeline(
    request: PipelineRequest,
    gate: QualityGate,
    context: &TaskContext,
) -> AppResult<PipelineOutcome> {
    adapters::run_pipeline_cancellable_with_progress_and_quality(
        request,
        &context.cancellation,
        context.progress.clone(),
        gate,
    )
}

pub fn transcribe(
    request: TranscriptionRequest,
    gate: QualityGate,
    context: &TaskContext,
) -> AppResult<TranscriptionOutcome> {
    adapters::transcribe_media_cancellable_with_progress_and_quality(
        request,
        &context.cancellation,
        context.progress.clone(),
        gate,
    )
}
