//! One channel per job. Intermediate snapshots may be replaced, the final result cannot.
use crate::state::{Configuration, Document};
use async_channel::{Receiver, Sender};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subbake_app::models::{ModelAction, ModelInstallState};
use subbake_app::{
    AppError, AppResult, CancellationToken, ProgressEvent, ProgressSink, QualityGate, TaskContext,
    configuration::{self, BackendConfig, SettingsEdit},
    inspection::{inspect_subtitle, is_supported_subtitle_path},
    translation::{TranslationRequest, TranslationResult, translate},
};

use subbake_app::workspace::EpisodeSource;
#[derive(Clone)]
pub struct MediaInput {
    pub path: PathBuf,
    pub episode: Option<(String, PathBuf)>,
}
pub enum Command {
    Align(subbake_app::alignment::Request),
    Publish(Box<subbake_app::alignment::Review>),
    Revise(
        Box<subbake_app::proofreading::Revision>,
        crate::state::EditKind,
        crate::state::Change,
    ),
    Suggest(Box<subbake_app::proofreading::Suggestion>),
    Probe(MediaInput),
    Models(ModelAction, String),
    Directory(Option<PathBuf>, bool),
    Media(
        MediaInput,
        EpisodeSource,
        Box<subbake_app::transcription::TranscriptionSettings>,
    ),
    Load,
    Episode(Box<subbake_app::workspace::JobRequest>),
    Preview(PathBuf, Option<PathBuf>),
    Open(PathBuf),
    Translate(Box<TranslationRequest>),
    Save(PathBuf, Box<SettingsEdit>),
    Test(Box<BackendConfig>, configuration::ProbeKind),
    Reveal(Box<BackendConfig>),
}

pub enum Outcome {
    Aligned(Box<subbake_app::alignment::Review>),
    Published(PathBuf),
    Revised(
        crate::state::EditKind,
        crate::state::Change,
        subbake_app::inspection::QualityReport,
    ),
    Suggested(String),
    Models(Vec<ModelInstallState>),
    Tracks(MediaInput, Vec<EpisodeSource>),
    Imported(Box<Document>, bool, MediaInput, EpisodeSource),
    Series(Box<subbake_app::workspace::Workspace>),
    Episode(Box<subbake_app::workspace::JobResult>),
    Config(Box<Configuration>),
    Opened(Box<Document>),
    Confirm(Box<TranslationRequest>),
    Translated(Box<TranslationResult>),
    Connected(String, Option<Vec<String>>),
    Revealed(String),
}

impl Command {
    fn label(&self) -> &'static str {
        match self {
            Self::Align(_) => "Aligning subtitles",
            Self::Publish(_) => "Saving alignment",
            Self::Revise(..) => "Saving translation",
            Self::Suggest(_) => "Retranslating subtitle",
            Self::Directory(..) => "Checking model directory",
            Self::Models(action, _) => match action {
                ModelAction::Install => "Installing model",
                ModelAction::Verify => "Verifying model",
                ModelAction::List => "Checking models",
                ModelAction::Uninstall => "Removing model",
            },
            Self::Probe(_) => "Checking tracks",
            Self::Media(_, EpisodeSource::Text(..), _) => "Extracting subtitles",
            Self::Media(..) => "Transcribing",
            Self::Load => "Loading settings",
            Self::Episode(_) => "Processing episode",
            Self::Preview(..) | Self::Open(_) => "Checking subtitles",
            Self::Translate(_) => "Translating",
            Self::Save(..) => "Saving settings",
            Self::Reveal(_) => "Unlocking keyring",
            Self::Test(..) => "Testing connection",
        }
    }

    pub fn execute(self, cx: &TaskContext) -> AppResult<Outcome> {
        cx.cancellation.check()?;
        match self {
            Self::Align(r) => Ok(Outcome::Aligned(Box::new(subbake_app::alignment::analyze(
                r, cx,
            )?))),
            Self::Publish(r) => {
                subbake_app::alignment::apply(&r, None, cx)?;
                Ok(Outcome::Published(r.preview.output.clone()))
            }
            Self::Revise(edit, kind, change) => Ok(Outcome::Revised(
                kind,
                change,
                subbake_app::proofreading::save(*edit, cx)?,
            )),
            Self::Suggest(req) => Ok(Outcome::Suggested(subbake_app::proofreading::suggest(
                req.source,
                req.settings,
                cx,
            )?)),
            Self::Directory(path, external) => Ok(Outcome::Models(
                subbake_app::models::choose_directory(path, external, cx)?,
            )),
            Self::Models(action, name) => Ok(Outcome::Models(subbake_app::models::manage(
                action, &name, cx,
            )?)),
            Self::Probe(input) => {
                let tracks = subbake_app::workspace::media_tracks(&input.path)?;
                cx.cancellation.check()?;
                Ok(Outcome::Tracks(input, tracks))
            }
            Self::Media(input, track, settings) => {
                let output = if let Some((_, output)) = &input.episode {
                    let dir = output
                        .parent()
                        .ok_or_else(|| AppError::invalid_input("Invalid output directory"))?;
                    if dir.is_symlink() || dir.parent().is_some_and(|p| p.is_symlink()) {
                        return Err(AppError::invalid_input("Unsafe output directory"));
                    }
                    std::fs::create_dir_all(dir)?;
                    output.clone()
                } else {
                    input.path.with_extension("source.srt")
                };
                let coarse = subbake_app::workspace::extract_track(
                    input.path.canonicalize()?,
                    track.clone(),
                    &output,
                    *settings,
                    cx,
                )?;
                let Outcome::Opened(doc) = Command::Open(output).execute(cx)? else {
                    return Err(AppError::invalid_input("Invalid transcript"));
                };
                Ok(Outcome::Imported(doc, coarse, input, track))
            }
            Self::Load => {
                let path = configuration::config_path()?;
                let file = configuration::load(&path)?;
                Ok(Outcome::Config(Box::new(Configuration::new(path, file))))
            }
            Self::Save(path, change) => {
                let file = configuration::save(&path, *change)?;
                Ok(Outcome::Config(Box::new(Configuration::new(path, file))))
            }
            Self::Episode(job) => Ok(Outcome::Episode(Box::new(job.run(cx)?))),
            Self::Preview(path, output) => {
                let Outcome::Opened(mut d) = Command::Open(path).execute(cx)? else {
                    return Err(AppError::invalid_input("Expected subtitle"));
                };
                if let Some(path) = output {
                    d.load_output(&path, true)?
                }
                Ok(Outcome::Opened(d))
            }
            Self::Open(path) if path.is_dir() => Ok(Outcome::Series(Box::new(
                subbake_app::workspace::Workspace::open(&path, cx)?,
            ))),
            Self::Open(path) => {
                if !is_supported_subtitle_path(&path) || !path.is_file() {
                    return Err(AppError::invalid_input(
                        "Select one SRT, VTT, ASS, SSA, TTML, DFXP or TXT file",
                    ));
                }
                let input = inspect_subtitle(&path)?;
                cx.cancellation.check()?;
                Ok(Outcome::Opened(Box::new(Document {
                    flagged: input
                        .quality
                        .issues
                        .iter()
                        .map(|i| i.segment_id.clone())
                        .collect(),
                    input,
                    destination: None,
                    restored: None,
                    history: Default::default(),
                    saved: None,
                    result: None,
                })))
            }
            Self::Translate(request) => {
                if let Some(path) = &request.output_path
                    && !request.settings.translation.dry_run
                    && path.try_exists()?
                {
                    if path.canonicalize()? == request.input_path.canonicalize()? {
                        return Err(AppError::invalid_input(
                            "Choose an output other than the original file",
                        ));
                    }
                    if !request.overwrite {
                        return Ok(Outcome::Confirm(request));
                    }
                }
                Ok(Outcome::Translated(Box::new(translate(
                    *request,
                    QualityGate::Never,
                    cx,
                )?)))
            }
            Self::Reveal(config) => Ok(Outcome::Revealed(config.require_key()?)),
            Self::Test(config, kind) => {
                let start = std::time::Instant::now();
                let models = configuration::probe(*config, kind, cx)?;
                let status = match &models {
                    Some(m) if m.len() == 1 => {
                        format!("Connected · {} ms · 1 model", start.elapsed().as_millis())
                    }
                    Some(m) => format!(
                        "Connected · {} ms · {} models",
                        start.elapsed().as_millis(),
                        m.len()
                    ),
                    None => format!("Model responded · {} ms", start.elapsed().as_millis()),
                };
                Ok(Outcome::Connected(status, models))
            }
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Metrics {
    translation_start: Option<Instant>,
    translation_end: Option<Instant>,
    fresh: u64,
    remaining: u64,
    retries: u64,
}

pub struct TaskDetails {
    pub speed: Option<f64>,
    pub remaining: Option<Duration>,
    pub elapsed: Duration,
    pub retries: u64,
}

impl Metrics {
    fn observe(&mut self, event: &ProgressEvent, now: Instant) {
        if let Some(lines) = &event.translation {
            self.translation_start.get_or_insert(now);
            self.fresh = lines.segments_completed.saturating_sub(event.resumed);
            self.remaining = lines
                .segments_total
                .saturating_sub(lines.segments_completed);
            if self.remaining == 0 {
                self.translation_end = Some(now);
            }
        }
    }
    fn details(&self, started: Instant, now: Instant) -> TaskDetails {
        let elapsed = now.saturating_duration_since(started);
        let speed = self.translation_start.and_then(|first| {
            let seconds = self
                .translation_end
                .unwrap_or(now)
                .saturating_duration_since(first)
                .as_secs_f64();
            (self.fresh > 0 && seconds >= 0.5).then(|| self.fresh as f64 * 60. / seconds)
        });
        let remaining = speed.filter(|_| self.remaining > 0).and_then(|rate| {
            Duration::try_from_secs_f64((self.remaining as f64 * 60. / rate).ceil()).ok()
        });
        TaskDetails {
            speed,
            remaining,
            elapsed,
            retries: self.retries,
        }
    }
}

pub struct Active {
    started: Instant,
    metrics: Arc<Mutex<Metrics>>,
    pub subject: Option<String>,
    pub id: u64,
    pub label: &'static str,
    token: CancellationToken,
    pub cancelling: bool,
    pub translation: bool,
    pub suggesting: bool,
    pub progress: Option<ProgressEvent>,
}

impl Active {
    /// Attach a dashboard to a caller-owned command without changing its result or quality gate.
    pub fn monitor(cx: &mut TaskContext) -> (Self, Receiver<Update>) {
        let (tx, rx) = async_channel::bounded(1);
        let metrics = Arc::new(Mutex::new(Metrics::default()));
        let token = CancellationToken::default();
        cx.cancellation = cx.cancellation.clone().combined_with(&token.guard());
        cx.progress = Arc::new(Progress {
            tx,
            metrics: metrics.clone(),
        });
        (
            Self {
                id: 0,
                started: Instant::now(),
                metrics,
                subject: None,
                label: "Translating",
                token,
                cancelling: false,
                translation: true,
                suggesting: false,
                progress: None,
            },
            rx,
        )
    }

    pub fn start(id: u64, command: Command) -> std::io::Result<(Self, Receiver<Update>)> {
        let started = Instant::now();
        let subject = match &command {
            Command::Episode(job) => Some(job.episode.id.clone()),
            Command::Translate(req) => req
                .input_path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned()),
            _ => None,
        };
        let metrics = Arc::new(Mutex::new(Metrics::default()));
        let token = CancellationToken::default();
        let label = command.label();
        let suggesting = matches!(command, Command::Suggest(_));
        let translation = matches!(command, Command::Episode(_) | Command::Translate(_));
        let (tx, rx) = async_channel::bounded(1);
        // Capture the guard before dispatch so immediate cancellation is observed.
        let context = TaskContext {
            cancellation: token.guard(),
            progress: Arc::new(Progress {
                tx: tx.clone(),
                metrics: metrics.clone(),
            }),
        };
        std::thread::Builder::new()
            .name(format!("subbake-{id}"))
            .spawn(move || {
                let mut result = command.execute(&context);
                if let Ok(Outcome::Opened(doc)) = &mut result {
                    for bilingual in [false, true] {
                        if let Ok(path) = subbake_app::translation::default_translation_output_path(
                            &doc.input.document.path,
                            None,
                            bilingual,
                            None,
                            false,
                        ) && path.is_file()
                            && !path.is_symlink()
                            && doc.load_output(&path, true).is_ok()
                            && doc.restored.is_some()
                        {
                            break;
                        }
                    }
                }
                let _ = tx.force_send(Update::Finished(result));
            })?;
        Ok((
            Self {
                id,
                started,
                metrics,
                subject,
                label,
                suggesting,
                token,
                translation,
                cancelling: false,
                progress: None,
            },
            rx,
        ))
    }

    pub fn details(&self) -> TaskDetails {
        self.metrics
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .details(self.started, Instant::now())
    }
    pub fn cancel(&mut self) {
        self.cancelling = true;
        self.token.cancel();
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        self.token.cancel();
    }
}

pub enum Update {
    Progress(ProgressEvent),
    Finished(AppResult<Outcome>),
}

struct Progress {
    tx: Sender<Update>,
    metrics: Arc<Mutex<Metrics>>,
}
impl ProgressSink for Progress {
    fn emit(&self, event: ProgressEvent) {
        // Capture timing before the bounded channel coalesces progress events.
        self.metrics
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .observe(&event, Instant::now());
        let _ = self.tx.force_send(Update::Progress(event));
    }
    fn retry(&self) {
        self.metrics
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retries += 1;
    }
}

pub fn message(error: &AppError) -> String {
    // Raw TOML diagnostics and remote response bodies can contain credentials.
    match error {
        AppError::ConfigurationFile { .. } => {
            "Invalid configuration. Check your TOML settings.".into()
        }
        AppError::Authentication { .. } => {
            "Authentication failed. Check your API key and access permissions.".into()
        }
        AppError::ServiceRejected {
            status: Some(402), ..
        } => "Insufficient balance. Check billing.".into(),
        AppError::ServiceRejected {
            status: Some(404), ..
        } => "Model or endpoint not found. Check the host and model ID.".into(),
        AppError::ServiceRejected { status, .. } => {
            format!("Request rejected · HTTP {}", status.unwrap_or_default())
        }
        AppError::Transport { .. } => {
            "Connection failed. Check the service URL and network.".into()
        }
        AppError::Timeout { .. } => "Request timed out".into(),
        AppError::RateLimited { .. } => "Rate limited. Try again later.".into(),
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use subbake_app::translation::RuntimeReusePolicy;

    #[test]
    fn task_metrics_exclude_resumed_work_and_freeze_after_translation() {
        let t = Instant::now();
        let mut stats = Metrics::default();
        let mut e = ProgressEvent::running(
            subbake_app::TaskKind::Translation,
            "TRANSLATE",
            50,
            Some(100),
            subbake_app::ProgressUnit::Lines,
        );
        e.resumed = 50;
        let lines = e.translation.get_or_insert_default();
        lines.segments_completed = 50;
        lines.segments_total = 100;
        stats.observe(&e, t + Duration::from_secs(10));
        let initial = stats.details(t, t + Duration::from_secs(12));
        assert!(initial.speed.is_none() && initial.remaining.is_none());
        e.translation
            .as_mut()
            .expect("translation progress")
            .segments_completed = 70;
        stats.observe(&e, t + Duration::from_secs(30));
        let details = stats.details(t, t + Duration::from_secs(30));
        assert_eq!(details.speed, Some(60.));
        assert_eq!(details.elapsed, Duration::from_secs(30));
        assert_eq!(details.remaining, Some(Duration::from_secs(30)));
        e.translation
            .as_mut()
            .expect("translation progress")
            .segments_completed = 100;
        stats.observe(&e, t + Duration::from_secs(60));
        let reviewed = stats.details(t, t + Duration::from_secs(90));
        assert_eq!(reviewed.speed, Some(60.));
        assert!(reviewed.remaining.is_none());
    }
    #[test]
    fn retries_survive_coalescing_and_do_not_include_checkpoint_usage() {
        let (tx, _rx) = async_channel::bounded(1);
        let sink = Progress {
            tx,
            metrics: Default::default(),
        };
        let mut e = ProgressEvent::running(
            subbake_app::TaskKind::Translation,
            "TRANSLATE",
            0,
            None,
            subbake_app::ProgressUnit::Lines,
        );
        e.usage.retries = 8;
        sink.emit(e.clone());
        sink.retry();
        sink.retry();
        sink.emit(e);
        assert_eq!(sink.metrics.lock().expect("metrics").retries, 2);
    }
    #[test]
    fn worker_delivers_the_latest_progress_then_a_definitive_result() {
        let temp = tempfile::tempdir().expect("temp");
        let input = temp.path().join("test.txt");
        let output = temp.path().join("out.txt");
        fs::write(&input, "hello").expect("input");
        fs::write(&output, "keep me").expect("output");
        let request = TranslationRequest {
            input_path: input.clone(),
            output_path: Some(output.clone()),
            output_language_tag: None,
            overwrite: false,
            runtime_reuse: RuntimeReusePolicy::Configured,
            settings: configuration::ResolvedSettings::default(),
        };
        let task = TaskContext::default();
        let Ok(Outcome::Confirm(mut pending)) =
            Command::Translate(Box::new(request)).execute(&task)
        else {
            panic!("expected confirmation")
        };
        assert_eq!(fs::read_to_string(&output).expect("before"), "keep me");
        pending.overwrite = true;
        let mut same = pending.clone();
        same.output_path = Some(input);
        assert!(Command::Translate(same).execute(&task).is_err());
        let (active, updates) = Active::start(7, Command::Translate(pending)).expect("spawn");
        assert_eq!(active.id, 7);
        let result = loop {
            if let Update::Finished(result) = updates.recv_blocking().expect("worker event") {
                break result;
            }
        };
        assert!(matches!(result, Ok(Outcome::Translated(_))));
        assert!(
            fs::read_to_string(output)
                .expect("translated")
                .contains("[MOCK-ZH-HANS]")
        );
    }

    #[test]
    fn provider_errors_never_echo_response_text() {
        let secret = "secret-canary";
        for error in [
            AppError::Timeout {
                message: secret.into(),
            },
            AppError::Transport {
                message: secret.into(),
            },
            AppError::Authentication {
                message: secret.into(),
            },
            AppError::ServiceRejected {
                service: "test",
                status: Some(400),
                message: secret.into(),
            },
        ] {
            assert!(!message(&error).contains(secret));
        }
    }

    #[test]
    fn large_file_inspection_is_independent_of_configuration() {
        let temp = tempfile::tempdir().expect("temp");
        let path = temp.path().join("many.txt");
        fs::write(&path, "a short line\n".repeat(10_000)).expect("input");
        let Ok(Outcome::Opened(doc)) = Command::Open(path).execute(&TaskContext::default()) else {
            panic!("open")
        };
        assert_eq!(doc.input.document.segments.len(), 10_000);
        let bad = temp.path().join("bad.toml");
        fs::write(&bad, "api_key = 'secret-canary' invalid").expect("config");
        let error = configuration::load(&bad).expect_err("invalid");
        assert!(!message(&error).contains("secret-canary"));
    }
}
