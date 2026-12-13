use subbake_app::inspection::{ProjectConsistencyIssue, ProjectTranslationStatus};
use subbake_app::inspection::{ProjectInspectionRequest, inspect_project};

use crate::args::ProjectArgs;
use crate::{CliError, CliResult};

pub fn run(args: ProjectArgs) -> CliResult<()> {
    let inspection = inspect_project(
        ProjectInspectionRequest {
            root: args.root,
            recursive: args.recursive,
        },
        args.output.as_deref(),
        args.fail_on,
    )?;
    let report = inspection.report;
    if args.json {
        crate::output::print_json_value(
            "project_report",
            serde_json::to_value(&report).map_err(|error| {
                subbake_app::AppError::invalid_input(format!("encode project report: {error}"))
            })?,
        );
    } else {
        println!("Project: {}", report.root);
        println!(
            "Files: {} total, {} pending, {} translated, {} bilingual",
            report.summary.files,
            report.summary.pending,
            report.summary.translated,
            report.summary.bilingual
        );
        println!(
            "QA: {} error(s), {} warning(s); consistency: {} issue(s)",
            report.summary.qa_errors, report.summary.qa_warnings, report.summary.consistency_issues
        );
        for file in &report.files {
            let status = match file.status {
                ProjectTranslationStatus::Pending => "pending",
                ProjectTranslationStatus::Translated => "translated",
                ProjectTranslationStatus::Bilingual => "bilingual",
            };
            println!(
                "  [{status}] {} ({} segments)",
                file.source_path, file.segments
            );
        }
        for issue in &report.consistency_issues {
            match issue {
                ProjectConsistencyIssue::SegmentAlignment {
                    source_path,
                    output_path,
                    source_segments,
                    output_segments,
                } => println!(
                    "  alignment: {source_path} -> {output_path} ({source_segments} vs {output_segments})"
                ),
                ProjectConsistencyIssue::DivergentTranslation {
                    source_text,
                    translations,
                    ..
                } => println!(
                    "  divergent: {:?} has {} translations: {}",
                    source_text,
                    translations.len(),
                    translations.join(" | ")
                ),
            }
        }
        if let Some(path) = &args.output {
            println!("Report: {}", path.display());
        }
    }

    if inspection.failed {
        return Err(CliError::usage(format!(
            "project preflight failed with {} QA error(s), {} QA warning(s), and {} consistency issue(s)",
            report.summary.qa_errors, report.summary.qa_warnings, report.summary.consistency_issues
        )));
    }
    Ok(())
}
