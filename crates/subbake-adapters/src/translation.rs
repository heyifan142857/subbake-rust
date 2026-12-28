use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use subbake_core::formats::RenderOptions;
use subbake_core::languages::normalize_language;
use subbake_core::pipeline::SubtitlePipeline;
use subbake_core::ports::RuntimeLayoutStore;
use subbake_core::storage::{InputSignature, build_runtime_paths, input_signature_from_bytes};
use subbake_core::{
    BitmapOcrSource, CancellationGuard, ConfirmedTranslationContext, CoreError, NoopProgress,
    OcrCorrectionReport, PipelineResult, QualityGate, QualityPolicy, QualityReport, SharedProgress,
    inspect_quality,
};

use crate::embedded_subtitles::{
    default_embedded_translation_output_path, is_supported_subtitle_container_path,
    translate_embedded_subtitle_cancellable_with_progress_and_quality,
};
use crate::error::{AdapterError, AdapterResult};
use crate::fs::{
    default_output_path_with_language, is_supported_subtitle_path, read_document,
    stable_runtime_input_path, write_file_atomically, write_file_with_policy,
};
use crate::providers::{BackendConfig, build_backend_with_progress};
use crate::runtime_store::FileRuntimeStore;
use crate::settings::ResolvedSettings;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeReusePolicy {
    #[default]
    Configured,
    Fresh,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TranslationRequest {
    pub input_path: PathBuf,
    pub output_path: Option<PathBuf>,
    pub output_language_tag: Option<String>,
    pub overwrite: bool,
    pub runtime_reuse: RuntimeReusePolicy,
    pub settings: ResolvedSettings,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TranslationOutcome {
    pub result: PipelineResult,
    pub output_path: Option<PathBuf>,
    pub subtitle_entries: usize,
    pub container_change: Option<ContainerTranslationChange>,
    /// The runtime directory allocated for this request when fresh runtime
    /// isolation was requested. Configured runtimes are intentionally omitted.
    pub runtime_dir: Option<PathBuf>,
    pub quality: Option<QualityReport>,
    pub source_ocr: Option<BitmapSubtitleOcrSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitmapSubtitleOcrSummary {
    pub codec: String,
    pub cues: usize,
    pub low_confidence_cues: usize,
    pub candidates: usize,
    pub deterministic_corrections: usize,
    pub model_corrections: usize,
    pub unchanged: usize,
    pub planned_model_requests: usize,
    pub fallback: bool,
    pub report_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerTranslationChange {
    pub in_place: bool,
    pub subtitle_title: String,
    /// Previous SubBake-managed subtitle contents when this translation
    /// replaced a track for the same target language. Interactive undo can
    /// persist this small payload instead of copying the media container.
    pub previous_subtitle: Option<Vec<u8>>,
    pub previous_subtitle_format: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranslationInputIdentity {
    /// Already validated source, preserving stable IDs and semantic metadata across format boundaries.
    pub document: Option<subbake_core::SubtitleDocument>,
    pub path: PathBuf,
    pub signature: InputSignature,
    pub output_path: PathBuf,
    pub execution_fingerprint: Option<String>,
    pub initial_confirmed_context: Vec<ConfirmedTranslationContext>,
    pub ocr_source: Option<BitmapOcrSource>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BatchTranslationRequest {
    pub root: PathBuf,
    pub recursive: bool,
    pub overwrite: bool,
    /// Stop on the first ordinary file failure. Cancellation always stops.
    pub fail_fast: bool,
    pub retry_manifest: Option<PathBuf>,
    pub output_dir: Option<PathBuf>,
    pub output_language_tag: Option<String>,
    pub runtime_reuse: RuntimeReusePolicy,
    pub settings: ResolvedSettings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchTranslationOutcome {
    pub processed: usize,
    pub inputs: Vec<PathBuf>,
    pub skipped: Vec<PathBuf>,
    pub outputs: Vec<PathBuf>,
    pub failures: Vec<BatchTranslationFailure>,
    pub manifest_path: PathBuf,
    pub subtitle_entries: usize,
    pub dry_run: bool,
    pub cache_hits: usize,
    pub resumed_translation_batches: usize,
    pub resumed_review_batches: usize,
    pub translation_memory_hits: usize,
    pub runtime_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchTranslationFailure {
    pub input: PathBuf,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct BatchTranslationManifest {
    version: u64,
    root: PathBuf,
    processed: Vec<PathBuf>,
    skipped: Vec<PathBuf>,
    outputs: Vec<PathBuf>,
    failures: Vec<BatchTranslationFailure>,
    complete: bool,
}

pub fn translate_subtitle(request: TranslationRequest) -> AdapterResult<TranslationOutcome> {
    translate_subtitle_cancellable(request, &CancellationGuard::never())
}

/// Translate a standalone subtitle or a text subtitle stream embedded in a
/// supported container. Container inputs never fall back to transcription.
pub fn translate_input(request: TranslationRequest) -> AdapterResult<TranslationOutcome> {
    translate_input_cancellable_with_progress(
        request,
        &CancellationGuard::never(),
        std::sync::Arc::new(NoopProgress),
    )
}

pub fn translate_input_cancellable(
    request: TranslationRequest,
    cancellation: &CancellationGuard,
) -> AdapterResult<TranslationOutcome> {
    translate_input_cancellable_with_progress(
        request,
        cancellation,
        std::sync::Arc::new(NoopProgress),
    )
}

pub fn translate_input_cancellable_with_progress(
    request: TranslationRequest,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
) -> AdapterResult<TranslationOutcome> {
    translate_input_cancellable_with_progress_and_quality(
        request,
        cancellation,
        progress,
        QualityGate::Never,
    )
}

pub fn translate_input_cancellable_with_progress_and_quality(
    request: TranslationRequest,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
    quality_gate: QualityGate,
) -> AdapterResult<TranslationOutcome> {
    translate_input_with_comparison(request, cancellation, progress, quality_gate)
        .map(|(outcome, _)| outcome)
}

/// Standalone translations return the aligned output before rendering.
/// Dry runs and media container workflows have no document comparison.
pub fn translate_input_with_comparison(
    mut request: TranslationRequest,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
    quality_gate: QualityGate,
) -> AdapterResult<(TranslationOutcome, Option<TranslationComparison>)> {
    check_cancelled(cancellation)?;
    if is_supported_subtitle_path(&request.input_path) {
        run_subtitle(request, cancellation, progress, None, quality_gate)
    } else if is_supported_subtitle_container_path(&request.input_path) {
        let runtime_dir = prepare_translation_runtime(&mut request)?;
        let mut outcome = translate_embedded_subtitle_cancellable_with_progress_and_quality(
            request,
            cancellation,
            progress,
            quality_gate,
        )?;
        outcome.runtime_dir = runtime_dir;
        Ok((outcome, None))
    } else {
        Err(AdapterError::invalid_input(
            "`translate` accepts subtitle files or MKV, MP4/M4V/MOV, and WebM containers with text subtitle streams; use `pipeline` when transcription is required",
        ))
    }
}

pub fn default_translation_output_path(
    input_path: &Path,
    output_format: Option<&str>,
    bilingual: bool,
    language_tag: Option<&str>,
    preserve_source_container: bool,
) -> AdapterResult<PathBuf> {
    if is_supported_subtitle_container_path(input_path) {
        default_embedded_translation_output_path(
            input_path,
            bilingual,
            language_tag,
            preserve_source_container,
        )
    } else {
        default_output_path_with_language(input_path, output_format, bilingual, language_tag)
    }
}

pub fn translate_subtitle_cancellable(
    request: TranslationRequest,
    cancellation: &CancellationGuard,
) -> AdapterResult<TranslationOutcome> {
    translate_subtitle_cancellable_with_progress(
        request,
        cancellation,
        std::sync::Arc::new(NoopProgress),
    )
}

pub fn translate_subtitle_cancellable_with_progress(
    request: TranslationRequest,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
) -> AdapterResult<TranslationOutcome> {
    translate_subtitle_cancellable_with_progress_and_quality(
        request,
        cancellation,
        progress,
        QualityGate::Never,
    )
}

pub fn translate_subtitle_cancellable_with_progress_and_quality(
    request: TranslationRequest,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
    quality_gate: QualityGate,
) -> AdapterResult<TranslationOutcome> {
    translate_subtitle_cancellable_with_progress_and_identity(
        request,
        cancellation,
        progress,
        None,
        quality_gate,
    )
}

/// The exact aligned segments used for rendering, before bilingual formatting.
#[derive(Debug, Clone, PartialEq)]
pub struct TranslationComparison {
    pub render: RenderOptions,
    pub policy: QualityPolicy,
    pub source: Vec<subbake_core::SubtitleSegment>,
    pub translated: Vec<subbake_core::SubtitleSegment>,
}

pub(crate) fn translate_subtitle_cancellable_with_progress_and_identity(
    request: TranslationRequest,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
    identity: Option<TranslationInputIdentity>,
    quality_gate: QualityGate,
) -> AdapterResult<TranslationOutcome> {
    run_subtitle(request, cancellation, progress, identity, quality_gate)
        .map(|(outcome, _)| outcome)
}

fn run_subtitle(
    mut request: TranslationRequest,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
    identity: Option<TranslationInputIdentity>,
    quality_gate: QualityGate,
) -> AdapterResult<(TranslationOutcome, Option<TranslationComparison>)> {
    check_cancelled(cancellation)?;
    normalize_translation_languages(&mut request.settings)?;
    request.output_language_tag = request
        .output_language_tag
        .as_deref()
        .map(|value| normalize_language(value, false))
        .transpose()
        .map_err(|error| AdapterError::invalid_input(error.to_string()))?;
    if !is_supported_subtitle_path(&request.input_path) {
        return Err(AdapterError::invalid_input(
            "`translate` accepts subtitle files only; use `pipeline` for combined media workflows",
        ));
    }

    let runtime_dir = prepare_translation_runtime(&mut request)?;

    let input_bytes = fs::read(&request.input_path).map_err(|source| {
        AdapterError::external_io(
            "read translation input",
            Some(request.input_path.clone()),
            source,
        )
    })?;
    let metadata = fs::metadata(&request.input_path).map_err(|source| {
        AdapterError::external_io(
            "inspect translation input metadata",
            Some(request.input_path.clone()),
            source,
        )
    })?;
    let mtime_ns = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos());
    let input_signature = identity
        .as_ref()
        .map(|identity| identity.signature.clone())
        .unwrap_or_else(|| input_signature_from_bytes(&input_bytes, mtime_ns));
    let document = match identity
        .as_ref()
        .and_then(|identity| identity.document.clone())
    {
        Some(document) => document,
        None => read_document(&request.input_path)?,
    };
    let output_path = match request.output_path.clone() {
        Some(path) => path,
        None => default_output_path_with_language(
            &request.input_path,
            request.settings.output_format(),
            request.settings.output.bilingual,
            request.output_language_tag.as_deref(),
        )?,
    };
    if output_path.exists() && !request.overwrite && !request.settings.translation.dry_run {
        return Err(AdapterError::invalid_input(format!(
            "output already exists and overwrite is false: {}",
            output_path.display()
        )));
    }

    let runtime_input_path = identity
        .as_ref()
        .map(|identity| identity.path.as_path())
        .unwrap_or(&request.input_path);
    let runtime_output_path = identity
        .as_ref()
        .map(|identity| identity.output_path.clone())
        .unwrap_or_else(|| output_path.clone());
    let stable_input_path = stable_runtime_input_path(runtime_input_path)?;
    let mut options = request
        .settings
        .to_pipeline_options(stable_input_path.clone(), Some(runtime_output_path));
    options.identity.execution_fingerprint = identity
        .as_ref()
        .and_then(|identity| identity.execution_fingerprint.clone());
    options.execution.initial_confirmed_context = identity
        .as_ref()
        .map(|identity| identity.initial_confirmed_context.clone())
        .unwrap_or_default();
    options.ocr_source = identity
        .as_ref()
        .and_then(|identity| identity.ocr_source.clone());
    let ocr_source = options.ocr_source.clone();
    let build_backend = |config: &BackendConfig| {
        build_backend_with_progress(config, config.timeout_seconds, Some(progress.clone()))
    };
    let backend = build_backend(&request.settings.backend_config())?;
    let needs_ocr_reviewer = ocr_source.is_some()
        && request
            .settings
            .translation
            .ocr_correction
            .resolve(request.settings.translation.mode)
            == subbake_core::OcrCorrectionMode::Model;
    let needs_reviewer = request.settings.translation.review_policy
        != subbake_core::ReviewPolicy::Off
        || request.settings.translation.terminology_preflight
        || needs_ocr_reviewer;
    let reviewer = needs_reviewer
        .then(|| request.settings.reviewer_backend_config())
        .flatten()
        .map(|config| build_backend(&config))
        .transpose()?;

    // Wire runtime store for glossary/TM persistence.
    let paths = build_runtime_paths(
        runtime_input_path,
        &stable_input_path,
        request.settings.runtime_dir(),
        request.settings.glossary_path(),
        &request.settings.translation.source_language,
        &request.settings.translation.target_language,
        request.settings.translation.mode == subbake_core::TranslationMode::Economy,
    );
    let guide_report = paths.run_dir.join("document_guide.json");
    let correction_report = paths.run_dir.join("source_correction_report.json");
    let store = FileRuntimeStore::new(paths);
    store.ensure_layout().map_err(AdapterError::from)?;

    let terminal_progress = progress.clone();
    let mut pipeline = SubtitlePipeline::new(backend, options)
        .with_input_signature(input_signature)
        .with_cancellation(cancellation.clone())
        .with_progress(Box::new(progress));
    if let Some(reviewer) = reviewer {
        pipeline = pipeline.with_reviewer(reviewer);
    }
    pipeline = pipeline.with_store(Box::new(store));
    let run = match pipeline.run_document(&document) {
        Ok(run) => run,
        Err(error) => {
            let mut event = subbake_core::ProgressEvent::running(
                subbake_core::TaskKind::Translation,
                "TRANSLATE",
                0,
                None,
                subbake_core::ProgressUnit::Batches,
            );
            event.state = if matches!(error, CoreError::Cancelled) {
                subbake_core::TaskState::Cancelled
            } else {
                subbake_core::TaskState::Failed
            };
            event.message = Some(error.to_string());
            terminal_progress.emit(event);
            return Err(AdapterError::from(error));
        }
    };
    let source_ocr = ocr_source
        .as_ref()
        .map(|source| bitmap_ocr_summary(source, run.ocr_correction.as_ref()));

    if request.settings.translation.dry_run {
        let mut event = subbake_core::ProgressEvent::running(
            subbake_core::TaskKind::Translation,
            "DRY_RUN",
            1,
            Some(1),
            subbake_core::ProgressUnit::Steps,
        );
        event.state = subbake_core::TaskState::Completed;
        terminal_progress.emit(event);
        return Ok((
            TranslationOutcome {
                result: run.result,
                output_path: None,
                subtitle_entries: document.segments.len(),
                container_change: None,
                runtime_dir,
                quality: None,
                source_ocr,
            },
            None,
        ));
    }

    if request.settings.translation.mode == subbake_core::TranslationMode::Cinema
        && request.settings.translation.terminology_preflight
    {
        let bytes = serde_json::to_vec_pretty(pipeline.document_guide()).map_err(|source| {
            AdapterError::Serialization {
                context: "serialize Cinema document guide",
                source,
            }
        })?;
        write_file_atomically(&guide_report, &bytes)?;
    }
    let render_options = RenderOptions::new(
        request.settings.output.bilingual,
        request.settings.output.format.clone(),
    )
    .with_bilingual_order(request.settings.output.bilingual_order)
    .with_bilingual_font_scale(request.settings.output.bilingual_font_scale);
    let mut quality_document = document.clone();
    quality_document.segments = run.translated_segments.clone();
    let quality = inspect_quality(&quality_document, quality_policy(&request.settings));
    enforce_quality_gate(&quality, quality_gate)?;
    check_cancelled(cancellation)?;
    if request.settings.translation.mode == subbake_core::TranslationMode::Cinema
        && ocr_source.is_none()
    {
        let changes = document
            .segments
            .iter()
            .zip(&run.source_segments)
            .filter(|(a, b)| a.text != b.text)
            .map(|(a, b)| serde_json::json!({"id":a.id,"original":a.text,"corrected":b.text}))
            .collect::<Vec<_>>();
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({"version":1,"changes":changes}))
            .map_err(|source| AdapterError::Serialization {
                context: "serialize source corrections",
                source,
            })?;
        write_file_atomically(&correction_report, &bytes)?;
    }
    let mut source_document = document.clone();
    source_document.segments = run.source_segments.clone();
    let rendered = subbake_core::formats::render_document(
        &source_document,
        &run.translated_segments,
        &render_options,
    )?;
    check_cancelled(cancellation)?;
    write_file_with_policy(&output_path, rendered.as_bytes(), None, request.overwrite)?;

    let mut result = run.result;
    result.output_path = Some(output_path.clone());
    let mut event = subbake_core::ProgressEvent::running(
        subbake_core::TaskKind::Translation,
        "COMPLETE",
        result.batches_translated as u64,
        Some(result.batches_translated as u64),
        subbake_core::ProgressUnit::Batches,
    );
    event.state = subbake_core::TaskState::Completed;
    event.resumed = result.resumed_translation_batches as u64;
    event.usage = result.usage;
    terminal_progress.emit(event);
    Ok((
        TranslationOutcome {
            result,
            output_path: Some(output_path),
            subtitle_entries: document.segments.len(),
            container_change: None,
            runtime_dir,
            quality: Some(quality),
            source_ocr,
        },
        Some(TranslationComparison {
            render: render_options,
            policy: quality_policy(&request.settings),
            source: run.source_segments,
            translated: run.translated_segments,
        }),
    ))
}

fn bitmap_ocr_summary(
    source: &BitmapOcrSource,
    report: Option<&OcrCorrectionReport>,
) -> BitmapSubtitleOcrSummary {
    let low_confidence_cues = source
        .cues
        .iter()
        .filter(|cue| {
            cue.words
                .iter()
                .any(|word| word.confidence.is_some_and(|confidence| confidence < 70))
        })
        .count();
    let correction = report.map(|report| &report.summary);
    BitmapSubtitleOcrSummary {
        codec: source.codec.clone(),
        cues: source.cues.len(),
        low_confidence_cues,
        candidates: correction.map_or(0, |summary| summary.candidates),
        deterministic_corrections: correction
            .map_or(0, |summary| summary.deterministic_corrections),
        model_corrections: correction.map_or(0, |summary| summary.model_corrections),
        unchanged: correction.map_or(0, |summary| summary.unchanged),
        planned_model_requests: correction.map_or(0, |summary| summary.planned_model_requests),
        fallback: correction.is_some_and(|summary| summary.fallback),
        report_path: correction.and_then(|summary| summary.report_path.clone()),
    }
}

fn quality_policy(settings: &ResolvedSettings) -> QualityPolicy {
    let defaults = QualityPolicy::default();
    QualityPolicy {
        max_characters_per_second: settings
            .translation
            .max_characters_per_second
            .unwrap_or(defaults.max_characters_per_second),
        max_characters_per_line: settings
            .translation
            .max_characters_per_line
            .unwrap_or(defaults.max_characters_per_line),
        max_lines: settings.translation.max_lines.unwrap_or(defaults.max_lines),
    }
}

fn enforce_quality_gate(report: &QualityReport, gate: QualityGate) -> AdapterResult<()> {
    if gate.fails(report) {
        return Err(AdapterError::invalid_input(format!(
            "subtitle QA threshold failed before publication with {} error(s) and {} warning(s)",
            report.errors, report.warnings
        )));
    }
    Ok(())
}

pub fn translate_subtitle_batch(
    request: BatchTranslationRequest,
) -> AdapterResult<BatchTranslationOutcome> {
    translate_subtitle_batch_cancellable(request, &CancellationGuard::never())
}

pub fn translate_subtitle_batch_cancellable(
    request: BatchTranslationRequest,
    cancellation: &CancellationGuard,
) -> AdapterResult<BatchTranslationOutcome> {
    translate_subtitle_batch_with_progress(request, cancellation, std::sync::Arc::new(NoopProgress))
}

pub fn translate_subtitle_batch_with_progress(
    request: BatchTranslationRequest,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
) -> AdapterResult<BatchTranslationOutcome> {
    translate_subtitle_batch_with_progress_and_quality(
        request,
        cancellation,
        progress,
        QualityGate::Never,
    )
}

pub fn translate_subtitle_batch_with_progress_and_quality(
    request: BatchTranslationRequest,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
    quality_gate: QualityGate,
) -> AdapterResult<BatchTranslationOutcome> {
    translate_batch_inner(
        request,
        None,
        cancellation,
        progress,
        quality_gate,
        &mut |_| Ok(()),
    )
}

/// Execute exactly the caller's selected inputs. The completion hook runs after
/// each output is published, before another file or fallible manifest write.
pub fn translate_selected_subtitle_files(
    request: BatchTranslationRequest,
    inputs: Vec<PathBuf>,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
    on_output: &mut dyn FnMut(&Path) -> AdapterResult<()>,
) -> AdapterResult<BatchTranslationOutcome> {
    translate_batch_inner(
        request,
        Some(inputs),
        cancellation,
        progress,
        QualityGate::Never,
        on_output,
    )
}

fn translate_batch_inner(
    mut request: BatchTranslationRequest,
    inputs: Option<Vec<PathBuf>>,
    cancellation: &CancellationGuard,
    progress: SharedProgress,
    quality_gate: QualityGate,
    on_output: &mut dyn FnMut(&Path) -> AdapterResult<()>,
) -> AdapterResult<BatchTranslationOutcome> {
    check_cancelled(cancellation)?;
    normalize_translation_languages(&mut request.settings)?;
    request.output_language_tag = request
        .output_language_tag
        .as_deref()
        .map(|value| normalize_language(value, false))
        .transpose()
        .map_err(|error| AdapterError::invalid_input(error.to_string()))?;
    let files = match inputs {
        Some(files) => files,
        None => match request.retry_manifest.as_deref() {
            Some(path) => failed_inputs_from_manifest(path, &request.root)?,
            None => discover_subtitle_files(&request.root, request.recursive)?,
        },
    };
    check_cancelled(cancellation)?;
    let runtime_dir = prepare_fresh_runtime(&mut request, true)?;
    let total_files = files.len();
    let mut processed = 0usize;
    let mut processed_inputs = Vec::new();
    let mut skipped = Vec::new();
    let mut outputs = Vec::new();
    let mut failures = Vec::new();
    let mut subtitle_entries = 0usize;
    let mut cache_hits = 0usize;
    let mut resumed_translation_batches = 0usize;
    let mut resumed_review_batches = 0usize;
    let mut translation_memory_hits = 0usize;
    let manifest_path = batch_manifest_path(&request);
    persist_batch_manifest(
        &manifest_path,
        &BatchTranslationManifest {
            version: 1,
            root: request.root.clone(),
            processed: Vec::new(),
            skipped: Vec::new(),
            outputs: Vec::new(),
            failures: Vec::new(),
            complete: false,
        },
    )?;

    for input_path in files {
        check_cancelled(cancellation)?;
        let output_path = batch_translation_output_path(&request, &input_path)?;
        if output_path.exists() && !request.overwrite && !request.settings.translation.dry_run {
            skipped.push(input_path);
            persist_batch_progress(
                &manifest_path,
                &request.root,
                &processed_inputs,
                &skipped,
                &outputs,
                &failures,
                false,
            )?;
            continue;
        }

        progress.emit(subbake_core::ProgressEvent::running(
            subbake_core::TaskKind::BatchTranslation,
            "FILES",
            processed as u64,
            Some(total_files as u64),
            subbake_core::ProgressUnit::Files,
        ));
        let outcome = translate_subtitle_cancellable_with_progress_and_quality(
            TranslationRequest {
                input_path: input_path.clone(),
                output_path: Some(output_path),
                output_language_tag: request.output_language_tag.clone(),
                overwrite: request.overwrite,
                runtime_reuse: RuntimeReusePolicy::Configured,
                settings: request.settings.clone(),
            },
            cancellation,
            progress.clone(),
            quality_gate,
        );
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error)
                if error.is_cancelled()
                    || error.is_resource_budget_exceeded()
                    || request.fail_fast =>
            {
                return Err(error);
            }
            Err(error) => {
                failures.push(BatchTranslationFailure {
                    input: input_path,
                    error: error.to_string(),
                });
                persist_batch_progress(
                    &manifest_path,
                    &request.root,
                    &processed_inputs,
                    &skipped,
                    &outputs,
                    &failures,
                    false,
                )?;
                continue;
            }
        };
        if let Some(output_path) = outcome.output_path {
            if !outcome.result.dry_run {
                on_output(&output_path)?;
            }
            outputs.push(output_path);
        }
        subtitle_entries += outcome.subtitle_entries;
        cache_hits += outcome.result.cache_hits;
        resumed_translation_batches += outcome.result.resumed_translation_batches;
        resumed_review_batches += outcome.result.resumed_review_batches;
        translation_memory_hits += outcome.result.translation_memory_hits;
        processed_inputs.push(input_path);
        processed += 1;
        persist_batch_progress(
            &manifest_path,
            &request.root,
            &processed_inputs,
            &skipped,
            &outputs,
            &failures,
            false,
        )?;
    }

    let mut done = subbake_core::ProgressEvent::running(
        subbake_core::TaskKind::BatchTranslation,
        "FILES",
        processed as u64,
        Some(total_files as u64),
        subbake_core::ProgressUnit::Files,
    );
    done.state = subbake_core::TaskState::Completed;
    progress.emit(done);
    persist_batch_progress(
        &manifest_path,
        &request.root,
        &processed_inputs,
        &skipped,
        &outputs,
        &failures,
        true,
    )?;

    Ok(BatchTranslationOutcome {
        processed,
        inputs: processed_inputs,
        skipped,
        outputs,
        failures,
        manifest_path,
        subtitle_entries,
        dry_run: request.settings.translation.dry_run,
        cache_hits,
        resumed_translation_batches,
        resumed_review_batches,
        translation_memory_hits,
        runtime_dir,
    })
}

fn prepare_fresh_runtime<T: RuntimeRequest>(
    request: &mut T,
    root_is_directory: bool,
) -> AdapterResult<Option<PathBuf>> {
    if request.runtime_reuse() == RuntimeReusePolicy::Configured {
        return Ok(None);
    }

    let input = request.runtime_input().to_path_buf();
    let configured_root = request.settings().storage.runtime_dir.clone();
    let base = configured_root.unwrap_or_else(|| {
        if root_is_directory {
            input.join(".subbake")
        } else {
            input
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(".subbake")
        }
    });
    let fresh_root = base.join("fresh");
    fs::create_dir_all(&fresh_root).map_err(|source| {
        AdapterError::external_io(
            "create fresh runtime root",
            Some(fresh_root.clone()),
            source,
        )
    })?;

    static NONCE: AtomicU64 = AtomicU64::new(0);
    let label = input
        .file_stem()
        .or_else(|| input.file_name())
        .and_then(|value| value.to_str())
        .unwrap_or("translation")
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();

    let runtime_dir = loop {
        let nonce = NONCE.fetch_add(1, Ordering::Relaxed);
        let candidate = fresh_root.join(format!(
            "{label}-{timestamp}-{}-{nonce}",
            std::process::id()
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(source) if source.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(AdapterError::external_io(
                    "allocate fresh runtime directory",
                    Some(candidate),
                    source,
                ));
            }
        }
    };

    let settings = request.settings_mut();
    settings.storage.runtime_dir = Some(runtime_dir.clone());
    settings.storage.glossary_path = None;
    settings.translation.resume = false;
    settings.translation.use_cache = false;
    request.set_runtime_reuse(RuntimeReusePolicy::Configured);
    Ok(Some(runtime_dir))
}

pub(crate) fn prepare_translation_runtime(
    request: &mut TranslationRequest,
) -> AdapterResult<Option<PathBuf>> {
    prepare_fresh_runtime(request, false)
}

trait RuntimeRequest {
    fn runtime_input(&self) -> &Path;
    fn runtime_reuse(&self) -> RuntimeReusePolicy;
    fn set_runtime_reuse(&mut self, policy: RuntimeReusePolicy);
    fn settings(&self) -> &ResolvedSettings;
    fn settings_mut(&mut self) -> &mut ResolvedSettings;
}

impl RuntimeRequest for TranslationRequest {
    fn runtime_input(&self) -> &Path {
        &self.input_path
    }

    fn runtime_reuse(&self) -> RuntimeReusePolicy {
        self.runtime_reuse
    }

    fn set_runtime_reuse(&mut self, policy: RuntimeReusePolicy) {
        self.runtime_reuse = policy;
    }

    fn settings(&self) -> &ResolvedSettings {
        &self.settings
    }

    fn settings_mut(&mut self) -> &mut ResolvedSettings {
        &mut self.settings
    }
}

impl RuntimeRequest for BatchTranslationRequest {
    fn runtime_input(&self) -> &Path {
        &self.root
    }

    fn runtime_reuse(&self) -> RuntimeReusePolicy {
        self.runtime_reuse
    }

    fn set_runtime_reuse(&mut self, policy: RuntimeReusePolicy) {
        self.runtime_reuse = policy;
    }

    fn settings(&self) -> &ResolvedSettings {
        &self.settings
    }

    fn settings_mut(&mut self) -> &mut ResolvedSettings {
        &mut self.settings
    }
}

fn failed_inputs_from_manifest(path: &Path, expected_root: &Path) -> AdapterResult<Vec<PathBuf>> {
    let bytes = fs::read(path).map_err(|source| {
        AdapterError::external_io(
            "read batch retry manifest",
            Some(path.to_path_buf()),
            source,
        )
    })?;
    let manifest: BatchTranslationManifest =
        serde_json::from_slice(&bytes).map_err(|source| AdapterError::Serialization {
            context: "parse batch retry manifest",
            source,
        })?;
    if manifest.version != 1 {
        return Err(AdapterError::invalid_input(format!(
            "unsupported batch manifest version {}",
            manifest.version
        )));
    }
    let actual_root = manifest.root.canonicalize().unwrap_or(manifest.root);
    let expected_root = expected_root
        .canonicalize()
        .unwrap_or_else(|_| expected_root.to_path_buf());
    if actual_root != expected_root {
        return Err(AdapterError::invalid_input(format!(
            "batch manifest belongs to `{}`, not `{}`",
            actual_root.display(),
            expected_root.display()
        )));
    }
    Ok(manifest
        .failures
        .into_iter()
        .map(|failure| failure.input)
        .collect())
}

fn batch_manifest_path(request: &BatchTranslationRequest) -> PathBuf {
    let root = request
        .settings
        .storage
        .runtime_dir
        .clone()
        .unwrap_or_else(|| request.root.join(".subbake"));
    let stable_root = request.root.to_string_lossy().to_string();
    let key =
        subbake_core::storage::stable_hash(&subbake_core::storage::JsonValue::Object(vec![(
            "root".to_owned(),
            subbake_core::storage::JsonValue::String(stable_root),
        )]));
    root.join("batch").join(format!("{}.json", &key[..16]))
}

fn persist_batch_progress(
    path: &Path,
    root: &Path,
    processed: &[PathBuf],
    skipped: &[PathBuf],
    outputs: &[PathBuf],
    failures: &[BatchTranslationFailure],
    complete: bool,
) -> AdapterResult<()> {
    persist_batch_manifest(
        path,
        &BatchTranslationManifest {
            version: 1,
            root: root.to_path_buf(),
            processed: processed.to_vec(),
            skipped: skipped.to_vec(),
            outputs: outputs.to_vec(),
            failures: failures.to_vec(),
            complete,
        },
    )
}

fn persist_batch_manifest(path: &Path, manifest: &BatchTranslationManifest) -> AdapterResult<()> {
    let parent = path.parent().ok_or_else(|| {
        AdapterError::invalid_input(format!("batch manifest has no parent: {}", path.display()))
    })?;
    fs::create_dir_all(parent).map_err(|source| {
        AdapterError::external_io(
            "create batch manifest directory",
            Some(parent.to_path_buf()),
            source,
        )
    })?;
    let bytes =
        serde_json::to_vec_pretty(manifest).map_err(|source| AdapterError::Serialization {
            context: "serialize batch manifest",
            source,
        })?;
    write_file_atomically(path, &bytes)
}

pub fn batch_translation_output_path(
    request: &BatchTranslationRequest,
    input_path: &Path,
) -> AdapterResult<PathBuf> {
    let output_input = if let Some(output_dir) = &request.output_dir {
        let relative = input_path.strip_prefix(&request.root).map_err(|_| {
            AdapterError::invalid_input(format!(
                "batch input {} is outside root {}",
                input_path.display(),
                request.root.display()
            ))
        })?;
        output_dir.join(relative)
    } else {
        input_path.to_path_buf()
    };
    default_output_path_with_language(
        &output_input,
        request.settings.output_format(),
        request.settings.output.bilingual,
        request.output_language_tag.as_deref(),
    )
}

pub(crate) fn normalize_translation_languages(
    settings: &mut ResolvedSettings,
) -> AdapterResult<()> {
    settings.translation.source_language =
        normalize_language(&settings.translation.source_language, true)
            .map_err(|error| AdapterError::invalid_input(error.to_string()))?;
    settings.translation.target_language =
        normalize_language(&settings.translation.target_language, false)
            .map_err(|error| AdapterError::invalid_input(error.to_string()))?;
    Ok(())
}

fn check_cancelled(cancellation: &CancellationGuard) -> AdapterResult<()> {
    cancellation.check().map_err(AdapterError::from)
}

fn discover_subtitle_files(dir: &Path, recursive: bool) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    discover_subtitle_files_inner(dir, recursive, &mut files)?;
    files.sort();
    Ok(files)
}

fn discover_subtitle_files_inner(
    dir: &Path,
    recursive: bool,
    files: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() && recursive {
            discover_subtitle_files_inner(&path, recursive, files)?;
        } else if path.is_file() && is_supported_subtitle_path(&path) && !is_generated_output(&path)
        {
            files.push(path);
        }
    }
    Ok(())
}

fn is_generated_output(path: &Path) -> bool {
    path.file_stem()
        .and_then(|value| value.to_str())
        .is_some_and(|stem| stem.ends_with(".translated") || stem.ends_with(".bilingual"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn translates_txt_with_mock_backend() {
        let temporary = temp_root("translate");
        let root = temporary.path().to_path_buf();
        fs::create_dir_all(&root).expect("create temp root");
        let input_path = root.join("clip.txt");
        fs::write(&input_path, "hello\n").expect("write input");

        let mut settings = ResolvedSettings::default();
        settings.translation.target_language = "en".to_owned();
        settings.translation.review_policy = subbake_core::ReviewPolicy::Off;
        let outcome = translate_subtitle(TranslationRequest {
            input_path: input_path.clone(),
            output_path: None,
            output_language_tag: None,
            overwrite: true,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings,
        })
        .expect("translate");
        let output_path = outcome.output_path.expect("output path");
        let output = fs::read_to_string(&output_path).expect("read output");
        let _ = fs::remove_dir_all(&root);

        assert_eq!(output, "[MOCK-EN] hello\n");
        assert_eq!(outcome.result.batches_translated, 1);
    }

    #[test]
    fn translates_ass_and_preserves_script_style_metadata() {
        let temporary = temp_root("translate-ass");
        let root = temporary.path().to_path_buf();
        fs::create_dir_all(&root).expect("create temp root");
        let input_path = root.join("clip.ass");
        fs::write(
            &input_path,
            "[Script Info]\nPlayResY: 1040\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,sans-serif,71\n\n[Events]\nFormat: Start, End, Style, Text\nDialogue: 0:00:00.00,0:00:01.00,Default,{\\i1}hello{\\i0}\n",
        )
        .expect("write ASS input");
        let mut settings = ResolvedSettings::default();
        settings.translation.target_language = "zh-Hans".to_owned();
        settings.translation.review_policy = subbake_core::ReviewPolicy::Off;
        settings.output.bilingual = true;
        settings.output.bilingual_font_scale = 0.9;

        let outcome = translate_subtitle(TranslationRequest {
            input_path,
            output_path: None,
            output_language_tag: None,
            overwrite: true,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings,
        })
        .expect("translate ASS");
        let output_path = outcome.output_path.expect("ASS output path");
        let output = fs::read_to_string(output_path).expect("read ASS output");
        let _ = fs::remove_dir_all(&root);

        assert!(output.contains("PlayResY: 1040"));
        assert!(output.contains("Style: Default,sans-serif,63.9"));
        assert!(output.contains("[MOCK-ZH-HANS]"));
        assert!(output.contains("{\\i1}"));
        assert!(output.contains("{\\i0}"));
        assert!(output.contains("\\N"));
    }

    #[test]
    fn cached_translation_can_be_rerendered_as_bilingual_output() {
        let temporary = temp_root("bilingual-cache-rerender");
        let root = temporary.path().to_path_buf();
        fs::create_dir_all(&root).expect("create temp root");
        let input_path = root.join("clip.txt");
        fs::write(&input_path, "hello\n").expect("write input");

        let mut translated_settings = ResolvedSettings::default();
        translated_settings.translation.target_language = "en".to_owned();
        translated_settings.translation.review_policy = subbake_core::ReviewPolicy::Off;
        let translated = translate_subtitle(TranslationRequest {
            input_path: input_path.clone(),
            output_path: None,
            output_language_tag: None,
            overwrite: true,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: translated_settings,
        })
        .expect("translate source subtitle");

        let mut bilingual_settings = ResolvedSettings::default();
        bilingual_settings.translation.target_language = "en".to_owned();
        bilingual_settings.translation.review_policy = subbake_core::ReviewPolicy::Off;
        bilingual_settings.output.bilingual = true;
        let bilingual = translate_subtitle(TranslationRequest {
            input_path,
            output_path: None,
            output_language_tag: None,
            overwrite: true,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: bilingual_settings,
        })
        .expect("render bilingual subtitle from cache");
        let bilingual_path = bilingual.output_path.expect("bilingual output path");
        let bilingual_text = fs::read_to_string(&bilingual_path).expect("read bilingual output");
        let _ = fs::remove_dir_all(&root);

        assert!(
            translated
                .output_path
                .expect("translated output path")
                .ends_with("clip.translated.txt")
        );
        assert!(bilingual_path.ends_with("clip.bilingual.txt"));
        assert_eq!(bilingual.result.resumed_translation_batches, 1);
        assert_eq!(bilingual_text, "[MOCK-EN] hello\nhello\n");
    }

    #[test]
    fn cinema_proofreads_before_bilingual_render_and_preserves_original() {
        let temporary = temp_root("cinema-proofreading");
        let root = temporary.path();
        let input_path = root.join("clip.srt");
        let output_path = root.join("clip.bilingual.srt");
        let original = "1\n00:00:01,000 --> 00:00:06,000\nI saw teh moon.\n";
        fs::write(&input_path, original).expect("cinema proofreading fixture");
        let mut settings = ResolvedSettings::default();
        settings.translation.source_language = "English".into();
        settings.translation.target_language = "Chinese".into();
        settings.translation.mode = subbake_core::TranslationMode::Cinema;
        settings.translation.review_policy = subbake_core::ReviewPolicy::Full;
        settings.output.bilingual = true;
        settings.storage.runtime_dir = Some(root.join("runtime"));
        for _ in 0..2 {
            let result = translate_subtitle(TranslationRequest {
                input_path: input_path.clone(),
                output_path: Some(output_path.clone()),
                output_language_tag: None,
                overwrite: true,
                runtime_reuse: RuntimeReusePolicy::Configured,
                settings: settings.clone(),
            })
            .expect("cinema proofreading fixture");
            assert_eq!(result.result.review_batches, 1);
            let text = fs::read_to_string(&output_path).expect("cinema proofreading fixture");
            assert!(text.contains("00:00:01,000 --> 00:00:06,000"));
            assert!(text.contains("I saw the moon."));
            assert!(!text.contains("teh"));
            assert_eq!(
                fs::read_to_string(&input_path).expect("cinema proofreading fixture"),
                original
            );
        }
        let dir = fs::read_dir(root.join("runtime/runs"))
            .expect("cinema proofreading fixture")
            .next()
            .expect("cinema proofreading fixture")
            .expect("cinema proofreading fixture")
            .path();
        let report = fs::read_to_string(dir.join("source_correction_report.json"))
            .expect("cinema proofreading fixture");
        assert!(report.contains("I saw teh moon."));
        assert!(report.contains("I saw the moon."));
    }

    #[test]
    fn bitmap_ocr_correction_feeds_bilingual_source_without_changing_timing() {
        let temporary = temp_root("bitmap-ocr-bilingual");
        let root = temporary.path().to_path_buf();
        fs::create_dir_all(&root).expect("create temp root");
        let input_path = root.join("bitmap.srt");
        let output_path = root.join("bitmap.bilingual.srt");
        let input = b"1\n00:00:18,560 --> 00:00:21,230\n| want this\n";
        fs::write(&input_path, input).expect("write OCR source");

        let mut settings = ResolvedSettings::default();
        settings.translation.source_language = "English".to_owned();
        settings.translation.target_language = "Chinese".to_owned();
        settings.translation.mode = subbake_core::TranslationMode::Economy;
        settings.translation.ocr_correction = subbake_core::OcrCorrectionMode::Deterministic;
        settings.translation.review_policy = subbake_core::ReviewPolicy::Off;
        settings.output.bilingual = true;
        settings.storage.runtime_dir = Some(root.join("runtime"));
        let identity = TranslationInputIdentity {
            document: None,
            path: input_path.clone(),
            signature: input_signature_from_bytes(input, None),
            output_path: output_path.clone(),
            execution_fingerprint: None,
            initial_confirmed_context: Vec::new(),
            ocr_source: Some(subbake_core::BitmapOcrSource {
                codec: "hdmv_pgs_subtitle".to_owned(),
                source_language: "eng".to_owned(),
                cues: vec![subbake_core::OcrCueMetadata {
                    id: "1".to_owned(),
                    words: vec![subbake_core::OcrWordConfidence {
                        text: "|".to_owned(),
                        confidence: Some(42),
                    }],
                }],
            }),
        };
        let outcome = translate_subtitle_cancellable_with_progress_and_identity(
            TranslationRequest {
                input_path: input_path.clone(),
                output_path: Some(output_path.clone()),
                output_language_tag: None,
                overwrite: true,
                runtime_reuse: RuntimeReusePolicy::Configured,
                settings,
            },
            &CancellationGuard::never(),
            std::sync::Arc::new(NoopProgress),
            Some(identity),
            QualityGate::Never,
        )
        .expect("translate corrected bitmap OCR source");
        let rendered = fs::read_to_string(&output_path).expect("read bilingual output");
        let ocr = outcome.source_ocr.expect("OCR summary");
        let report_path = ocr.report_path.expect("OCR report path");
        let report: OcrCorrectionReport =
            serde_json::from_str(&fs::read_to_string(report_path).expect("read OCR report"))
                .expect("parse OCR report");
        let _ = fs::remove_dir_all(&root);

        assert!(rendered.contains("00:00:18,560 --> 00:00:21,230"));
        assert!(rendered.contains("I want this"));
        assert!(!rendered.contains("\n| want this\n"));
        assert_eq!(ocr.deterministic_corrections, 1);
        assert_eq!(report.changes[0].original_source, "| want this");
        assert_eq!(report.changes[0].corrected_source, "I want this");
    }

    #[test]
    fn dry_run_does_not_write_output() {
        let temporary = temp_root("dry-run");
        let root = temporary.path().to_path_buf();
        fs::create_dir_all(&root).expect("create temp root");
        let input_path = root.join("clip.txt");
        fs::write(&input_path, "hello\n").expect("write input");
        let output_path = root.join("custom.txt");
        let mut settings = ResolvedSettings::default();
        settings.translation.dry_run = true;

        let outcome = translate_subtitle(TranslationRequest {
            input_path,
            output_path: Some(output_path.clone()),
            output_language_tag: None,
            overwrite: true,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings,
        })
        .expect("dry run");
        let output_exists = output_path.exists();
        let _ = fs::remove_dir_all(&root);

        assert!(outcome.result.dry_run);
        assert!(!output_exists);
    }

    #[test]
    fn qa_gate_rejects_translation_before_output_is_published() {
        let temporary = temp_root("qa-gate");
        let root = temporary.path().to_path_buf();
        fs::create_dir_all(&root).expect("create temp root");
        let input_path = root.join("clip.txt");
        fs::write(
            &input_path,
            "this subtitle line is deliberately much longer than the default readability limit\n",
        )
        .expect("write input");
        let output_path = root.join("custom.txt");
        let mut settings = ResolvedSettings::default();
        settings.translation.target_language = "en".to_owned();
        settings.translation.review_policy = subbake_core::ReviewPolicy::Off;

        let error = translate_subtitle_cancellable_with_progress_and_quality(
            TranslationRequest {
                input_path,
                output_path: Some(output_path.clone()),
                output_language_tag: None,
                overwrite: true,
                runtime_reuse: RuntimeReusePolicy::Configured,
                settings,
            },
            &CancellationGuard::never(),
            std::sync::Arc::new(NoopProgress),
            QualityGate::Warning,
        )
        .expect_err("QA warning gate should reject a long line");

        assert!(error.to_string().contains("QA threshold failed"));
        assert!(!output_path.exists());
    }

    #[test]
    fn unified_translation_does_not_treat_arbitrary_media_as_subtitles() {
        let error = translate_input(TranslationRequest {
            input_path: PathBuf::from("movie.avi"),
            output_path: None,
            output_language_tag: None,
            overwrite: true,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: ResolvedSettings::default(),
        })
        .expect_err("unsupported media translation must require the explicit pipeline");

        assert!(error.to_string().contains("when transcription is required"));
    }

    #[test]
    fn subtitle_translation_rejects_supported_media_containers() {
        let error = translate_subtitle(TranslationRequest {
            input_path: PathBuf::from("movie.mkv"),
            output_path: None,
            output_language_tag: None,
            overwrite: true,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: ResolvedSettings::default(),
        })
        .expect_err("subtitle-only service must reject a container");

        assert!(error.to_string().contains("accepts subtitle files only"));
        assert!(error.to_string().contains("use `pipeline`"));
    }

    #[test]
    fn batch_skips_existing_outputs() {
        let temporary = temp_root("batch-skip");
        let root = temporary.path().to_path_buf();
        fs::create_dir_all(&root).expect("create temp root");
        let input_path = root.join("clip.txt");
        fs::write(&input_path, "hello\n").expect("write input");
        let output_path = root.join("clip.translated.txt");
        fs::write(&output_path, "existing\n").expect("write output");

        let outcome = translate_subtitle_batch(BatchTranslationRequest {
            root: root.clone(),
            recursive: false,
            overwrite: false,
            fail_fast: false,
            retry_manifest: None,
            output_dir: None,
            output_language_tag: None,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: ResolvedSettings::default(),
        })
        .expect("batch translate");
        let output = fs::read_to_string(&output_path).expect("read output");
        let _ = fs::remove_dir_all(&root);

        assert_eq!(outcome.processed, 0);
        assert_eq!(outcome.skipped, vec![input_path]);
        assert_eq!(output, "existing\n");
    }

    #[test]
    fn batch_parse_error_identifies_the_malformed_file_and_block() {
        let temporary = temp_root("batch-malformed");
        let root = temporary.path().to_path_buf();
        fs::create_dir_all(&root).expect("create temp root");
        let input_path = root.join("broken.srt");
        fs::write(
            &input_path,
            "1\n00:00:01,000 --> 00:00:02,000\nHello\n\nas a warning.\n",
        )
        .expect("write malformed subtitle");

        let error = translate_subtitle_batch(BatchTranslationRequest {
            root: root.clone(),
            recursive: false,
            overwrite: false,
            fail_fast: true,
            retry_manifest: None,
            output_dir: None,
            output_language_tag: None,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: ResolvedSettings::default(),
        })
        .expect_err("malformed subtitle should stop the batch");
        let message = error.to_string();
        let _ = fs::remove_dir_all(&root);

        assert!(message.contains(&input_path.display().to_string()));
        assert!(message.contains("Malformed SRT block:\nas a warning."));
    }

    #[test]
    fn batch_continues_after_a_file_failure_and_persists_a_complete_manifest() {
        let temporary = temp_root("batch-continue");
        let root = temporary.path().to_path_buf();
        fs::create_dir_all(&root).expect("create temp root");
        let malformed = root.join("bad.srt");
        let valid = root.join("good.txt");
        fs::write(&malformed, "as a warning.\n").expect("write malformed subtitle");
        fs::write(&valid, "hello\n").expect("write valid subtitle");

        let outcome = translate_subtitle_batch(BatchTranslationRequest {
            root: root.clone(),
            recursive: false,
            overwrite: false,
            fail_fast: false,
            retry_manifest: None,
            output_dir: None,
            output_language_tag: None,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: ResolvedSettings::default(),
        })
        .expect("ordinary file failure should not stop the batch");
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&outcome.manifest_path).expect("read batch manifest"))
                .expect("parse batch manifest");
        let retry_manifest = outcome.manifest_path.clone();
        fs::write(&malformed, "1\n00:00:00,000 --> 00:00:01,000\nFixed\n\n")
            .expect("repair malformed input");
        let retry = translate_subtitle_batch(BatchTranslationRequest {
            root: root.clone(),
            recursive: false,
            overwrite: false,
            fail_fast: false,
            retry_manifest: Some(retry_manifest),
            output_dir: None,
            output_language_tag: None,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: ResolvedSettings::default(),
        })
        .expect("retry failed inputs only");
        let _ = fs::remove_dir_all(&root);

        assert_eq!(outcome.processed, 1);
        assert_eq!(outcome.failures.len(), 1);
        assert_eq!(outcome.failures[0].input, malformed);
        assert_eq!(manifest["version"], 1);
        assert_eq!(manifest["complete"], true);
        assert_eq!(manifest["failures"].as_array().map(Vec::len), Some(1));
        assert_eq!(retry.processed, 1);
        assert!(retry.failures.is_empty());
        assert_eq!(retry.inputs, vec![malformed]);
    }

    #[test]
    fn single_translation_rejects_existing_output_without_overwrite() {
        let temporary = temp_root("single-overwrite");
        let root = temporary.path().to_path_buf();
        fs::create_dir_all(&root).expect("create root");
        let input = root.join("clip.txt");
        let output = root.join("clip.translated.txt");
        fs::write(&input, "hello\n").expect("write input");
        fs::write(&output, "existing\n").expect("write output");

        let error = translate_subtitle(TranslationRequest {
            input_path: input,
            output_path: Some(output.clone()),
            output_language_tag: None,
            overwrite: false,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: ResolvedSettings::default(),
        })
        .expect_err("existing output must fail");
        let content = fs::read_to_string(&output).expect("read output");
        let _ = fs::remove_dir_all(&root);

        assert!(error.to_string().contains("overwrite is false"));
        assert_eq!(content, "existing\n");
    }

    #[test]
    fn fresh_file_and_batch_translation_ignore_configured_reuse_stores() {
        let temporary = temp_root("fresh-reuse-isolation");
        let root = temporary.path().to_path_buf();
        let input = root.join("clip.txt");
        fs::write(&input, "hello\n").expect("write input");

        let shared_runtime = root.join("shared-runtime");
        let mut seeded_settings = ResolvedSettings::default();
        seeded_settings.translation.target_language = "en".to_owned();
        seeded_settings.translation.review_policy = subbake_core::ReviewPolicy::Off;
        seeded_settings.storage.runtime_dir = Some(shared_runtime.clone());
        translate_subtitle(TranslationRequest {
            input_path: input.clone(),
            output_path: Some(root.join("seeded.txt")),
            output_language_tag: None,
            overwrite: true,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: seeded_settings.clone(),
        })
        .expect("seed configured translation reuse stores");

        let invalid_shared_glossary = root.join("shared-glossary.json");
        fs::write(&invalid_shared_glossary, b"not valid glossary JSON")
            .expect("write invalid shared glossary");
        let mut fresh_settings = seeded_settings;
        fresh_settings.storage.glossary_path = Some(invalid_shared_glossary.clone());
        let fresh_file = translate_subtitle(TranslationRequest {
            input_path: input.clone(),
            output_path: Some(root.join("fresh.txt")),
            output_language_tag: None,
            overwrite: true,
            runtime_reuse: RuntimeReusePolicy::Fresh,
            settings: fresh_settings.clone(),
        })
        .expect("fresh file translation must not load shared stores");

        let batch_root = root.join("batch");
        fs::create_dir(&batch_root).expect("create batch root");
        fs::write(batch_root.join("episode.txt"), "hello\n").expect("write batch input");
        let fresh_batch = translate_subtitle_batch(BatchTranslationRequest {
            root: batch_root,
            recursive: false,
            overwrite: true,
            fail_fast: true,
            retry_manifest: None,
            output_dir: None,
            output_language_tag: None,
            runtime_reuse: RuntimeReusePolicy::Fresh,
            settings: fresh_settings,
        })
        .expect("fresh batch translation must not load shared stores");

        let file_runtime = fresh_file.runtime_dir.expect("fresh file runtime");
        let batch_runtime = fresh_batch.runtime_dir.expect("fresh batch runtime");
        assert_ne!(file_runtime, batch_runtime);
        assert!(file_runtime.is_dir());
        assert!(batch_runtime.is_dir());
        assert!(file_runtime.starts_with(shared_runtime.join("fresh")));
        assert!(batch_runtime.starts_with(shared_runtime.join("fresh")));
        assert_eq!(fresh_file.result.cache_hits, 0);
        assert_eq!(fresh_file.result.resumed_translation_batches, 0);
        assert_eq!(fresh_file.result.resumed_review_batches, 0);
        assert_eq!(fresh_file.result.translation_memory_hits, 0);
        assert_eq!(fresh_batch.cache_hits, 0);
        assert_eq!(fresh_batch.resumed_translation_batches, 0);
        assert_eq!(fresh_batch.resumed_review_batches, 0);
        assert_eq!(fresh_batch.translation_memory_hits, 0);
        assert_eq!(
            fs::read_to_string(invalid_shared_glossary).expect("shared glossary remains readable"),
            "not valid glossary JSON"
        );
    }

    #[test]
    fn concurrent_fresh_runtime_allocation_is_unique_and_creates_directories() {
        let temporary = temp_root("fresh-runtime-concurrency");
        let root = temporary.path().to_path_buf();
        let input = root.join("clip.txt");
        fs::write(&input, "hello\n").expect("write input");
        let runtime_root = root.join("runtime");

        let workers = (0..12)
            .map(|index| {
                let input = input.clone();
                let output = root.join(format!("translated-{index}.txt"));
                let runtime_root = runtime_root.clone();
                std::thread::spawn(move || {
                    let mut settings = ResolvedSettings::default();
                    settings.translation.target_language = "en".to_owned();
                    settings.translation.review_policy = subbake_core::ReviewPolicy::Off;
                    settings.storage.runtime_dir = Some(runtime_root);
                    translate_subtitle(TranslationRequest {
                        input_path: input,
                        output_path: Some(output),
                        output_language_tag: None,
                        overwrite: true,
                        runtime_reuse: RuntimeReusePolicy::Fresh,
                        settings,
                    })
                    .expect("concurrent fresh translation")
                    .runtime_dir
                    .expect("fresh runtime path")
                })
            })
            .collect::<Vec<_>>();
        let runtimes = workers
            .into_iter()
            .map(|worker| worker.join().expect("join fresh translation"))
            .collect::<Vec<_>>();
        let unique = runtimes.iter().collect::<std::collections::HashSet<_>>();

        assert_eq!(unique.len(), runtimes.len());
        assert!(runtimes.iter().all(|path| path.is_dir()));
        assert!(
            runtimes
                .iter()
                .all(|path| path.starts_with(runtime_root.join("fresh")))
        );
    }

    fn temp_root(label: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("subbake-translation-{label}-"))
            .tempdir()
            .expect("create temporary translation root")
    }
}
