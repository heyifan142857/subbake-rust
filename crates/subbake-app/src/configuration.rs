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

pub fn save(path: &Path, edit: SettingsEdit) -> AppResult<ConfigFile> {
    use ConfigScalar::{Boolean, Integer, String as Text};
    let mut root = Vec::new();
    let mut extra = vec![];
    let edit = match edit {
        SettingsEdit::Translation(p, t, r) => {
            extra = vec![string("translator", t), string("reviewer", r)];
            SettingsEdit::Preferences(p)
        }
        e => e,
    };
    let mut pending = None;
    let (section, mut fields) = match edit {
        SettingsEdit::Translation(..) => unreachable!(),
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
                let key = config
                    .api_key
                    .take()
                    .filter(|v| {
                        !v.is_empty()
                            && v.len() <= 2048
                            && !v.contains(['\r', '\n', '\0'])
                            && !is_reference(v)
                    })
                    .ok_or_else(|| AppError::invalid_input("Enter a valid API key"))?;
                let reference = subbake_adapters::credentials::new_reference()?;
                config.api_key = Some(reference.clone());
                pending = Some((config.clone(), reference, key));
            } else if config.api_key.is_some()
                && load(path)?
                    .backends
                    .get(&name)
                    .and_then(|b| b.api_key.as_ref())
                    != config.api_key.as_ref()
            {
                return Err(AppError::invalid_input(
                    "Credentials changed. Reopen settings.",
                ));
            }
            if use_for_translation {
                root.push(field(&["defaults", "translator"], Some(Text(name.clone()))));
            }
            let mut key = string("api_key", config.api_key);
            key.secret = true;
            (
                ConfigSection::Backend(name),
                vec![
                    string("id", Some(config.id)),
                    string("model", Some(config.model)),
                    string("api_format", config.api_format.map(|f| f.as_str().into())),
                    string("base_url", config.base_url),
                    string("endpoint_url", config.endpoint_url),
                    string("api_key_env", config.api_key_env),
                    key,
                    string("auth_header", config.auth_header),
                    string("auth_prefix", config.auth_prefix),
                    field(
                        &["timeout_seconds"],
                        Some(ConfigScalar::Float(config.timeout_seconds)),
                    ),
                ],
            )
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
    if let Some((config, reference, key)) = pending {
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
    for name in ["dark", "corners", "motion", "shell", "material", "opacity"] {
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
        if config.api_key.is_none() {
            let name = config
                .api_key_env
                .as_deref()
                .or_else(|| default_api_key_env(&config.id));
            if subbake_adapters::resolve_env_var(name).is_none() {
                return Err(AppError::invalid_input(match name {
                    Some(n) => {
                        format!("{n} is not set. Paste a key or restart with this variable set.")
                    }
                    None => "API key is missing".into(),
                }));
            }
        }
        config.api_key = Some(config.require_key()?);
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
        &serde_json::json!({"opacity":91,"dark":true,"recent":["private"]}),
    )?;
    let text = std::fs::read_to_string(&path)?;
    assert!(text.contains("# custom") && !text.contains("private"));
    let file = load(&path)?;
    assert_eq!(file.backends["test"].model.as_deref(), Some("demo"));
    let desktop = file.desktop.expect("desktop");
    assert!(!desktop.contains_key("shell"));
    assert_eq!(desktop["opacity"].as_integer(), Some(91));
    Ok(())
}
