use crate::CliResult;
use crate::args::TranscribeArgs;
use crate::output::print_transcription_outcome;
use subbake_app::transcription::{TranscriptionRequest, transcribe};

pub fn run(args: TranscribeArgs) -> CliResult<()> {
    let cancellation = crate::cancellation::CliCancellation::new()?;
    let outcome = transcribe(
        TranscriptionRequest {
            media_path: args.media_path,
            output_path: args.output,
            overwrite: args.overwrite,
            settings: args.settings,
        },
        args.qa_fail_on,
        &cancellation.context(),
    )?;
    print_transcription_outcome(&outcome, args.json);
    Ok(())
}
