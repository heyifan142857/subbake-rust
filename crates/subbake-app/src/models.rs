pub use subbake_adapters::models::{ModelAction, ModelInstallState};
pub fn manage(
    action: ModelAction,
    name: &str,
    cx: &crate::TaskContext,
) -> crate::AppResult<Vec<ModelInstallState>> {
    subbake_adapters::models::manage(action, name, &cx.cancellation, &cx.progress)
}
