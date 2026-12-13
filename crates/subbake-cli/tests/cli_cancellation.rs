#![cfg(target_os = "linux")]

use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::process::Stdio;
use std::time::{Duration, Instant};

#[test]
fn termination_signal_cancels_cli_and_terminates_worker_process_group() {
    let temporary = tempfile::Builder::new()
        .prefix("subbake-cli-cancel-")
        .tempdir()
        .expect("create temporary CLI root");
    let root = temporary.path().to_path_buf();
    let worker = root.join("worker-cli");
    let child_pid_path = root.join("worker.pid");
    let script = format!(
        r#"#!/bin/sh
echo $$ > "{}"
trap 'exit 143' TERM
exec sleep 30
"#,
        child_pid_path.display()
    );
    std::fs::write(&worker, script).expect("write fake worker");
    std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o755))
        .expect("chmod fake worker");
    let audio = root.join("audio.wav");
    std::fs::write(&audio, b"fake wav").expect("write audio");
    std::fs::create_dir(root.join("Qwen3-ASR-0.6B")).expect("model");
    std::fs::write(root.join("Qwen3-ASR-0.6B/config.json"), b"fake model").expect("write model");

    // libtest itself ignores SIGINT, so exercise the same cancellation bridge
    // through SIGTERM in this isolated process. Normal CLI launches register
    // both SIGINT (Ctrl+C) and SIGTERM.
    let mut command = {
        let mut command = Command::new("env");
        command.args(["--default-signal=INT,TERM", env!("CARGO_BIN_EXE_sbake")]);
        command
    };
    let mut sbake = command
        .env("SUBBAKE_ASR_PYTHON", &worker)
        .env("SUBBAKE_MODELS", &root)
        .args([
            "transcribe",
            audio.to_str().expect("audio path"),
            "--runtime-dir",
            root.to_str().expect("runtime path"),
            "--output",
            root.join("result.srt").to_str().expect("output path"),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start sbake");

    let ready_deadline = Instant::now() + Duration::from_secs(5);
    while !child_pid_path.exists() {
        if let Some(status) = sbake.try_wait().expect("poll sbake") {
            let mut stderr = String::new();
            if let Some(mut stream) = sbake.stderr.take() {
                let _ = stream.read_to_string(&mut stderr);
            }
            panic!("sbake exited before worker started: {status}; stderr: {stderr}");
        }
        assert!(
            Instant::now() < ready_deadline,
            "worker child did not start"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let worker_pid = std::fs::read_to_string(&child_pid_path)
        .expect("read worker pid")
        .trim()
        .to_owned();
    let signal = Command::new("kill")
        .args(["-TERM", &sbake.id().to_string()])
        .status()
        .expect("send SIGTERM to sbake");
    assert!(signal.success(), "failed to signal sbake: {signal}");

    let exit_deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = sbake.try_wait().expect("poll cancelled sbake") {
            break status;
        }
        if Instant::now() >= exit_deadline {
            let _ = sbake.kill();
            let _ = sbake.wait();
            panic!("cancelled sbake did not finish");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(status.code(), Some(130));

    let worker_alive = Command::new("kill")
        .args(["-0", &worker_pid])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("probe worker child")
        .success();
    assert!(
        !worker_alive,
        "worker child {worker_pid} survived cancellation"
    );
}
