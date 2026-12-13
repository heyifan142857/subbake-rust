use crate::CliResult;
use crate::args::EvaluateArgs;
use subbake_app::{AppError as AdapterError, inspection::evaluate};

pub fn run(args: EvaluateArgs) -> CliResult<()> {
    let report = evaluate(&args.candidate_path, &args.reference_path)?;
    if args.json {
        let result = serde_json::to_value(&report).map_err(|error| {
            AdapterError::invalid_input(format!("encode evaluation report: {error}"))
        })?;
        crate::output::print_json_value("evaluation_report", result);
    } else {
        println!("Segments: {}", report.segments);
        println!("Exact matches: {}", report.exact_matches);
        println!("chrF: {:.4}", report.chrf);
        println!(
            "MQM mechanical findings: {} critical, {} major, {} minor",
            report.mqm.critical, report.mqm.major, report.mqm.minor
        );
    }
    Ok(())
}
