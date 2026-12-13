use crate::{AppError, AppResult, QualityGate};
use std::path::Path;
pub use subbake_adapters::{ProjectInspectionRequest, is_supported_subtitle_path};
use subbake_adapters::{read_document, write_file_atomically};
use subbake_core::{
    EvaluationReport, ProjectReport, QualityPolicy, SubtitleDocument, inspect_quality,
};
pub use subbake_core::{
    ProjectConsistencyIssue, ProjectTranslationStatus, QualityReport, QualitySeverity,
};

pub struct SubtitleInspection {
    pub document: SubtitleDocument,
    pub quality: QualityReport,
}

pub fn inspect_subtitle(path: &Path) -> AppResult<SubtitleInspection> {
    let document = read_document(path)?;
    let quality = inspect_quality(&document, QualityPolicy::default());
    Ok(SubtitleInspection { document, quality })
}

pub fn check_quality(path: &Path, gate: QualityGate) -> AppResult<(QualityReport, bool)> {
    let report = inspect_subtitle(path)?.quality;
    let failed = gate.fails(&report);
    Ok((report, failed))
}

pub fn evaluate(candidate: &Path, reference: &Path) -> AppResult<EvaluationReport> {
    Ok(subbake_core::evaluate(
        &read_document(candidate)?,
        &read_document(reference)?,
    )?)
}

/// Reports must still be available for display when a threshold fails.
pub struct ProjectInspection {
    pub report: ProjectReport,
    pub failed: bool,
}

pub fn inspect_project(
    request: ProjectInspectionRequest,
    output: Option<&Path>,
    gate: QualityGate,
) -> AppResult<ProjectInspection> {
    let report = subbake_adapters::inspect_subtitle_project(request)?;
    if let Some(path) = output {
        let encoded = serde_json::to_vec_pretty(&report)
            .map_err(|error| AppError::invalid_input(format!("encode project report: {error}")))?;
        write_file_atomically(path, &encoded)?;
    }
    let summary = &report.summary;
    let failed = gate != QualityGate::Never
        && (summary.consistency_issues > 0
            || summary.qa_errors > 0
            || (gate == QualityGate::Warning && summary.qa_warnings > 0));
    Ok(ProjectInspection { report, failed })
}
