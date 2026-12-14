use std::fs;
use subbake_app::{
    TaskContext,
    configuration::{self, ApiFormat, BackendConfig, ConfigFile, ProviderEdit, SettingsEdit},
};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

#[test]
fn providers_and_decision_model_share_one_document() -> Result {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    fs::write(&path, "version=4\n[desktop]\ndark=true # keep\n")?;
    for name in ["translator", "assistant"] {
        let config = BackendConfig::new("mock", name);
        configuration::save(
            &path,
            SettingsEdit::Provider(Box::new(ProviderEdit {
                name: name.into(),
                config,
                replace_key: false,
                use_for_translation: name == "translator",
            })),
        )?;
    }
    let file = configuration::save(&path, SettingsEdit::Agent(Some("assistant".into()), true))?;
    let (resolved, _) = file.resolve(None, Default::default())?;
    assert_eq!(resolved.backend.model, "translator");
    assert_eq!(resolved.decision_config().model, "assistant");
    assert!(resolved.decision_config().disable_thinking);
    assert!(!resolved.backend_config().disable_thinking);
    let content = fs::read_to_string(&path)?;
    assert!(content.contains("dark=true # keep"));
    assert!(
        configuration::save(&path, SettingsEdit::Agent(Some("missing".into()), false)).is_err()
    );
    assert_eq!(fs::read_to_string(path)?, content);
    Ok(())
}

#[test]
fn desktop_table_is_not_interpreted_as_cli_overrides() -> Result {
    let file = ConfigFile::parse("version=4\n[desktop]\nshell=42\nmodel='ignored'")?;
    assert_eq!(file.resolve(None, Default::default())?.0.backend.id, "mock");
    Ok(())
}

#[test]
fn absent_credentials_fail_before_http() -> Result {
    let mut config = BackendConfig::new("custom", "test");
    config.api_format = Some(ApiFormat::OpenaiChat);
    config.api_key_env = Some("SUBBAKE_TEST_ABSENT_VARIABLE_5C276".into());
    config.base_url = Some("https://example.invalid".into());
    for generate in [
        configuration::ProbeKind::ListModels,
        configuration::ProbeKind::Generate,
    ] {
        let error = configuration::probe(config.clone(), generate, &TaskContext::default())
            .expect_err("missing key");
        assert!(
            error
                .to_string()
                .contains("SUBBAKE_TEST_ABSENT_VARIABLE_5C276 is not set")
        );
    }
    Ok(())
}

#[test]
#[ignore = "Requires an isolated Secret Service session"]
fn private_keyring_round_trip() -> Result {
    assert_eq!(std::env::var("SUBBAKE_TEST_ISOLATED")?, "1");
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    let mut config = BackendConfig::new("deepseek", "deepseek-flash");
    config.base_url = Some("https://example.invalid".into());
    config.api_format = Some(ApiFormat::OpenaiChat);
    config.api_key = Some("studio-synthetic-secret".into());
    configuration::save(
        &path,
        SettingsEdit::Provider(Box::new(ProviderEdit {
            name: "test".into(),
            config,
            replace_key: true,
            use_for_translation: true,
        })),
    )?;
    let content = fs::read_to_string(&path)?;
    assert!(content.contains("secret-service:") && !content.contains("studio-synthetic-secret"));
    let loaded = ConfigFile::load(&path)?
        .resolve(None, Default::default())?
        .0
        .backend_config();
    assert_eq!(loaded.require_key()?, "studio-synthetic-secret");
    Ok(())
}
