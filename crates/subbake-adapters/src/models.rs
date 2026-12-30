use std::path::Path;
use std::path::PathBuf;
pub fn home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
        })
        .join("subbake")
}
fn preference() -> PathBuf {
    home().join("asr-directory.json")
}
fn selected_directory() -> Option<(PathBuf, bool)> {
    if std::env::var_os("SUBBAKE_MODELS").is_some() {
        return None;
    }
    serde_json::from_slice::<Option<(PathBuf, bool)>>(&fs::read(preference()).ok()?)
        .ok()
        .flatten()
        .filter(|(p, _)| p.is_absolute())
}
pub fn choose_directory(
    path: Option<PathBuf>,
    external: bool,
    c: &CancellationGuard,
    progress: &SharedProgress,
) -> AdapterResult<Vec<ModelInstallState>> {
    if std::env::var_os("SUBBAKE_MODELS").is_some() {
        return Err(AdapterError::invalid_input(
            "SUBBAKE_MODELS overrides the directory. Unset it before changing this setting.",
        ));
    }
    let selection = if let Some(path) = path {
        let mut base = path.canonicalize()?;
        if !base.is_dir() {
            return Err(AdapterError::invalid_input("Select a directory"));
        }
        if external {
            let models: std::collections::BTreeMap<String, serde_json::Value> =
                serde_json::from_str(MANIFEST)
                    .map_err(|_| AdapterError::invalid_input("Invalid manifest"))?;
            if models
                .values()
                .any(|spec| spec["folder"].as_str() == base.file_name().and_then(|x| x.to_str()))
            {
                base.pop();
            }
            let mut found = false;
            for (name, spec) in models {
                if base
                    .join(spec["folder"].as_str().unwrap_or_default())
                    .exists()
                {
                    manage_at(&base, true, ModelAction::Verify, &name, c, progress)?;
                    found = true;
                }
            }
            if !found {
                return Err(AdapterError::invalid_input(
                    "Select an official Qwen snapshot or its parent folder",
                ));
            }
        }
        Some((base, external))
    } else {
        None
    };
    c.check()?;
    crate::write_file_atomically(
        &preference(),
        &serde_json::to_vec(&selection)
            .map_err(|_| AdapterError::invalid_input("Invalid model directory"))?,
    )?;
    manage(ModelAction::List, "", c, progress)
}
pub fn directory() -> PathBuf {
    std::env::var_os("SUBBAKE_MODELS")
        .map(PathBuf::from)
        .or_else(|| selected_directory().map(|(p, _)| p))
        .unwrap_or_else(|| home().join("models/asr"))
}
pub fn python() -> PathBuf {
    std::env::var_os("SUBBAKE_ASR_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join("runtimes/qwen-asr/bin/python"))
}
use crate::{AdapterError, AdapterResult, process::ProcessSupervisor};
use sha2::{Digest, Sha256};
use std::{fs, process::Command};
use subbake_core::{CancellationGuard, ProgressEvent, ProgressUnit, SharedProgress, TaskKind};
const MANIFEST: &str = include_str!("models.json");
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelAction {
    List,
    Install,
    Verify,
    Uninstall,
}
#[derive(Debug, serde::Serialize)]
pub struct ModelInstallState {
    pub name: String,
    pub installed: bool,
    pub managed: bool,
    pub bytes: u64,
    pub path: PathBuf,
}
pub fn manage(
    action: ModelAction,
    name: &str,
    c: &CancellationGuard,
    progress: &SharedProgress,
) -> AdapterResult<Vec<ModelInstallState>> {
    let (base, external) = selected_directory().unwrap_or_else(|| (directory(), false));
    manage_at(&base, external, action, name, c, progress)
}
// Do not forward raw uv or HTTP diagnostics. They may contain authenticated URLs.
fn install_phase(stage: &str) -> Option<(&'static str, &'static str)> {
    Some(match stage {
        "PYTHON" => (
            "PYTHON",
            "Could not provision Python 3.12. Check uv or run uv python install 3.12.",
        ),
        "VENV" => (
            "VENV",
            "Could not create the isolated Python environment. Check uv and directory permissions.",
        ),
        "PYTORCH" => (
            "PYTORCH",
            "PyTorch CPU installation failed. Check download.pytorch.org and free disk space.",
        ),
        "QWEN_PACKAGES" => (
            "QWEN_PACKAGES",
            "Qwen dependencies could not be installed. Check the Python package index and disk space.",
        ),
        "IMPORT_QWEN" => (
            "IMPORT_QWEN",
            "The installed Python environment could not import qwen_asr.",
        ),
        "DOWNLOAD" => (
            "DOWNLOAD",
            "Model transfer failed. Check huggingface.co and free disk space.",
        ),
        _ => return None,
    })
}
fn manage_at(
    base: &Path,
    external: bool,
    action: ModelAction,
    name: &str,
    c: &CancellationGuard,
    progress: &SharedProgress,
) -> AdapterResult<Vec<ModelInstallState>> {
    if external && matches!(action, ModelAction::Install | ModelAction::Uninstall) {
        return Err(AdapterError::invalid_input(
            "External model folder is read-only. Reset to managed storage first.",
        ));
    }
    let models: std::collections::BTreeMap<String, serde_json::Value> =
        serde_json::from_str(MANIFEST)
            .map_err(|_| AdapterError::invalid_input("Invalid model manifest"))?;

    if action != ModelAction::List {
        if !models.contains_key(name) {
            return Err(AdapterError::invalid_input(
                "Unknown model. See sbake models list",
            ));
        }
        let mut cmd = Command::new("python3");
        cmd.args([
            "-I",
            "-c",
            include_str!("installer.py"),
            &format!("{action:?}").to_lowercase(),
            name,
        ])
        .arg(base)
        .arg(python())
        .arg(MANIFEST);
        let mut phase = "";
        let output =
            ProcessSupervisor::run_with_stdout_lines(&mut cmd, c, "model management", |line| {
                if let Some(stage) = line.strip_prefix("phase ")
                    && let Some((label, _)) = install_phase(stage)
                {
                    phase = label;
                    progress.emit(ProgressEvent::running(
                        TaskKind::Transcription,
                        label,
                        0,
                        None,
                        ProgressUnit::Steps,
                    ));
                } else if let Some((done, total)) = line.split_once(' ')
                    && let (Ok(done), Ok(total)) = (done.parse(), total.parse())
                {
                    progress.emit(ProgressEvent::running(
                        TaskKind::Transcription,
                        "DOWNLOAD",
                        done,
                        Some(total),
                        ProgressUnit::Bytes,
                    ));
                }
            })?;
        if !output.status.success() {
            let reason = String::from_utf8_lossy(&output.stderr);
            let message = reason
                .lines()
                .last()
                .and_then(|line| line.strip_prefix("SubBake: "))
                .or_else(|| install_phase(phase).map(|(_, hint)| hint))
                .unwrap_or("Check the selected folder and model files.");
            return Err(AdapterError::invalid_input(format!(
                "{action:?} failed. {message}"
            )));
        }
    }
    Ok(models
        .into_iter()
        .map(|(name, spec)| {
            let path = base.join(spec["folder"].as_str().unwrap_or_default());
            let mut bytes = 0;
            let mut installed = !path.is_symlink();
            for (file, info) in spec["files"].as_object().into_iter().flatten() {
                let len = fs::symlink_metadata(path.join(file))
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| m.len());
                bytes += len.unwrap_or_default();
                installed &= len == info[0].as_u64();
            }
            ModelInstallState {
                name,
                installed,
                managed: !external && path.join(".subbake-model").is_file(),
                bytes,
                path,
            }
        })
        .collect())
}
pub(crate) fn hash_file(path: &Path, cancellation: &CancellationGuard) -> AdapterResult<String> {
    use std::io::Read;

    let mut file = fs::File::open(path).map_err(|source| {
        AdapterError::external_io("open file for checksum", Some(path.to_path_buf()), source)
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        cancellation.check().map_err(AdapterError::from)?;
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_installer_tests() {
        let result = Command::new("python3")
            .args(["-I", "tests/installer.py"])
            .output()
            .expect("start Python installer tests");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    #[test]
    fn linked_folder_rejects_all_mutations() {
        let c = CancellationGuard::never();
        let p: SharedProgress = std::sync::Arc::new(subbake_core::NoopProgress);
        for action in [ModelAction::Install, ModelAction::Uninstall] {
            let e = manage_at(Path::new("."), true, action, "qwen3-asr-0.6b", &c, &p)
                .expect_err("read only");
            assert!(e.to_string().contains("read-only"));
        }
    }
}
