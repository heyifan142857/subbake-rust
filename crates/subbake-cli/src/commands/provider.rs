use subbake_app::management::{ProviderCheckRequest, check_provider};

use crate::CliResult;
use crate::args::ProviderArgs;
use crate::output::print_provider_check_outcome;

pub fn run(args: ProviderArgs) -> CliResult<()> {
    let cancellation = crate::cancellation::CliCancellation::new()?;
    let outcome = check_provider(
        ProviderCheckRequest {
            config: args.config,
        },
        &cancellation.context(),
    )?;
    print_provider_check_outcome(&outcome, args.json);
    Ok(())
}
