use crate::{AppResult, QualityGate, TaskContext};
pub use adapters::{
    PipelineOutcome, PipelineRequest, TranscriptionFormat, TranscriptionOutcome,
    TranscriptionRequest, TranscriptionSettings, WhisperAction, WhisperBuildVariant, WhisperModel,
    WhisperModelList, WhisperOutcome, WhisperRequest, WhisperStatus, apply_whisper_configuration,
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

pub fn whisper(request: WhisperRequest, context: &TaskContext) -> AppResult<WhisperOutcome> {
    adapters::run_whisper_cancellable_with_progress(
        request,
        &context.cancellation,
        context.progress.clone(),
    )
}

pub fn whisper_paths(
    settings: &adapters::ResolvedSettings,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let storage = &settings.storage;
    (
        storage.whisper_binary_path.clone().unwrap_or_else(|| {
            adapters::default_whisper_binary_path_for(storage.runtime_dir.as_deref())
        }),
        storage.whisper_models_dir.clone().unwrap_or_else(|| {
            adapters::default_whisper_models_dir_for(storage.runtime_dir.as_deref())
        }),
    )
}
