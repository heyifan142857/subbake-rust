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

/// Only non-secret fields are editable. Stored credentials are never copied into the form.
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
    Backend(BackendEdit),
    Profile(ProfileEdit),
    Preferences(Preferences),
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
    let (section, fields) = match edit {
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
    let prepared =
        prepare_config_sections(path, &[(section, &fields), (ConfigSection::Root, &root)])?;
    let config = prepared.config();
    resolve_defaults(config)?;
    for name in config.profiles.keys() {
        config.resolve(Some(name), SettingsOverrides::default())?;
    }
    let config = config.clone();
    prepared.commit(path)?;
    Ok(config)
}
pub use subbake_adapters::migrate_v3;
