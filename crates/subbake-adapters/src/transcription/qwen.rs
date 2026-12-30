use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Stdio},
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};
const WORKER: &str = include_str!("worker.py");
static SESSION: Mutex<Option<Worker>> = Mutex::new(None);
pub(super) struct Worker {
    child: Child,
    rx: mpsc::Receiver<String>,
    key: String,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Worker {
    pub(super) fn start(binary: &Path, key: String) -> AdapterResult<Self> {
        let mut child = Command::new(binary)
            .args(["-I", "-u", "-c", WORKER])
            .env("HF_HUB_OFFLINE", "1")
            .env("TRANSFORMERS_OFFLINE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let pipe = child
            .stdout
            .take()
            .ok_or_else(|| AdapterError::invalid_input("Missing worker stdout"))?;
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, rx, key })
    }
    pub(super) fn call(
        &mut self,
        req: serde_json::Value,
        c: &CancellationGuard,
    ) -> AdapterResult<RecognitionResult> {
        let start = Instant::now();
        writeln!(
            self.child
                .stdin
                .as_mut()
                .ok_or_else(|| AdapterError::invalid_input("Missing ASR input"))?,
            "{req}"
        )?;
        loop {
            c.check()?;
            match self.rx.recv_timeout(Duration::from_millis(75)) {
                Ok(line) => {
                    let mut data: serde_json::Value = serde_json::from_str(&line)
                        .map_err(|_| AdapterError::invalid_input("Invalid ASR response"))?;
                    if data["version"] != 1 {
                        return Err(AdapterError::invalid_input("Unsupported ASR protocol"));
                    }
                    if let Some(e) = data["error"].as_str() {
                        return Err(AdapterError::invalid_input(format!(
                            "Qwen ASR failed ({e}). Check the device or retry with approximate timing."
                        )));
                    }
                    return serde_json::from_value(data["result"].take())
                        .map_err(|_| AdapterError::invalid_input("Invalid ASR result"));
                }
                Err(mpsc::RecvTimeoutError::Timeout)
                    if start.elapsed() < Duration::from_secs(900) =>
                {
                    continue;
                }
                _ => {
                    return Err(AdapterError::invalid_input(
                        "Qwen ASR worker stopped or timed out. Check the local Python environment.",
                    ));
                }
            }
        }
    }
}
pub(super) struct Qwen<'a> {
    pub chunk: TranscriptionChunk,
    pub binary: &'a Path,
    pub model: &'a Path,
    pub settings: &'a TranscriptionSettings,
}
impl TranscriberBackend for Qwen<'_> {
    type Error = AdapterError;
    fn transcribe_cancellable(
        &self,
        audio: &Path,
        language: &SpokenLanguage,
        c: &CancellationGuard,
    ) -> AdapterResult<RecognitionResult> {
        let aligner = aligner(self.model, self.settings);
        let mut req = serde_json::json!({"op":"recognize","version":1,"model":self.model,"device":self.settings.device,"aligner":aligner,"python":self.binary});
        let key = req.to_string();
        req["core_ms"] = serde_json::json!([
            self.chunk.core_start_ms - self.chunk.input_start_ms,
            self.chunk.core_end_ms - self.chunk.input_start_ms
        ]);
        req["audio"] = serde_json::json!(audio);
        req["language"] = serde_json::json!(language.recognition_code());
        let mut slot = loop {
            c.check()?;
            match SESSION.try_lock() {
                Ok(lock) => break lock,
                Err(std::sync::TryLockError::WouldBlock) => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                Err(_) => return Err(AdapterError::invalid_input("ASR session unavailable")),
            }
        };
        if slot.as_ref().is_none_or(|w| w.key != key) {
            *slot = None;
            *slot = Some(Worker::start(self.binary, key)?);
        }
        let result = slot
            .as_mut()
            .ok_or_else(|| AdapterError::invalid_input("No worker"))?
            .call(req, c);
        if result.is_err() {
            *slot = None
        }
        result
    }
}
pub(super) fn aligner(model: &Path, s: &TranscriptionSettings) -> Option<PathBuf> {
    let path = model.parent()?.join("Qwen3-ForcedAligner-0.6B");
    (!s.approximate && path.join("config.json").is_file()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn worker_reuses_process_and_rejects_bad_protocol() -> AdapterResult<()> {
        let tmp = tempfile::tempdir()?;
        let binary = tmp.path().join("worker");
        fs::write(
            &binary,
            r#"#!/bin/sh
read -r first
echo '{"version":1,"result":{"language":"en","segments":[]}}'
read -r second
echo '{"version":1,"result":{"language":"ja","segments":[]}}'
read -r third
echo '{"version":2,"result":{}}'
"#,
        )?;
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700))?;
        let c = CancellationGuard::never();
        let mut worker = Worker::start(&binary, String::new())?;
        for language in ["en", "ja"] {
            assert_eq!(
                worker.call(serde_json::json!({"version":1}), &c)?.language,
                language
            );
        }
        assert!(worker.call(serde_json::json!({"version":1}), &c).is_err());
        Ok(())
    }
}
