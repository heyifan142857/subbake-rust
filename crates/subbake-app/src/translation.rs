use crate::{AppResult, QualityGate, TaskContext};
pub use adapters::{
    BatchTranslationOutcome, BatchTranslationRequest, OvernightCollectOutcome,
    OvernightCollectRequest, OvernightStatusOutcome, OvernightStatusRequest,
    OvernightSubmitOutcome, OvernightSubmitRequest, RuntimeReusePolicy, SubtitleEditChange,
    SubtitleEditOutcome, SubtitleEditRequest, TranslationOutcome, TranslationRequest,
    default_translation_output_path, translation::TranslationComparison,
};
use subbake_adapters as adapters;
pub use subbake_core::entities::{BatchPlanEntry, PipelineResult, Usage};

pub struct TranslationResult {
    pub outcome: TranslationOutcome,
    pub comparison: Option<TranslationComparison>,
}

pub fn translate(
    request: TranslationRequest,
    gate: QualityGate,
    context: &TaskContext,
) -> AppResult<TranslationResult> {
    let (outcome, comparison) = adapters::translation::translate_input_with_comparison(
        request,
        &context.cancellation,
        context.progress.clone(),
        gate,
    )?;
    Ok(TranslationResult {
        outcome,
        comparison,
    })
}

pub fn translate_batch(
    request: BatchTranslationRequest,
    gate: QualityGate,
    context: &TaskContext,
) -> AppResult<BatchTranslationOutcome> {
    adapters::translate_subtitle_batch_with_progress_and_quality(
        request,
        &context.cancellation,
        context.progress.clone(),
        gate,
    )
}

pub fn edit(request: SubtitleEditRequest, context: &TaskContext) -> AppResult<SubtitleEditOutcome> {
    adapters::edit_subtitle_cancellable(request, &context.cancellation)
}

pub fn submit_overnight(
    request: OvernightSubmitRequest,
    context: &TaskContext,
) -> AppResult<OvernightSubmitOutcome> {
    adapters::submit_overnight(request, &context.cancellation)
}

pub fn overnight_status(
    request: OvernightStatusRequest,
    context: &TaskContext,
) -> AppResult<OvernightStatusOutcome> {
    adapters::overnight_status(request, &context.cancellation)
}

pub fn collect_overnight(
    request: OvernightCollectRequest,
    context: &TaskContext,
) -> AppResult<OvernightCollectOutcome> {
    adapters::collect_overnight(request, &context.cancellation)
}
