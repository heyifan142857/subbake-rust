pub use subbake_adapters::models::{ModelAction, ModelInstallState};
pub fn manage(
    action: ModelAction,
    name: &str,
    cx: &crate::TaskContext,
) -> crate::AppResult<Vec<ModelInstallState>> {
    subbake_adapters::models::manage(action, name, &cx.cancellation, &cx.progress)
}

pub fn choose_directory(
    path: Option<std::path::PathBuf>,
    external: bool,
    cx: &crate::TaskContext,
) -> crate::AppResult<Vec<ModelInstallState>> {
    subbake_adapters::models::choose_directory(path, external, &cx.cancellation, &cx.progress)
}
