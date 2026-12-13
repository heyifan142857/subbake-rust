use std::path::PathBuf;
use subbake_app::{
    AppError, AppResult,
    configuration::{ConfigFile, ResolvedSettings, SettingsOverrides, TranslationMode},
    inspection::SubtitleInspection,
    translation::{
        RuntimeReusePolicy, TranslationRequest, TranslationResult, default_translation_output_path,
    },
};

pub struct Configuration {
    pub path: PathBuf,
    pub file: ConfigFile,
    pub profile: Option<String>,
    pub overrides: SettingsOverrides,
}

impl Configuration {
    pub fn new(path: PathBuf, file: ConfigFile) -> Self {
        Self {
            path,
            profile: file.default_profile.clone(),
            file,
            overrides: SettingsOverrides::default(),
        }
    }

    pub fn settings(&self) -> AppResult<ResolvedSettings> {
        Ok(self
            .file
            .resolve(self.profile.as_deref(), self.overrides.clone())?
            .0)
    }

    pub fn select_profile(&mut self, name: Option<String>) {
        self.profile = name;
        self.overrides = SettingsOverrides::default();
    }
}

pub const MODES: [(TranslationMode, &str); 3] = [
    (TranslationMode::Economy, "Economy"),
    (TranslationMode::Turbo, "Turbo"),
    (TranslationMode::Cinema, "Cinema"),
];

pub struct Document {
    pub input: SubtitleInspection,
    pub saved: Option<SubtitleInspection>,
    pub flagged: std::collections::HashSet<String>,
    pub destination: Option<PathBuf>,
    pub result: Option<TranslationResult>,
}

impl Document {
    pub fn suggested(&self, settings: &ResolvedSettings) -> AppResult<PathBuf> {
        default_translation_output_path(
            &self.input.document.path,
            settings.output_format(),
            settings.output.bilingual,
            None,
            false,
        )
    }

    pub fn request(&self, settings: ResolvedSettings) -> AppResult<TranslationRequest> {
        let path = self.suggested(&settings)?;
        let output = self.destination.clone().unwrap_or_else(|| path.clone());
        if !path
            .extension()
            .zip(output.extension())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return Err(AppError::invalid_input(format!(
                "Keep the .{} extension",
                path.extension().unwrap_or_default().to_string_lossy()
            )));
        }
        Ok(TranslationRequest {
            input_path: self.input.document.path.clone(),
            output_path: Some(output),
            output_language_tag: None,
            overwrite: false,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings,
        })
    }
}

#[derive(Default)]
pub struct Session {
    pub document: Option<Document>,
    pub config: Option<Configuration>,
    pub config_error: Option<String>,
    pub message: Option<String>,
    pub error: Option<String>,
    pub pending: Option<Box<TranslationRequest>>,
}

impl Session {
    pub fn reset_status(&mut self) {
        self.message = None;
        self.error = None;
        self.pending = None;
    }
}
