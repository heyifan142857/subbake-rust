use crate::args::QaArgs;
use crate::{CliError, CliResult};
use subbake_app::inspection::check_quality;

pub fn run(args: QaArgs) -> CliResult<()> {
    let (report, failed) = check_quality(&args.subtitle_path, args.fail_on)?;
    if args.json {
        crate::output::print_json_value(
            "qa_report",
            serde_json::to_value(&report).map_err(|error| {
                subbake_app::AppError::invalid_input(format!("encode QA report: {error}"))
            })?,
        );
    } else {
        println!("Segments: {}", report.segments);
        println!(
            "QA findings: {} error(s), {} warning(s)",
            report.errors, report.warnings
        );
        for issue in &report.issues {
            println!(
                "  {:?} [{}] {:?}: {}",
                issue.severity, issue.segment_id, issue.kind, issue.message
            );
        }
    }

    if failed {
        return Err(CliError::usage(format!(
            "subtitle QA threshold failed with {} error(s) and {} warning(s)",
            report.errors, report.warnings
        )));
    }
    Ok(())
}
