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
pub fn directory() -> PathBuf {
    std::env::var_os("SUBBAKE_MODELS")
        .map(PathBuf::from)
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
    let models: std::collections::BTreeMap<String, serde_json::Value> =
        serde_json::from_str(MANIFEST)
            .map_err(|_| AdapterError::invalid_input("Invalid model manifest"))?;
    let base = directory();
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
        .arg(&base)
        .arg(python())
        .arg(MANIFEST);
        let output =
            ProcessSupervisor::run_with_stdout_lines(&mut cmd, c, "model management", |line| {
                if let Some((done, total)) = line.split_once(' ')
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
            return Err(AdapterError::invalid_input(format!(
                "{action:?} failed. Check uv, disk space, network and model integrity. Only managed models can be removed."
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
                managed: path.join(".subbake-model").is_file(),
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
