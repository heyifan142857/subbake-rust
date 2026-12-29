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

#[derive(Clone, Copy, PartialEq)]
pub enum EditKind {
    Change,
    Undo,
    Redo,
}

#[derive(Clone)]
pub struct Change {
    pub index: usize,
    pub before: String,
    pub after: String,
}

#[derive(Default)]
pub struct History {
    pub undo: Vec<Change>,
    pub redo: Vec<Change>,
}

impl History {
    pub fn record(&mut self, kind: EditKind, change: Change) {
        match kind {
            EditKind::Change => {
                self.redo.clear();
                self.undo.push(change);
            }
            EditKind::Undo => {
                self.undo.pop();
                self.redo.push(change);
            }
            EditKind::Redo => {
                self.redo.pop();
                self.undo.push(change);
            }
        }
    }
}

pub struct Document {
    pub restored: Option<subbake_app::translation::TranslationComparison>,
    pub history: History,
    pub input: SubtitleInspection,
    pub saved: Option<SubtitleInspection>,
    pub flagged: std::collections::HashSet<String>,
    pub destination: Option<PathBuf>,
    pub result: Option<TranslationResult>,
}

impl Document {
    pub fn pair(&self) -> Option<&subbake_app::translation::TranslationComparison> {
        self.result
            .as_ref()
            .and_then(|r| r.comparison.as_ref())
            .or(self.restored.as_ref())
    }
    pub fn output_path(&self) -> Option<&std::path::Path> {
        self.result
            .as_ref()
            .and_then(|r| r.outcome.output_path.as_deref())
            .or_else(|| self.saved.as_ref().map(|s| s.document.path.as_path()))
    }
    pub fn output_quality(&self) -> Option<&subbake_app::inspection::QualityReport> {
        self.result
            .as_ref()
            .and_then(|r| r.outcome.quality.as_ref())
            .or_else(|| self.saved.as_ref().map(|s| &s.quality))
    }
    pub fn refresh_flags(&mut self) {
        self.flagged = self
            .input
            .quality
            .issues
            .iter()
            .chain(self.output_quality().into_iter().flat_map(|q| &q.issues))
            .map(|issue| issue.segment_id.clone())
            .collect();
    }
    pub fn translated(&mut self, result: TranslationResult) {
        if result.comparison.is_some() {
            self.history = History::default();
            self.restored = None;
            self.saved = None;
            self.result = Some(result);
            self.refresh_flags();
        }
    }
    pub fn load_output(&mut self, path: &std::path::Path, require_match: bool) -> AppResult<()> {
        let mut saved = subbake_app::inspection::inspect_subtitle(path)?;
        let pair = subbake_app::proofreading::load_sidecar(&self.input.document, path);
        if require_match && pair.is_err() {
            return Ok(());
        }
        self.restored = pair.ok();
        if let Some(pair) = &self.restored {
            saved.document.segments.clone_from(&pair.translated);
            saved.quality = subbake_app::proofreading::quality(&saved.document, pair);
        }
        self.saved = Some(saved);
        self.refresh_flags();
        Ok(())
    }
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

impl Document {
    pub fn revised(
        &mut self,
        kind: EditKind,
        change: Change,
        quality: subbake_app::inspection::QualityReport,
    ) {
        let d = self;
        let index = change.index;
        let text = if kind == EditKind::Undo {
            &change.before
        } else {
            &change.after
        };
        if let Some(r) = &mut d.result
            && let Some(pair) = &mut r.comparison
        {
            pair.translated[index].text.clone_from(text);
            r.outcome.quality = Some(quality);
        } else if let (Some(saved), Some(pair)) = (&mut d.saved, &mut d.restored) {
            pair.translated[index].text.clone_from(text);
            saved.document.segments[index].text.clone_from(text);
            saved.quality = quality;
        }
        d.refresh_flags();
        d.history.record(kind, change);
    }
}
