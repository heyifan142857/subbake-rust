use crate::{AppError, AppResult};
use subbake_adapters::ConfigurationResolver;
pub use subbake_adapters::{
    ApiFormat, BackendConfig, ConfigError, ConfigFile, ResolveRequest, ResolvedConfiguration,
    ResolvedSettings, SettingsOverrides,
};
pub use subbake_core::{OcrCorrectionMode, ReviewPolicy, TranslationMode};

use std::path::{Path, PathBuf};
use subbake_adapters::{
    ConfigFieldUpdate, ConfigScalar, PlatformPaths,
    config_edit::{ConfigSection, prepare_config_sections, validate_backend_url},
    discover_config_path,
};

pub fn resolve(request: ResolveRequest) -> AppResult<ResolvedConfiguration> {
    ConfigurationResolver.resolve(request)
}

/// Resolve global defaults, including named backend references, without implicitly
/// selecting the default profile. Used by the preferences and connection views.
pub fn resolve_defaults(config: &ConfigFile) -> AppResult<ResolvedSettings> {
    let mut defaults = config.clone();
    defaults.default_profile = None;
    Ok(defaults.resolve(None, SettingsOverrides::default())?.0)
}

pub fn config_path() -> AppResult<PathBuf> {
    discover_config_path()
        .or_else(|| PlatformPaths::config_dir().map(|dir| dir.join("subbake/config.toml")))
        .ok_or_else(|| AppError::invalid_input("cannot locate user configuration directory"))
}

pub fn load(path: &Path) -> AppResult<ConfigFile> {
    if path.try_exists()? {
        ConfigFile::load(path)
    } else {
        Ok(ConfigFile::parse("version = 4")?)
    }
}

/// A metadata-only edit preserves the current credential.
#[derive(Clone)]
pub struct BackendEdit {
    pub name: String,
    pub id: String,
    pub model: String,
    pub api_format: Option<ApiFormat>,
    pub base_url: Option<String>,
    pub endpoint_url: Option<String>,
    pub api_key_env: Option<String>,
}

#[derive(Clone)]
pub struct ProfileEdit {
    pub name: String,
    pub translator: Option<String>,
    pub reviewer: Option<String>,
    pub make_default: bool,
}

#[derive(Clone)]
pub struct Preferences {
    pub profile: Option<String>,
    pub source: String,
    pub target: String,
    pub mode: TranslationMode,
    pub concurrency: usize,
    pub cache: bool,
    pub resume: bool,
}

pub enum SettingsEdit {
    Provider(Box<ProviderEdit>),
    Providers(Vec<ProviderEdit>),
    Agent(Option<String>, bool),
    Backend(BackendEdit),
    Profile(ProfileEdit),
    Preferences(Preferences),
    Translation(Preferences, Option<String>, Option<String>),
}

fn field(path: &[&'static str], value: Option<ConfigScalar>) -> ConfigFieldUpdate {
    ConfigFieldUpdate {
        path: path.to_vec(),
        value,
        secret: false,
    }
}

fn string(key: &'static str, value: Option<String>) -> ConfigFieldUpdate {
    field(&[key], value.map(ConfigScalar::String))
}

fn provider_fields(config: &BackendConfig) -> Vec<ConfigFieldUpdate> {
    use ConfigScalar::{Boolean, Float};
    let mut key = string("api_key", config.api_key.clone());
    key.secret = true;
    vec![
        string("id", Some(config.id.clone())),
        string("model", Some(config.model.clone())),
        string("api_format", config.api_format.map(|f| f.as_str().into())),
        string("base_url", config.base_url.clone()),
        string("endpoint_url", config.endpoint_url.clone()),
        string("api_key_env", config.api_key_env.clone()),
        key,
        field(&["no_auth"], config.no_auth.then_some(Boolean(true))),
        string("auth_header", config.auth_header.clone()),
        string("auth_prefix", config.auth_prefix.clone()),
        field(&["timeout_seconds"], Some(Float(config.timeout_seconds))),
    ]
}

fn valid_new_api_key(key: Option<String>) -> Option<String> {
    key.filter(|v| {
        !v.is_empty() && v.len() <= 2048 && !v.contains(['\r', '\n', '\0']) && !is_reference(v)
    })
}

fn save_providers(path: &Path, mut edits: Vec<ProviderEdit>) -> AppResult<ConfigFile> {
    use ConfigScalar::String as Text;
    if edits.is_empty() {
        return Err(AppError::invalid_input("Select at least one model to save"));
    }
    let existing = load(path)?;
    let mut seen = std::collections::HashSet::new();
    for edit in &edits {
        if edit.name.is_empty()
            || !edit
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err(AppError::invalid_input(format!(
                "Invalid backend name `{}`",
                edit.name
            )));
        }
        if !seen.insert(edit.name.as_str()) {
            return Err(AppError::invalid_input(format!(
                "Duplicate backend name `{}` in selection",
                edit.name
            )));
        }
        if existing.backends.contains_key(&edit.name) {
            return Err(AppError::invalid_input(format!(
                "Backend `{}` already exists",
                edit.name
            )));
        }
        validate_provider(&edit.config, true)?;
    }

    let mut groups: Vec<(String, String)> = Vec::new();
    let mut pending = Vec::new();
    let mut root = Vec::new();
    let mut translator_set = false;
    let mut names = Vec::with_capacity(edits.len());
    let mut field_lists = Vec::with_capacity(edits.len());
    for edit in &mut edits {
        if edit.replace_key {
            let plaintext = valid_new_api_key(edit.config.api_key.take())
                .ok_or_else(|| AppError::invalid_input("Enter a valid API key"))?;
            if let Some((_, reference)) = groups.iter().find(|(key, _)| key == &plaintext) {
                edit.config.api_key = Some(reference.clone());
            } else {
                let reference = subbake_adapters::credentials::new_reference()?;
                edit.config.api_key = Some(reference.clone());
                pending.push((edit.config.clone(), reference.clone(), plaintext.clone()));
                groups.push((plaintext, reference));
            }
        } else if let Some(api_key) = &edit.config.api_key
            && !existing
                .backends
                .values()
                .any(|b| b.api_key.as_ref() == Some(api_key))
        {
            return Err(AppError::invalid_input(
                "Credentials changed. Reopen settings.",
            ));
        }
        if edit.use_for_translation && !translator_set {
            root.push(field(
                &["defaults", "translator"],
                Some(Text(edit.name.clone())),
            ));
            translator_set = true;
        }
        names.push(edit.name.clone());
        field_lists.push(provider_fields(&edit.config));
    }

    let mut changes: Vec<(ConfigSection, &[ConfigFieldUpdate])> =
        Vec::with_capacity(field_lists.len() + 1);
    for (name, fields) in names.iter().zip(&field_lists) {
        changes.push((ConfigSection::Backend(name.clone()), fields.as_slice()));
    }
    changes.push((ConfigSection::Root, root.as_slice()));
    let prepared = prepare_config_sections(path, &changes)?;
    let config = prepared.config();
    resolve_defaults(config)?;
    for name in config.profiles.keys() {
        config.resolve(Some(name), SettingsOverrides::default())?;
    }
    let config = config.clone();
    for (cfg, reference, key) in pending {
        subbake_adapters::credentials::access(&cfg, &reference, Some(&key))?;
    }
    prepared.commit(path)?;
    Ok(config)
}

pub fn save(path: &Path, edit: SettingsEdit) -> AppResult<ConfigFile> {
    use ConfigScalar::{Boolean, Integer, String as Text};
    let mut root = Vec::new();
    let mut extra = vec![];
    let edit = match edit {
        SettingsEdit::Translation(p, t, r) => {
            extra = vec![string("translator", t), string("reviewer", r)];
            SettingsEdit::Preferences(p)
        }
        SettingsEdit::Providers(edits) => return save_providers(path, edits),
        e => e,
    };
    let mut pending = Vec::new();
    let (section, mut fields) = match edit {
        SettingsEdit::Translation(..) | SettingsEdit::Providers(..) => unreachable!(),
        SettingsEdit::Agent(name, disable) => (
            ConfigSection::Defaults,
            vec![
                field(&["agent", "backend"], name.map(Text)),
                field(
                    &["agent", "disable_thinking"],
                    disable.then_some(Boolean(true)),
                ),
            ],
        ),
        SettingsEdit::Provider(edit) => {
            let ProviderEdit {
                name,
                mut config,
                replace_key,
                use_for_translation,
            } = *edit;
            validate_provider(&config, true)?;
            if replace_key {
                let key = valid_new_api_key(config.api_key.take())
                    .ok_or_else(|| AppError::invalid_input("Enter a valid API key"))?;
                let reference = subbake_adapters::credentials::new_reference()?;
                config.api_key = Some(reference.clone());
                pending.push((config.clone(), reference, key));
            } else if let Some(api_key) = &config.api_key
                && !load(path)?
                    .backends
                    .values()
                    .any(|b| b.api_key.as_ref() == Some(api_key))
            {
                return Err(AppError::invalid_input(
                    "Credentials changed. Reopen settings.",
                ));
            }
            if use_for_translation {
                root.push(field(&["defaults", "translator"], Some(Text(name.clone()))));
            }
            let fields = provider_fields(&config);
            (ConfigSection::Backend(name), fields)
        }
        SettingsEdit::Backend(b) => {
            if b.id.trim().is_empty()
                || b.model.trim().is_empty()
                || (b.id != "mock" && b.api_format.is_none())
            {
                return Err(AppError::invalid_input(
                    "Enter a backend ID, model and API format",
                ));
            }
            if [&b.base_url, &b.endpoint_url]
                .into_iter()
                .flatten()
                .any(|url| !validate_backend_url(url))
            {
                return Err(AppError::invalid_input(
                    "Use an HTTP or HTTPS service URL without credentials",
                ));
            }
            if b.api_key_env.as_ref().is_some_and(|name| {
                name.is_empty()
                    || name.starts_with(|c: char| c.is_ascii_digit())
                    || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            }) {
                return Err(AppError::invalid_input(
                    "Enter the API key environment variable name",
                ));
            }
            (
                ConfigSection::Backend(b.name),
                vec![
                    string("id", Some(b.id)),
                    string("model", Some(b.model)),
                    string("api_format", b.api_format.map(|f| f.as_str().to_owned())),
                    string("base_url", b.base_url),
                    string("endpoint_url", b.endpoint_url),
                    string("api_key_env", b.api_key_env),
                ],
            )
        }
        SettingsEdit::Profile(p) => {
            if p.make_default {
                root.push(string("default_profile", Some(p.name.clone())));
            } else if load(path)?.default_profile.as_ref() == Some(&p.name) {
                root.push(string("default_profile", None));
            }
            (
                ConfigSection::Profile(p.name),
                vec![
                    string("translator", p.translator),
                    string("reviewer", p.reviewer),
                ],
            )
        }
        SettingsEdit::Preferences(p) => {
            let language = |s: &str, auto| {
                subbake_core::languages::normalize_language(s, auto)
                    .map_err(|e| AppError::invalid_input(e.to_string()))
            };
            let count = i64::try_from(p.concurrency)
                .map_err(|_| AppError::invalid_input("Invalid concurrency"))?;
            (
                p.profile
                    .map_or(ConfigSection::Defaults, ConfigSection::Profile),
                vec![
                    field(
                        &["translation", "source_language"],
                        Some(Text(language(&p.source, true)?)),
                    ),
                    field(
                        &["translation", "target_language"],
                        Some(Text(language(&p.target, false)?)),
                    ),
                    field(&["translation", "mode"], Some(Text(p.mode.as_str().into()))),
                    field(
                        &["translation", "translation_concurrency"],
                        Some(Integer(count)),
                    ),
                    field(&["translation", "use_cache"], Some(Boolean(p.cache))),
                    field(&["translation", "resume"], Some(Boolean(p.resume))),
                ],
            )
        }
    };
    fields.extend(extra);
    let prepared =
        prepare_config_sections(path, &[(section, &fields), (ConfigSection::Root, &root)])?;
    let config = prepared.config();
    resolve_defaults(config)?;
    for name in config.profiles.keys() {
        config.resolve(Some(name), SettingsOverrides::default())?;
    }
    let config = config.clone();
    for (config, reference, key) in pending {
        subbake_adapters::credentials::access(&config, &reference, Some(&key))?;
    }
    prepared.commit(path)?;
    Ok(config)
}
pub use subbake_adapters::migrate_v3;

fn user_config() -> AppResult<PathBuf> {
    PlatformPaths::config_dir()
        .map(|dir| dir.join("subbake/config.toml"))
        .ok_or_else(|| AppError::invalid_input("No user configuration directory"))
}

pub fn desktop_settings<T: serde::de::DeserializeOwned>() -> AppResult<Option<T>> {
    load(&user_config()?)?
        .desktop
        .map(|table| {
            table
                .try_into()
                .map_err(|_| AppError::invalid_input("Invalid desktop settings"))
        })
        .transpose()
}

pub fn save_desktop<T: serde::Serialize>(settings: &T) -> AppResult<()> {
    save_desktop_at(&user_config()?, settings)
}

fn save_desktop_at<T: serde::Serialize>(path: &Path, settings: &T) -> AppResult<()> {
    let table = toml::Table::try_from(settings)
        .map_err(|_| AppError::invalid_input("Invalid preferences"))?;
    let mut changes = Vec::new();
    for name in [
        "dark",
        "theme",
        "css_path",
        "custom_css",
        "system_theme",
        "corners",
        "ui_radius",
        "motion",
        "pace",
        "shell",
        "material",
        "opacity",
        "ui_font",
        "font_scale",
        "subtitle_font",
        "subtitle_size",
        "mono_font",
        "row_size",
        "page_width",
        "terminal_font_family",
        "terminal_font_size",
        "terminal_font_weight",
        "terminal_line_height_percent",
        "terminal_font_ligatures",
        "terminal_cursor_shape",
        "terminal_cursor_blink",
        "terminal_palette",
        "terminal_minimum_contrast",
        "terminal_scroll_multiplier_percent",
        "terminal_alternate_scroll",
        "terminal_shell_args",
        "terminal_working_directory",
        "terminal_working_directory_path",
        "terminal_env",
        "terminal_detect_venv",
        "terminal_scrollback_lines",
        "language",
    ] {
        let value = match table.get(name) {
            Some(toml::Value::Boolean(b)) => Some(ConfigScalar::Boolean(*b)),
            Some(toml::Value::String(s)) => Some(ConfigScalar::String(s.clone())),
            Some(toml::Value::Integer(i)) => Some(ConfigScalar::Integer(*i)),
            None => None,
            _ => return Err(AppError::invalid_input("Invalid preference type")),
        };
        changes.push(field(&["desktop", name], value));
    }
    prepare_config_sections(path, &[(ConfigSection::Root, &changes)])?.commit(path)
}

pub use subbake_adapters::{credentials::is_reference, default_api_key_env};

pub struct ProviderEdit {
    pub name: String,
    pub config: BackendConfig,
    pub replace_key: bool,
    pub use_for_translation: bool,
}

fn validate_provider(config: &BackendConfig, require_model: bool) -> AppResult<()> {
    if config.id.is_empty() || (require_model && config.model.is_empty()) {
        return Err(AppError::invalid_input("Enter a provider ID and model"));
    }
    if config.id != "mock" && config.base_url.is_none() && config.endpoint_url.is_none() {
        return Err(AppError::invalid_input(
            "Enter an API host or an endpoint URL",
        ));
    }
    for url in [&config.base_url, &config.endpoint_url]
        .into_iter()
        .flatten()
    {
        if !validate_backend_url(url) {
            return Err(AppError::invalid_input(
                "Use a service URL without credentials",
            ));
        }
    }
    if let Some(name) = &config.api_key_env
        && (name.is_empty()
            || name.starts_with(|c: char| c.is_ascii_digit())
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
    {
        return Err(AppError::invalid_input(
            "Enter a variable name, not the API key",
        ));
    }
    if !config.timeout_seconds.is_finite() || !(1.0..=86400.).contains(&config.timeout_seconds) {
        return Err(AppError::invalid_input(
            "Timeout must be between 1 and 86400 seconds",
        ));
    }
    if require_model {
        config.validate()?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProbeKind {
    ListModels,
    Generate,
}
pub fn probe(
    mut config: BackendConfig,
    kind: ProbeKind,
    cx: &crate::TaskContext,
) -> AppResult<Option<Vec<String>>> {
    validate_provider(&config, kind == ProbeKind::Generate)?;
    if config.id != "mock" {
        if config.no_auth {
            if let Ok(key) = config.require_key()
                && !key.is_empty()
            {
                config.api_key = Some(key);
            }
        } else {
            if config.api_key.is_none() {
                let name = config
                    .api_key_env
                    .as_deref()
                    .or_else(|| default_api_key_env(&config.id));
                if subbake_adapters::resolve_env_var(name).is_none() {
                    return Err(AppError::invalid_input(match name {
                        Some(n) => format!(
                            "{n} is not set. Paste a key or restart with this variable set."
                        ),
                        None => "API key is missing".into(),
                    }));
                }
            }
            config.api_key = Some(config.require_key()?);
        }
        if kind == ProbeKind::ListModels {
            return subbake_adapters::llm_backends::list_models(&config, &cx.cancellation)
                .map(Some);
        }
    }
    crate::management::check_provider(crate::management::ProviderCheckRequest { config }, cx)
        .map_err(|error| match error {
            AppError::Core(_) => AppError::invalid_input(
                "The model did not return the expected JSON. Check its API format and model ID.",
            ),
            other => other,
        })?;
    Ok(None)
}

#[test]
fn desktop_updates_preserve_provider_settings_and_comments() -> AppResult<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    std::fs::write(
        &path,
        "version=4\n[desktop]\nshell='/bin/sh'\nopacity=80 # custom\n[backends.test]\nid='mock'\nmodel='demo'\n",
    )?;
    save_desktop_at(
        &path,
        &serde_json::json!({"opacity":91,"dark":true,"recent":["private"],"font_scale":110,"pace":"quick","terminal_font_size":15,"theme":"celadon","custom_css":":root { --accent: #123456; }","language":"zh"}),
    )?;
    let text = std::fs::read_to_string(&path)?;
    assert!(text.contains("# custom") && !text.contains("private"));
    let file = load(&path)?;
    assert_eq!(file.backends["test"].model.as_deref(), Some("demo"));
    let desktop = file.desktop.expect("desktop");
    assert_eq!(desktop["language"].as_str(), Some("zh"));
    assert!(!desktop.contains_key("shell"));
    assert_eq!(desktop["opacity"].as_integer(), Some(91));
    assert_eq!(desktop["font_scale"].as_integer(), Some(110));
    assert_eq!(desktop["pace"].as_str(), Some("quick"));
    assert_eq!(desktop["terminal_font_size"].as_integer(), Some(15));
    assert_eq!(desktop["theme"].as_str(), Some("celadon"));
    assert!(desktop["custom_css"].as_str().is_some());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_config(name: &str, model: &str) -> BackendConfig {
        let mut config = BackendConfig::new(name, model);
        config.api_format = Some(ApiFormat::OpenaiChat);
        config.base_url = Some("http://127.0.0.1:1234/v1".to_owned());
        config.no_auth = true;
        config
    }

    #[test]
    fn batch_providers_save_atomically_and_reject_conflicts() -> AppResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "version = 4\n# keep comment\n")?;

        let empty_err = save(&path, SettingsEdit::Providers(Vec::new())).unwrap_err();
        assert!(empty_err.to_string().contains("at least one model"));
        assert!(!path.exists() || std::fs::read_to_string(&path)?.contains("# keep comment"));

        let saved = save(
            &path,
            SettingsEdit::Providers(vec![
                ProviderEdit {
                    name: "first_conn".to_owned(),
                    config: local_config("local-a", "model-a"),
                    replace_key: false,
                    use_for_translation: true,
                },
                ProviderEdit {
                    name: "second-conn".to_owned(),
                    config: local_config("local-b", "model-b"),
                    replace_key: false,
                    use_for_translation: true,
                },
            ]),
        )?;
        assert_eq!(saved.defaults.translator.as_deref(), Some("first_conn"));
        let text = std::fs::read_to_string(&path)?;
        assert!(text.contains("# keep comment"));
        assert_eq!(text.matches("no_auth = true").count(), 2);
        assert!(saved.backends["first_conn"].no_auth == Some(true));
        assert!(saved.backends["second-conn"].no_auth == Some(true));

        let resolved = resolve_defaults(&saved)?;
        assert_eq!(resolved.backend.id, "local-a");
        assert_eq!(resolved.backend.model, "model-a");
        assert!(resolved.backend_config().no_auth);
        assert_eq!(resolved.backend_config().require_key()?, "");

        for bad in [
            vec![ProviderEdit {
                name: "first_conn".to_owned(),
                config: local_config("local-c", "model-c"),
                replace_key: false,
                use_for_translation: false,
            }],
            vec![
                ProviderEdit {
                    name: "dup".to_owned(),
                    config: local_config("local-c", "model-c"),
                    replace_key: false,
                    use_for_translation: false,
                },
                ProviderEdit {
                    name: "dup".to_owned(),
                    config: local_config("local-d", "model-d"),
                    replace_key: false,
                    use_for_translation: false,
                },
            ],
            vec![ProviderEdit {
                name: "bad name".to_owned(),
                config: local_config("local-c", "model-c"),
                replace_key: false,
                use_for_translation: false,
            }],
        ] {
            assert!(save(&path, SettingsEdit::Providers(bad)).is_err());
            assert_eq!(std::fs::read_to_string(&path)?, text);
        }

        let mut updated = local_config("local-a", "model-a2");
        updated.no_auth = false;
        save(
            &path,
            SettingsEdit::Provider(Box::new(ProviderEdit {
                name: "first_conn".to_owned(),
                config: updated,
                replace_key: false,
                use_for_translation: false,
            })),
        )?;
        let after = load(&path)?;
        assert_eq!(after.backends["first_conn"].no_auth, None);
        assert_eq!(after.defaults.translator.as_deref(), Some("first_conn"));
        Ok(())
    }

    #[test]
    fn provider_save_reuses_saved_reference_across_names() -> AppResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        let reference = format!("secret-service:{}", "a".repeat(64));
        std::fs::write(
            &path,
            format!(
                "version = 4\n[backends.src]\nid = \"mock\"\nmodel = \"m1\"\napi_key = \"{reference}\"\n"
            ),
        )?;

        let mut config = BackendConfig::new("mock", "m2");
        config.api_key = Some(reference.clone());
        let saved = save(
            &path,
            SettingsEdit::Provider(Box::new(ProviderEdit {
                name: "cloned".to_owned(),
                config: config.clone(),
                replace_key: false,
                use_for_translation: false,
            })),
        )?;
        assert_eq!(
            saved.backends["src"].api_key.as_deref(),
            Some(reference.as_str())
        );
        assert_eq!(
            saved.backends["cloned"].api_key.as_deref(),
            Some(reference.as_str())
        );

        config.model = "m3".to_owned();
        let batch = save(
            &path,
            SettingsEdit::Providers(vec![ProviderEdit {
                name: "cloned_batch".to_owned(),
                config,
                replace_key: false,
                use_for_translation: false,
            }]),
        )?;
        assert_eq!(
            batch.backends["cloned_batch"].api_key.as_deref(),
            Some(reference.as_str())
        );

        let mut unknown = BackendConfig::new("mock", "m4");
        unknown.api_key = Some(format!("secret-service:{}", "b".repeat(64)));
        let err = save(
            &path,
            SettingsEdit::Provider(Box::new(ProviderEdit {
                name: "other".to_owned(),
                config: unknown,
                replace_key: false,
                use_for_translation: false,
            })),
        )
        .unwrap_err();
        assert!(err.to_string().contains("Credentials changed"));
        Ok(())
    }
}
