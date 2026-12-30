#[test]
fn cli_exposes_redesigned_commands() {
    let names = subbake_cli::command_names();

    #[cfg(feature = "agent")]
    {
        assert!(names.contains(&"agent"));
        assert!(names.contains(&"tui"));
        assert!(names.contains(&"resume"));
    }
    #[cfg(not(feature = "agent"))]
    {
        assert!(!names.contains(&"agent"));
        assert!(!names.contains(&"tui"));
        assert!(!names.contains(&"resume"));
    }
    assert!(names.contains(&"translate"));
    assert!(names.contains(&"edit"));
    assert!(names.contains(&"batch"));
    assert!(names.contains(&"pipeline"));
    assert!(names.contains(&"provider"));
    assert!(names.contains(&"runtime"));
    assert!(names.contains(&"models"));
    assert!(names.contains(&"qa"));
    assert!(names.contains(&"align"));
    assert!(names.contains(&"project"));
    assert!(names.contains(&"memory"));
    assert!(names.contains(&"evaluate"));
    assert!(names.contains(&"overnight"));
    assert!(names.contains(&"help"));
}

#[test]
fn help_is_available_without_required_operands() {
    for args in [
        vec!["translate", "--help"],
        vec!["edit", "--help"],
        vec!["transcribe", "--help"],
        vec!["runtime", "clean", "--help"],
        vec!["provider", "check", "--help"],
        vec!["qa", "--help"],
        vec!["project", "--help"],
        vec!["memory", "--help"],
    ] {
        subbake_cli::run(args.into_iter().map(str::to_owned).collect())
            .expect("help should not execute or require operands");
    }
}

#[test]
fn project_command_writes_a_versioned_manifest() {
    let root = temp_root("project-report");
    std::fs::create_dir_all(&root).expect("create root");
    std::fs::write(
        root.join("episode.srt"),
        "1\n00:00:00,000 --> 00:00:02,000\nHello\n",
    )
    .expect("write source");
    let report_path = root.join("report.json");

    subbake_cli::run(vec![
        "project".to_owned(),
        root.to_string_lossy().into_owned(),
        "--output".to_owned(),
        report_path.to_string_lossy().into_owned(),
    ])
    .expect("inspect project");

    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&report_path).expect("read project report"))
            .expect("parse project report");
    assert_eq!(report["version"], 1);
    assert_eq!(report["summary"]["pending"], 1);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn edit_dry_run_validates_and_preserves_the_target() {
    let root = temp_root("edit-dry-run");
    std::fs::create_dir_all(&root).expect("create root");
    let target = root.join("clip.translated.txt");
    std::fs::write(&target, "hello\n").expect("write target");
    let config = root.join("config.toml");
    std::fs::write(&config, "version = 4\n").expect("write config");

    subbake_cli::run(vec![
        "edit".to_owned(),
        target.to_string_lossy().into_owned(),
        "--instruction".to_owned(),
        "make it uppercase".to_owned(),
        "--dry-run".to_owned(),
        "--config".to_owned(),
        config.to_string_lossy().into_owned(),
    ])
    .expect("edit preview");

    assert_eq!(
        std::fs::read_to_string(&target).expect("read target"),
        "hello\n"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn pipeline_media_input_attempts_transcription() {
    let config = empty_config("pipeline");
    let error = subbake_cli::run(vec![
        "pipeline".to_owned(),
        "movie.mp4".to_owned(),
        "--config".to_owned(),
        config.to_string_lossy().into_owned(),
    ])
    .expect_err("media pipeline should attempt transcription");
    let _ = std::fs::remove_file(config);

    let msg = error.to_string();
    // The old stub said "pending migration"; now it tries real transcription.
    assert!(
        !msg.contains("pending migration"),
        "should no longer be a stub: {msg}"
    );
}

#[test]
fn transcribe_media_attempts_transcription() {
    let error = subbake_cli::run(vec!["transcribe".to_owned(), "movie.mp4".to_owned()])
        .expect_err("transcribe should try real backend");

    let msg = error.to_string();
    assert!(
        !msg.contains("pending migration"),
        "should no longer be a stub: {msg}"
    );
}

#[test]
fn translate_preserves_existing_output_without_overwrite() {
    let root = temp_root("translate-overwrite");
    std::fs::create_dir_all(&root).expect("create root");
    let input = root.join("clip.txt");
    let output = root.join("translated.txt");
    let config = root.join("config.toml");
    std::fs::write(&input, "hello\n").expect("write input");
    std::fs::write(&output, "keep me\n").expect("write existing output");
    std::fs::write(&config, "version = 4\n").expect("write config");

    let error = subbake_cli::run(vec![
        "translate".to_owned(),
        input.to_string_lossy().into_owned(),
        "--output".to_owned(),
        output.to_string_lossy().into_owned(),
        "--config".to_owned(),
        config.to_string_lossy().into_owned(),
    ])
    .expect_err("existing output must require --overwrite");

    assert!(error.to_string().contains("overwrite is false"));
    assert_eq!(
        std::fs::read_to_string(&output).expect("read preserved output"),
        "keep me\n"
    );

    subbake_cli::run(vec![
        "translate".to_owned(),
        input.to_string_lossy().into_owned(),
        "--output".to_owned(),
        output.to_string_lossy().into_owned(),
        "--config".to_owned(),
        config.to_string_lossy().into_owned(),
        "--overwrite".to_owned(),
    ])
    .expect("explicit overwrite should succeed");
    assert_eq!(
        std::fs::read_to_string(&output).expect("read translated output"),
        "[MOCK-ZH-HANS] hello\n"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn transcribe_preserves_existing_output_without_overwrite() {
    let root = temp_root("transcribe-overwrite");
    std::fs::create_dir_all(&root).expect("create root");
    let media = root.join("movie.mp4");
    let sidecar = root.join("source.srt");
    let output = root.join("movie.srt");
    std::fs::write(&sidecar, "1\n00:00:00,000 --> 00:00:01,000\nHello\n").expect("write sidecar");
    std::fs::write(&output, "keep me\n").expect("write existing output");

    let error = subbake_cli::run(vec![
        "transcribe".to_owned(),
        media.to_string_lossy().into_owned(),
        "--sidecar".to_owned(),
        sidecar.to_string_lossy().into_owned(),
        "--output".to_owned(),
        output.to_string_lossy().into_owned(),
    ])
    .expect_err("existing transcription must require --overwrite");

    assert!(error.to_string().contains("overwrite is false"));
    assert_eq!(
        std::fs::read_to_string(&output).expect("read preserved output"),
        "keep me\n"
    );

    subbake_cli::run(vec![
        "transcribe".to_owned(),
        media.to_string_lossy().into_owned(),
        "--sidecar".to_owned(),
        sidecar.to_string_lossy().into_owned(),
        "--output".to_owned(),
        output.to_string_lossy().into_owned(),
        "--overwrite".to_owned(),
    ])
    .expect("explicit transcription overwrite should succeed");
    assert!(
        std::fs::read_to_string(&output)
            .expect("read transcription")
            .contains("Hello")
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn provider_check_uses_mock_backend() {
    let config = empty_config("provider");
    subbake_cli::run(vec![
        "provider".to_owned(),
        "check".to_owned(),
        "--config".to_owned(),
        config.to_string_lossy().into_owned(),
    ])
    .expect("mock provider should check");
    let _ = std::fs::remove_file(config);
}

#[cfg(feature = "agent")]
#[test]
fn agent_rejects_unknown_subcommand() {
    let error = subbake_cli::run(vec!["agent".to_owned(), "bogus".to_owned()])
        .expect_err("unknown agent command should fail");

    assert!(error.to_string().contains("start the agent"));
}

#[cfg(not(feature = "agent"))]
#[test]
fn cli_only_build_shows_help_without_a_command() {
    subbake_cli::run(Vec::new()).expect("CLI-only build should show help");
}

#[cfg(not(feature = "agent"))]
#[test]
fn cli_only_build_rejects_agent_commands() {
    for command in ["agent", "resume"] {
        let error = subbake_cli::run(vec![command.to_owned()])
            .expect_err("Agent commands should not exist in a CLI-only build");
        assert!(error.to_string().contains("unknown command"));
    }
}

#[test]
fn runtime_clean_requires_confirmation() {
    let error = subbake_cli::run(vec![
        "runtime".to_owned(),
        "clean".to_owned(),
        "clip.srt".to_owned(),
    ])
    .expect_err("runtime clean should require confirmation");

    assert!(error.to_string().contains("--yes"));
}

#[test]
fn models_status_is_available_without_installation() {
    subbake_cli::run(vec!["models".to_owned(), "status".to_owned()])
        .expect("models status should not require installed backend");
}
fn empty_config(label: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "subbake-cli-shape-{}-{label}.toml",
        std::process::id()
    ));
    std::fs::write(&path, "version = 4\n").expect("write empty config");
    path
}

fn temp_root(label: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("subbake-cli-shape-{}-{label}", std::process::id()))
}

#[test]
fn scripted_qa_keeps_stdout_machine_readable_without_a_terminal() {
    let dir = tempfile::tempdir().expect("fixture");
    std::fs::write(
        dir.path().join("cue.srt"),
        "1\n00:00:00,000 --> 00:00:03,000\nHello\n",
    )
    .expect("subtitle");
    let run = std::process::Command::new(env!("CARGO_BIN_EXE_sbake"))
        .current_dir(dir.path())
        .args(["qa", "cue.srt", "--json"])
        .output()
        .expect("run CLI");
    assert!(run.status.success(), "{:?}", run);
    assert!(!run.stdout.contains(&0x1b));
    let _: serde_json::Value = serde_json::from_slice(&run.stdout).expect("one JSON result");
}

#[cfg(feature = "agent")]
#[test]
fn studio_does_not_take_over_pipes_or_json() {
    let dir = tempfile::tempdir().expect("temp");
    for args in [
        vec!["tui"],
        vec!["translate", "cue.srt", "--tui"],
        vec!["batch", ".", "--tui", "--json"],
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_sbake"))
            .env("XDG_CONFIG_HOME", dir.path())
            .current_dir(dir.path())
            .args(&args)
            .output()
            .expect("CLI");
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.windows(8).any(|w| w == b"\x1b[?1049h"));
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(
            message.contains(if args.contains(&"--json") {
                "--json"
            } else {
                "interactive terminal"
            }),
            "{message}"
        );
    }
}

#[test]
fn align_json_and_no_overwrite() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("sample.srt");
    let output = dir.path().join("sample.aligned.srt");
    let original = "1\n00:00:01,000 --> 00:00:02,000\nHello.\n";
    std::fs::write(&source, original).expect("fixture");
    let run = |opts: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_sbake"))
            .arg("align")
            .arg(&source)
            .args(["--offset", "-250ms", "--json"])
            .args(opts)
            .output()
            .expect("run")
    };
    let result = run(&["--dry-run"]);
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).expect("preview");
    assert_eq!(json["decisions"][0]["start_ms"], 750);
    assert!(!output.exists());
    assert!(run(&[]).status.success());
    assert!(output.exists());
    assert!(!run(&[]).status.success());
    assert_eq!(std::fs::read_to_string(source).expect("read"), original);
}
