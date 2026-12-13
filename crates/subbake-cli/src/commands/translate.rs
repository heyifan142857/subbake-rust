use std::path::PathBuf;

use crate::CliResult;
use crate::args::{BatchArgs, TranslateArgs};
use crate::output::{print_batch_translation_outcome, print_translation_outcome};
use subbake_app::translation::{
    BatchTranslationRequest, RuntimeReusePolicy, TranslationRequest, translate,
    translate_batch as batch,
};

pub fn translate_file(args: TranslateArgs) -> CliResult<Option<PathBuf>> {
    let cancellation = crate::cancellation::CliCancellation::new()?;
    let result = translate(
        TranslationRequest {
            input_path: args.input_path,
            output_path: args.output,
            output_language_tag: None,
            overwrite: args.overwrite,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: args.settings,
        },
        args.qa_fail_on,
        &cancellation.context(),
    )?;
    Ok(print_translation_outcome(&result.outcome, args.json)?)
}

pub fn translate_batch(args: BatchArgs) -> CliResult<()> {
    let cancellation = crate::cancellation::CliCancellation::new()?;
    let outcome = batch(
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
        &cancellation.context(),
    )?;
    print_batch_translation_outcome(&outcome, args.json);
    Ok(())
}
