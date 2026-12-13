use crate::{AppError, AppResult, QualityGate};
use std::path::Path;
pub use subbake_adapters::{ProjectInspectionRequest, is_supported_subtitle_path};
use subbake_adapters::{read_document, write_file_atomically};
use subbake_core::{EvaluationReport, QualityPolicy, SubtitleDocument, inspect_quality};
pub use subbake_core::{
    ProjectConsistencyIssue, ProjectReport, ProjectTranslationStatus, QualityReport,
    QualitySeverity,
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

/// Inspect only the active source/output pair for each episode. Prior revisions
/// and unselected media must never enter cross-episode comparisons.
pub fn inspect_season(
    root: &Path,
    episodes: &[crate::workspace::Episode],
    season: u32,
) -> AppResult<ProjectReport> {
    use crate::workspace::EpisodeSource;
    use subbake_core::project::ProjectDocumentPair;
    let mut pairs = vec![];
    let load = |p: &Path| -> AppResult<SubtitleDocument> {
        let full = root.join(p).canonicalize()?;
        if !full.starts_with(root) {
            return Err(AppError::invalid_input("Subtitle outside workspace"));
        }
        read_document(&full)
    };
    for e in episodes.iter().filter(|ep| ep.season == season) {
        let source = match &e.source {
            Some(EpisodeSource::Subtitle(path)) => path,
            Some(_) => {
                let Some(path) = &e.original else { continue };
                path
            }
            _ => continue,
        };
        let output = e
            .output
            .as_deref()
            .filter(|_| e.state == crate::queue::JobState::Completed);
        pairs.push(ProjectDocumentPair {
            source_path: source.display().to_string(),
            source: load(source)?,
            output_path: output.map(|p| p.display().to_string()),
            output: output.map(load).transpose()?,
            bilingual: output.is_some_and(|p| {
                p.file_stem()
                    .is_some_and(|s| s.to_string_lossy().ends_with(".bilingual"))
            }),
        });
    }
    // The shared project report sorts paths lexically. Studio follows episode order.
    let order = pairs
        .iter()
        .enumerate()
        .map(|(i, p)| (p.source_path.clone(), i))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut report = subbake_core::project::inspect_project(
        format!("Season {season:02}"),
        pairs,
        QualityPolicy::default(),
    );
    report
        .files
        .sort_by_key(|f| order.get(&f.source_path).copied());
    Ok(report)
}
