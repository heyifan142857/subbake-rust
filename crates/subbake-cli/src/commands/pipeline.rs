use crate::CliResult;
use crate::args::PipelineArgs;
use crate::output::print_pipeline_outcome;
use subbake_app::transcription::{PipelineRequest, pipeline};

pub fn run(args: PipelineArgs) -> CliResult<()> {
    let cancellation = crate::cancellation::CliCancellation::new()?;
    let outcome = pipeline(
        PipelineRequest {
            input_path: args.input_path,
            output_path: args.output,
            settings: args.settings,
            transcription_settings: args.transcription_settings,
        },
        args.qa_fail_on,
        &cancellation.context(),
    )?;
    print_pipeline_outcome(&outcome, args.json)?;
    Ok(())
}
