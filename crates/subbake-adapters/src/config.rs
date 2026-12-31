use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AdapterError, AdapterResult, ConfigError};
use crate::fs::write_file_atomically;
use crate::platform::PlatformPaths;
use crate::settings::{BackendOverrides, ResolvedSettings, SettingsOverrides};

pub const CONFIG_VERSION: u64 = 4;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFile {
    pub version: u64,
    // Kept opaque so CLI and agent never interpret shell or window preferences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<toml::Table>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tui: Option<toml::Table>,
    #[serde(default)]
    pub default_profile: Option<String>,
    #[serde(default)]
    pub defaults: SettingsOverrides,
    #[serde(default)]
    pub backends: HashMap<String, BackendOverrides>,
    #[serde(default)]
    pub profiles: HashMap<String, SettingsOverrides>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ResolveRequest {
    pub explicit_path: Option<PathBuf>,
    pub pinned_path: Option<PathBuf>,
    pub profile: Option<String>,
    pub cli_overrides: SettingsOverrides,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedConfiguration {
    pub settings: ResolvedSettings,
    pub config_path: Option<PathBuf>,
    pub profile: Option<String>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ConfigurationResolver;

impl ConfigFile {
    pub fn load(path: &Path) -> AdapterResult<Self> {
        let content = fs::read_to_string(path).map_err(|source| {
            AdapterError::external_io("read configuration", Some(path.to_path_buf()), source)
        })?;
        Self::parse(&content).map_err(|source| AdapterError::ConfigurationFile {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn parse(content: &str) -> Result<Self, ConfigError> {
        let config: Self =
            toml::from_str(content).map_err(|error| ConfigError::invalid(error.to_string()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.version != CONFIG_VERSION {
            return Err(ConfigError::invalid(format!(
                "unsupported configuration version `{}`; expected `{CONFIG_VERSION}`",
                self.version
            )));
        }
        for name in self.profiles.keys() {
            validate_profile_name(name)?;
        }
        for name in self.backends.keys() {
            validate_profile_name(name)?;
        }
        if let Some(name) = self.default_profile.as_deref()
            && !self.profiles.contains_key(name)
        {
            return Err(ConfigError::invalid(format!(
                "default profile `{name}` is not defined"
            )));
        }
        for (profile, settings) in &self.profiles {
            for (role, reference) in [
                ("translator", settings.translator.as_deref()),
                ("reviewer", settings.reviewer.as_deref()),
            ] {
                if let Some(reference) = reference
                    && !self.backends.contains_key(reference)
                {
                    return Err(ConfigError::invalid(format!(
                        "profile `{profile}` {role} references unknown backend `{reference}`"
                    )));
                }
            }
        }
        Ok(())
    }

    pub fn selected_profile<'a>(
        &'a self,
        requested: Option<&'a str>,
    ) -> Result<Option<&'a str>, ConfigError> {
        let selected = requested.or(self.default_profile.as_deref());
        if let Some(name) = selected
            && !self.profiles.contains_key(name)
        {
            return Err(ConfigError::invalid(format!(
                "profile `{name}` is not defined"
            )));
        }
        Ok(selected)
    }

    pub fn resolve(
        &self,
        requested_profile: Option<&str>,
        cli_overrides: SettingsOverrides,
    ) -> Result<(ResolvedSettings, Option<String>), ConfigError> {
        let selected = self.selected_profile(requested_profile)?;
        let mut overrides = self.defaults.clone();
        if let Some(name) = selected {
            let profile = self
                .profiles
                .get(name)
                .ok_or_else(|| ConfigError::invalid(format!("profile `{name}` is not defined")))?;
            overrides.merge(profile.clone());
        }
        overrides.merge(cli_overrides);
        if let Some(name) = overrides.translator.as_deref() {
            let mut backend = self.backends.get(name).cloned().ok_or_else(|| {
                ConfigError::invalid(format!("unknown translator backend `{name}`"))
            })?;
            if backend.id.is_none() {
                backend.id = Some(name.to_owned());
            }
            backend.merge(overrides.backend);
            overrides.backend = backend;
        }
        if let Some(name) = overrides.reviewer.as_deref() {
            let mut backend = self.backends.get(name).cloned().ok_or_else(|| {
                ConfigError::invalid(format!("unknown reviewer backend `{name}`"))
            })?;
            if backend.id.is_none() {
                backend.id = Some(name.to_owned());
            }
            if let Some(role_overrides) = overrides.reviewer_backend.take() {
                backend.merge(role_overrides);
            }
            overrides.reviewer_backend = Some(backend);
        }
        let decision = overrides
            .agent
            .backend
            .as_ref()
            .map(|name| {
                let backend = self.backends.get(name).ok_or_else(|| {
                    ConfigError::invalid(format!("unknown agent backend `{name}`"))
                })?;
                let mut settings = ResolvedSettings::default().backend;
                crate::settings::apply_backend_overrides(&mut settings, backend.clone());
                crate::settings::backend_config(&settings)
                    .validate()
                    .map_err(|e| ConfigError::invalid(e.to_string()))?;
                Ok::<_, ConfigError>(settings)
            })
            .transpose()?;
        let mut settings = ResolvedSettings::default()
            .with_overrides(overrides)
            .map_err(|error| ConfigError::invalid(error.to_string()))?;
        settings.agent.decision = decision;
        Ok((settings, selected.map(str::to_owned)))
    }
}

impl ConfigurationResolver {
    pub fn resolve(&self, request: ResolveRequest) -> AdapterResult<ResolvedConfiguration> {
        let requested_path = request.pinned_path.or(request.explicit_path);
        let path = requested_path.clone().or_else(discover_config_path);
        let Some(path) = path else {
            if let Some(profile) = request.profile {
                return Err(ConfigError::invalid(format!(
                    "profile `{profile}` requires a configuration file"
                ))
                .into());
            }
            return Ok(ResolvedConfiguration {
                settings: ResolvedSettings::default().with_overrides(request.cli_overrides)?,
                config_path: None,
                profile: None,
            });
        };

        if !path.exists() {
            if requested_path.is_some() {
                return Err(AdapterError::ConfigurationFile {
                    path,
                    source: ConfigError::invalid("configuration file does not exist"),
                });
            }
            return Ok(ResolvedConfiguration {
                settings: ResolvedSettings::default().with_overrides(request.cli_overrides)?,
                config_path: None,
                profile: None,
            });
        }

        let config = ConfigFile::load(&path)?;
        let (settings, profile) = config
            .resolve(request.profile.as_deref(), request.cli_overrides)
            .map_err(|source| AdapterError::ConfigurationFile {
                path: path.clone(),
                source,
            })?;
        Ok(ResolvedConfiguration {
            settings,
            config_path: Some(path),
            profile,
        })
    }
}

pub fn discover_config_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = PlatformPaths::config_dir() {
        candidates.push(path.join("subbake/config.toml"));
    }
    candidates.push(PathBuf::from("subbake.toml"));
    candidates.push(PathBuf::from(".subbake.toml"));
    // A window-preferences-only file must not shadow an existing project config.
    let mut files = candidates.into_iter().filter(|path| path.exists());
    let first = files.next()?;
    if first.is_absolute()
        && let Some(local) = files.next()
        && let Ok(c) = ConfigFile::load(&first)
        && (c.desktop.is_some() || c.tui.is_some())
        && c.backends.is_empty()
        && c.profiles.is_empty()
        && c.defaults == SettingsOverrides::default()
    {
        return Some(local);
    }
    Some(first)
}

pub fn append_profile_snapshot(
    path: &Path,
    name: &str,
    settings: &ResolvedSettings,
) -> AdapterResult<()> {
    validate_profile_name(name)?;
    let config = ConfigFile::load(path)?;
    if config.profiles.contains_key(name) {
        return Err(ConfigError::DuplicateProfile {
            name: name.to_owned(),
        }
        .into());
    }

    let mut snapshot = SettingsOverrides::from_resolved(settings);
    snapshot.backend.api_key = None;
    snapshot.backend.auth_header = None;
    if let Some(reviewer) = &mut snapshot.reviewer_backend {
        reviewer.api_key = None;
        reviewer.auth_header = None;
    }

    #[derive(Serialize)]
    struct ProfileAppend {
        profiles: BTreeMap<String, SettingsOverrides>,
    }

    let mut profiles = BTreeMap::new();
    profiles.insert(name.to_owned(), snapshot);
    let rendered = toml::to_string(&ProfileAppend { profiles })
        .map_err(|error| ConfigError::invalid(error.to_string()))?;

    let mut content = fs::read_to_string(path).map_err(|source| {
        AdapterError::external_io("read configuration", Some(path.to_path_buf()), source)
    })?;
    if !content.ends_with('\n') {
        content.push('\n');
    }
    content.push('\n');
    content.push_str(&rendered);

    write_file_atomically(path, content.as_bytes())
}

fn validate_profile_name(name: &str) -> Result<(), ConfigError> {
    if name.is_empty()
        || !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(ConfigError::InvalidProfileName);
    }
    Ok(())
}

/// Only migrate a user-selected file. Never overwrite an earlier backup.
pub fn migrate_v3(path: &Path) -> AdapterResult<PathBuf> {
    use std::io::Write;
    let raw = std::fs::read_to_string(path)?;
    let mut doc = raw
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| crate::AdapterError::invalid_input("Invalid TOML"))?;
    if doc.get("version").and_then(toml_edit::Item::as_integer) != Some(3) || path.is_symlink() {
        return Err(crate::AdapterError::invalid_input(
            "Select a regular v3 configuration file",
        ));
    }
    fn clean(table: &mut dyn toml_edit::TableLike) {
        if let Some(storage) = table
            .get_mut("storage")
            .and_then(toml_edit::Item::as_table_like_mut)
        {
            storage.remove("whisper_binary_path");
            storage.remove("whisper_models_dir");
        }
        if let Some(asr) = table
            .get_mut("transcription")
            .and_then(toml_edit::Item::as_table_like_mut)
        {
            asr.remove("model");
        }
    }
    if let Some(t) = doc
        .get_mut("defaults")
        .and_then(toml_edit::Item::as_table_like_mut)
    {
        clean(t);
    }
    if let Some(profiles) = doc
        .get_mut("profiles")
        .and_then(toml_edit::Item::as_table_like_mut)
    {
        for (_, item) in profiles.iter_mut() {
            if let Some(t) = item.as_table_like_mut() {
                clean(t)
            }
        }
    }
    doc["version"] = toml_edit::value(4);
    let updated = doc.to_string();
    ConfigFile::parse(&updated)?.validate()?;
    let backup = path.with_extension("toml.v3.bak");
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
    file.write_all(raw.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(&backup).map_err(|e| e.error)?;
    if std::fs::read(path)? != raw.as_bytes() {
        return Err(crate::AdapterError::invalid_input(
            "Configuration changed during migration",
        ));
    }
    crate::fs::write_file_atomically(path, updated.as_bytes())?;
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{
        AgentOverrides, BackendOverrides, OutputOverrides, StorageOverrides, TranslationOverrides,
    };

    fn temporary_config(label: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!("subbake-{label}-{nonce}.toml"))
    }

    #[test]
    fn resolves_agent_defaults_profile_and_cli_overrides() {
        let config = ConfigFile::parse(
            r#"
            version = 4
            default_profile = "automatic"

            [defaults.agent]
            max_steps = 20
            auto_approve_commands = false

            [profiles.automatic.agent]
            auto_approve_commands = true
            "#,
        )
        .expect("agent configuration");

        let (settings, _) = config
            .resolve(
                None,
                SettingsOverrides {
                    agent: AgentOverrides {
                        max_steps: Some(40),
                        ..AgentOverrides::default()
                    },
                    ..SettingsOverrides::default()
                },
            )
            .expect("resolved agent configuration");

        assert_eq!(settings.agent.max_steps, 40);
        assert!(settings.agent.auto_approve_commands);
    }

    #[test]
    fn v4_uses_model_repair_names_and_rejects_former_agent_names() {
        let config = ConfigFile::parse(
            r#"
            version = 4

            [defaults.translation]
            model_repair = false
            model_repair_attempts = 4
            "#,
        )
        .expect("model repair configuration");
        let (settings, _) = config
            .resolve(None, SettingsOverrides::default())
            .expect("resolve model repair configuration");
        assert!(!settings.translation.model_repair);
        assert_eq!(settings.translation.model_repair_attempts, 4);

        for former_key in ["agent", "agent_repair_attempts"] {
            let error = ConfigFile::parse(&format!(
                "version = 4\n[defaults.translation]\n{former_key} = false\n"
            ))
            .expect_err("former repair names must be rejected");
            assert!(error.to_string().contains("unknown field"));
        }
    }

    #[test]
    fn rejects_configuration_version_two_after_the_breaking_rename() {
        let error = ConfigFile::parse("version = 2\n")
            .expect_err("configuration version two must be rejected");
        assert!(error.to_string().contains("expected `4`"));
    }

    #[test]
    fn resolves_builtin_defaults_then_defaults_profile_and_cli() {
        let config = ConfigFile::parse(
            r#"
            version = 4
            default_profile = "quality"

            [defaults.translation]
            target_language = "Japanese"
            batch_size = 20

            [defaults.output]
            bilingual = true

            [defaults.storage]
            runtime_dir = "defaults-runtime"

            [profiles.quality.backend]
            id = "openai"
            model = "gpt-profile"
            api_format = "openai_chat"

            [profiles.quality.translation]
            batch_size = 10

            [profiles.quality.output]
            bilingual = false

            [profiles.quality.storage]
            runtime_dir = "profile-runtime"
            "#,
        )
        .expect("v4 config");

        let (settings, profile) = config
            .resolve(
                None,
                SettingsOverrides {
                    translation: TranslationOverrides {
                        target_language: Some("English".to_owned()),
                        ..TranslationOverrides::default()
                    },
                    output: OutputOverrides {
                        bilingual: Some(true),
                        ..OutputOverrides::default()
                    },
                    storage: StorageOverrides {
                        runtime_dir: Some("cli-runtime".into()),
                        ..StorageOverrides::default()
                    },
                    ..SettingsOverrides::default()
                },
            )
            .expect("resolved config");

        assert_eq!(profile.as_deref(), Some("quality"));
        assert_eq!(settings.backend.id, "openai");
        assert_eq!(settings.backend.model, "gpt-profile");
        assert_eq!(settings.translation.target_language, "English");
        assert_eq!(settings.translation.batch_size, 10);
        assert!(settings.output.bilingual);
        assert_eq!(settings.storage.runtime_dir, Some("cli-runtime".into()));
        assert_eq!(settings.translation.source_language, "Auto");
    }

    #[test]
    fn resolves_name_and_container_retention_policies() {
        let config = ConfigFile::parse(
            r#"
            version = 4

            [defaults.translation]
            preserve_names = true

            [defaults.output]
            preserve_source_container = true
            bilingual_font_scale = 0.9
            "#,
        )
        .expect("configuration with optional policies");

        let (settings, _) = config
            .resolve(None, SettingsOverrides::default())
            .expect("resolved policies");

        assert!(settings.translation.preserve_names);
        assert!(settings.output.preserve_source_container);
        assert_eq!(settings.output.bilingual_font_scale, 0.9);
        assert!(!ResolvedSettings::default().translation.preserve_names);
        assert!(!ResolvedSettings::default().output.preserve_source_container);
    }

    #[test]
    fn rejects_old_flat_configuration() {
        let error = ConfigFile::parse(
            r#"
            version = 4
            [profiles.openai]
            provider = "openai"
            model = "gpt"
            "#,
        )
        .expect_err("flat fields are invalid");
        assert!(error.to_string().contains("unknown field"));
    }

    #[test]
    fn rejects_missing_or_invalid_versions_and_profiles() {
        assert!(ConfigFile::parse("[defaults.output]\nbilingual = true").is_err());
        assert!(ConfigFile::parse("version = 3").is_err());
        assert!(ConfigFile::parse("version = 1").is_err());
    }

    #[test]
    fn grouped_types_round_trip() {
        let config = ConfigFile {
            desktop: None,
            tui: None,
            version: CONFIG_VERSION,
            default_profile: Some("test".to_owned()),
            defaults: SettingsOverrides {
                output: OutputOverrides {
                    format: Some("vtt".to_owned()),
                    ..OutputOverrides::default()
                },
                storage: StorageOverrides {
                    runtime_dir: Some(".runtime".into()),

                    asr_models_dir: Some("models".into()),
                    ..StorageOverrides::default()
                },
                ..SettingsOverrides::default()
            },
            backends: HashMap::new(),
            profiles: HashMap::from([(
                "test".to_owned(),
                SettingsOverrides {
                    backend: BackendOverrides {
                        id: Some("mock".to_owned()),
                        model: Some("mock-en".to_owned()),
                        ..BackendOverrides::default()
                    },
                    ..SettingsOverrides::default()
                },
            )]),
        };
        let text = toml::to_string(&config).expect("serialize config");
        assert_eq!(ConfigFile::parse(&text).expect("parse config"), config);
    }

    #[test]
    fn v4_resolves_reusable_translator_and_reviewer_backends() {
        let config = ConfigFile::parse(
            r#"
            version = 4
            default_profile = "cinema"

            [backends.fast]
            id = "openai"
            model = "fast-model"
            api_format = "openai_chat"
            timeout_seconds = 300

            [backends.judge]
            id = "anthropic"
            model = "judge-model"
            api_format = "anthropic_messages"
            timeout_seconds = 600

            [profiles.cinema]
            translator = "fast"
            reviewer = "judge"

            [profiles.cinema.translation]
            mode = "cinema"
            "#,
        )
        .expect("v4 config");
        let (settings, profile) = config
            .resolve(None, SettingsOverrides::default())
            .expect("resolve");
        assert_eq!(profile.as_deref(), Some("cinema"));
        assert_eq!(settings.backend.model, "fast-model");
        assert_eq!(settings.backend.timeout_seconds, 300.0);
        assert_eq!(
            settings
                .reviewer_backend
                .as_ref()
                .map(|backend| backend.model.as_str()),
            Some("judge-model")
        );
        assert_eq!(
            settings
                .reviewer_backend
                .as_ref()
                .map(|backend| backend.timeout_seconds),
            Some(600.0)
        );
        assert_eq!(
            settings.translation.mode,
            subbake_core::TranslationMode::Cinema
        );
        assert_eq!(
            settings.translation.review_policy,
            subbake_core::ReviewPolicy::Full
        );
    }

    #[test]
    fn backend_entry_without_id_defaults_to_its_table_key() {
        let config = ConfigFile::parse(
            r#"
            version = 4
            default_profile = "work"

            [backends.localtest]
            base_url = "http://127.0.0.1:1234/v1"
            model = "x"
            api_format = "openai_chat"
            no_auth = true

            [backends.explicit_mock]
            id = "mock"
            model = "mock-model"

            [profiles.work]
            translator = "localtest"
            reviewer = "explicit_mock"
            "#,
        )
        .expect("parse config");

        let (settings, _) = config
            .resolve(None, SettingsOverrides::default())
            .expect("resolve config");
        assert_eq!(settings.backend.id, "localtest");
        assert!(settings.backend.no_auth);
        assert_eq!(settings.backend_config().id, "localtest");
        assert!(settings.backend_config().no_auth);
        assert_eq!(
            settings
                .reviewer_backend
                .as_ref()
                .map(|backend| backend.id.as_str()),
            Some("mock")
        );

        let explicit_only = ConfigFile::parse(
            "version = 4\ndefaults = { translator = \"explicit_mock\" }\n[backends.explicit_mock]\nid = \"mock\"\nmodel = \"m\"\n",
        )
        .expect("parse explicit mock config");
        let (resolved, _) = explicit_only
            .resolve(None, SettingsOverrides::default())
            .expect("resolve explicit mock");
        assert_eq!(resolved.backend.id, "mock");
    }

    #[test]
    fn profile_snapshot_uses_v3_shape_without_inline_secrets() {
        let path = temporary_config("profile-snapshot");
        fs::write(
            &path,
            "# preserve this comment\nversion = 4\n\n[defaults.output]\nbilingual = true\n",
        )
        .expect("write config");
        let settings = ResolvedSettings::default()
            .with_overrides(SettingsOverrides {
                backend: BackendOverrides {
                    id: Some("openai".to_owned()),
                    model: Some("gpt-test".to_owned()),
                    api_format: Some(crate::ApiFormat::OpenaiChat),
                    api_key: Some("inline-secret".to_owned()),
                    api_key_env: Some("OPENAI_API_KEY".to_owned()),
                    auth_header: Some("X-Secret".to_owned()),
                    ..BackendOverrides::default()
                },
                output: OutputOverrides {
                    bilingual: Some(true),
                    ..OutputOverrides::default()
                },
                ..SettingsOverrides::default()
            })
            .expect("settings");

        append_profile_snapshot(&path, "copy", &settings).expect("append profile");

        let content = fs::read_to_string(&path).expect("read config");
        assert!(content.starts_with("# preserve this comment"));
        assert!(content.contains("[profiles.copy.backend]"));
        assert!(content.contains("id = \"openai\""));
        assert!(content.contains("api_key_env = \"OPENAI_API_KEY\""));
        assert!(!content.contains("inline-secret"));
        assert!(!content.contains("X-Secret"));

        let parsed = ConfigFile::load(&path).expect("parse updated config");
        let (copied, _) = parsed
            .resolve(Some("copy"), SettingsOverrides::default())
            .expect("resolve copied profile");
        assert_eq!(copied.backend.id, "openai");
        assert_eq!(copied.backend.model, "gpt-test");
        assert!(copied.output.bilingual);
        let _ = fs::remove_file(path);
    }
}
