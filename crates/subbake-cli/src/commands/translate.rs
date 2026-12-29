use std::path::PathBuf;

use crate::CliResult;
use crate::args::{BatchArgs, TranslateArgs};
use crate::output::{print_batch_translation_outcome, print_translation_outcome};
use subbake_app::translation::{
    BatchTranslationRequest, RuntimeReusePolicy, TranslationRequest, translate,
    translate_batch as batch,
};

pub fn translate_file(args: TranslateArgs) -> CliResult<Option<PathBuf>> {
    let result = execute(args.tui, args.json, move |cx| {
        translate(
            TranslationRequest {
                input_path: args.input_path,
                output_path: args.output,
                output_language_tag: None,
                overwrite: args.overwrite,
                runtime_reuse: RuntimeReusePolicy::Configured,
                settings: args.settings,
            },
            args.qa_fail_on,
            cx,
        )
    })?;
    Ok(print_translation_outcome(&result.outcome, args.json)?)
}

pub fn translate_batch(args: BatchArgs) -> CliResult<()> {
    let outcome = execute(args.tui, args.json, move |cx| {
        batch(
            BatchTranslationRequest {
                root: args.dir,
                recursive: args.recursive,
                overwrite: args.overwrite,
                fail_fast: args.fail_fast,
                retry_manifest: args.retry_failed,
                output_dir: None,
                output_language_tag: None,
                runtime_reuse: RuntimeReusePolicy::Configured,
                settings: args.translate.settings,
            },
            args.qa_fail_on,
            cx,
        )
    })?;
    print_batch_translation_outcome(&outcome, args.json);
    Ok(())
}

fn execute<T: Send>(
    tui: bool,
    json: bool,
    run: impl FnOnce(&subbake_app::TaskContext) -> subbake_app::AppResult<T> + Send,
) -> CliResult<T> {
    if tui && json {
        return Err(crate::CliError::usage(
            "--tui cannot be combined with --json",
        ));
    }
    let cancellation = crate::cancellation::CliCancellation::new()?;
    let cx = cancellation.context();
    #[cfg(feature = "agent")]
    if tui {
        return Ok(subbake_tui::monitor::run(cx, run)?);
    }
    Ok(run(&cx)?)
}
