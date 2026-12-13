use crate::CliResult;
use crate::args::WhisperArgs;
use crate::output::print_whisper_outcome;
use subbake_app::transcription::{WhisperRequest, whisper};

pub fn run(args: WhisperArgs) -> CliResult<()> {
    let cancellation = crate::cancellation::CliCancellation::new()?;
    let outcome = whisper(
        WhisperRequest {
            action: args.action,
            binary_path: args.binary_path,
            models_dir: args.models_dir,
            build_variant: args.build_variant,
        },
        &cancellation.context(),
    )?;
    print_whisper_outcome(&outcome, args.json);
    Ok(())
}
