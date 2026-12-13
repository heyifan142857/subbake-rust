use crate::{CliError, CliResult};
use subbake_app::models::{ModelAction, manage};
pub fn run(args: &[String]) -> CliResult<()> {
    let json = args.iter().any(|x| x == "--json");
    let words = args
        .iter()
        .map(String::as_str)
        .filter(|x| *x != "--json")
        .collect::<Vec<_>>();
    let (action, name) = match words.as_slice() {
        [] | ["list" | "status"] => (ModelAction::List, ""),
        ["install", name] => (ModelAction::Install, *name),
        ["verify", name] => (ModelAction::Verify, *name),
        ["uninstall", name] => (ModelAction::Uninstall, *name),
        _ => {
            return Err(CliError::usage(
                "Usage: sbake models list | install|verify|uninstall <model>",
            ));
        }
    };
    let cancellation = crate::cancellation::CliCancellation::new()?;
    let states = manage(action, name, &cancellation.context())?;
    if json {
        println!("{}", serde_json::json!(states))
    } else {
        for s in states {
            println!(
                "{}  {}  {} bytes  {}",
                s.name,
                if s.installed { "installed" } else { "missing" },
                s.bytes,
                s.path.display()
            );
        }
    }
    Ok(())
}
