use std::fs;
use subbake_app::{
    CancellationToken, QualityGate, TaskContext,
    configuration::{
        self, BackendEdit, Preferences, ProfileEdit, ResolveRequest, ResolvedSettings,
        SettingsEdit, TranslationMode,
    },
    inspection::{check_quality, inspect_subtitle},
    translation::{RuntimeReusePolicy, TranslationRequest, translate},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn profile_edit_round_trips_without_erasing_unknown_to_the_form_fields() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("nested/config.toml");
    fs::create_dir_all(path.parent().expect("parent"))?;
    fs::write(
        &path,
        r#"version = 4
[backends.local]
id = "mock"
model = "before" # keep this
api_key = "hidden-value"
timeout_seconds = 50
"#,
    )?;
    configuration::save(
        &path,
        SettingsEdit::Backend(BackendEdit {
            name: "local".into(),
            id: "mock".into(),
            model: "after".into(),
            api_format: None,
            api_key_env: Some("LOCAL_API_KEY".into()),
            base_url: None,
            endpoint_url: None,
        }),
    )?;
    configuration::save(
        &path,
        SettingsEdit::Profile(ProfileEdit {
            name: "studio".into(),
            translator: Some("local".into()),
            reviewer: Some("local".into()),
            make_default: true,
        }),
    )?;
    let mut prefs = Preferences {
        profile: Some("studio".into()),
        source: "Auto".into(),
        target: "English".into(),
        mode: TranslationMode::Economy,
        concurrency: 3,
        cache: false,
        resume: false,
    };
    configuration::save(&path, SettingsEdit::Preferences(prefs.clone()))?;
    let resolved = configuration::resolve(ResolveRequest {
        explicit_path: Some(path.clone()),
        ..Default::default()
    })?;
    assert_eq!(resolved.profile.as_deref(), Some("studio"));
    assert_eq!(resolved.settings.backend.model, "after");
    assert_eq!(resolved.settings.backend.timeout_seconds, 50.);
    assert_eq!(
        resolved.settings.backend.api_key.as_deref(),
        Some("hidden-value")
    );
    assert_eq!(
        resolved.settings.reviewer_backend.expect("reviewer").model,
        "after"
    );
    let t = resolved.settings.translation;
    assert_eq!(
        (
            t.target_language.as_str(),
            t.mode,
            t.translation_concurrency
        ),
        ("en", TranslationMode::Economy, 3)
    );
    assert!(!t.use_cache && !t.resume);
    let saved = fs::read_to_string(&path)?;
    assert!(saved.contains("# keep this"));
    prefs.concurrency = 0;
    assert!(configuration::save(&path, SettingsEdit::Preferences(prefs)).is_err());
    assert_eq!(saved, fs::read_to_string(&path)?);
    Ok(())
}

#[test]
fn invalid_profile_does_not_create_a_partial_file() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    assert!(
        configuration::save(
            &path,
            SettingsEdit::Profile(ProfileEdit {
                name: "unknown".into(),
                translator: Some("missing".into()),
                reviewer: None,
                make_default: true
            })
        )
        .is_err()
    );
    assert!(!path.exists());
    Ok(())
}

#[test]
fn comparison_uses_pipeline_segments_before_bilingual_rendering() -> TestResult {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("demo.ass");
    fs::write(
        &input,
        "[Script Info]\nPlayResY: 1040\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,sans-serif,71\n\n[Events]\nFormat: Start, End, Style, Text\nDialogue: 0:00:00.00,0:00:01.00,Default,{\\i1}hello{\\i0}\n",
    )?;
    let mut settings = ResolvedSettings::default();
    settings.output.bilingual = true;
    let request = TranslationRequest {
        input_path: input.clone(),
        output_path: None,
        overwrite: false,
        output_language_tag: None,
        runtime_reuse: RuntimeReusePolicy::Configured,
        settings,
    };
    let task = TaskContext::default();
    let result = translate(request.clone(), QualityGate::Never, &task)?;
    let output = result.outcome.output_path.expect("saved");
    let rendered = fs::read_to_string(&output)?;
    assert!(rendered.contains("PlayResY: 1040") && rendered.contains("\\N"));
    let pair = result.comparison.expect("comparison");
    assert_eq!(pair.source, inspect_subtitle(&input)?.document.segments);
    assert_eq!(pair.source[0].id, pair.translated[0].id);
    assert!(!pair.translated[0].text.contains("\\N"));
    assert!(pair.translated[0].text.contains("[MOCK-ZH-HANS]"));
    assert!(translate(request.clone(), QualityGate::Never, &task).is_err());
    let token = CancellationToken::default();
    let cancelled = TaskContext {
        cancellation: token.guard(),
        ..TaskContext::default()
    };
    token.cancel();
    let mut overwrite = request;
    overwrite.overwrite = true;
    assert!(
        translate(overwrite, QualityGate::Never, &cancelled)
            .is_err_and(|error| error.is_cancelled())
    );
    assert_eq!(fs::read_to_string(&output)?, rendered);
    Ok(())
}

#[test]
fn offline_inspection_returns_findings_even_when_threshold_fails() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("demo.srt");
    fs::write(&path, include_str!("../../../sample.srt"))?;
    let (report, failed) = check_quality(&path, QualityGate::Warning)?;
    assert!(failed);
    assert_eq!(report.segments, 5);
    assert_eq!(inspect_subtitle(&path)?.quality, report);
    Ok(())
}

#[test]
fn invalid_service_url_does_not_leak_credentials_or_change_config() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    let change = SettingsEdit::Backend(BackendEdit {
        name: "provider".into(),
        id: "local".into(),
        model: "demo".into(),
        api_format: Some(configuration::ApiFormat::OpenaiChat),
        base_url: Some("https://example.org/v1?api_key=secret-canary".into()),
        endpoint_url: None,
        api_key_env: None,
    });
    let error = configuration::save(&path, change).expect_err("URL with credentials");
    assert!(!error.to_string().contains("secret-canary"));
    assert!(!path.exists());
    Ok(())
}

#[test]
fn failed_quality_gate_keeps_previously_saved_subtitles() -> TestResult {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("sample.srt");
    let output = dir.path().join("saved.srt");
    fs::write(&input, include_str!("../../../sample.srt"))?;
    fs::write(&output, "keep me")?;
    let mut settings = ResolvedSettings::default();
    settings.storage.runtime_dir = Some(dir.path().join("runtime"));
    let request = TranslationRequest {
        input_path: input,
        output_path: Some(output.clone()),
        overwrite: true,
        output_language_tag: None,
        runtime_reuse: RuntimeReusePolicy::Configured,
        settings,
    };
    let result = translate(request, QualityGate::Warning, &TaskContext::default());
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(output)?, "keep me");
    Ok(())
}

#[test]
fn migration_backs_up_v3_and_preserves_profiles() {
    let tmp = tempfile::tempdir().expect("temp");
    let p = tmp.path().join("custom.toml");
    let data = "# keep\nversion = 3\ndefault_profile='show'\n[defaults.storage]\nwhisper_binary_path='old'\n[profiles.show.transcription]\nlanguage='en'\nmodel='base'\n[profiles.show.output]\nbilingual=true\n";
    std::fs::write(&p, data).expect("write");
    let backup = subbake_app::configuration::migrate_v3(&p).expect("migrate");
    assert_eq!(std::fs::read_to_string(backup).expect("backup"), data);
    let content = std::fs::read_to_string(&p).expect("read");
    assert!(content.contains("# keep") && !content.contains("old") && !content.contains("base"));
    let c = subbake_app::configuration::load(&p).expect("v4");
    let (settings, _) = c
        .resolve(Some("show"), Default::default())
        .expect("profile");
    assert!(settings.output.bilingual);
    assert_eq!(settings.transcription.language, "en");
    assert!(subbake_app::configuration::migrate_v3(&p).is_err());
}
