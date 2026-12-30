use crate::{
    AppError, AppResult, QualityGate, TaskContext,
    configuration::ResolvedSettings,
    queue::{JobState, QueueSnapshot},
    translation::{RuntimeReusePolicy, TranslationRequest, TranslationResult, translate},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};
use subbake_adapters::{is_supported_subtitle_path, write_file_atomically};
pub type EpisodeId = String;
const OUTPUT: &str = "SubBake Output";
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^a-z0-9])(?:(?:s(\d{1,3})[ ._-]*e|(\d{1,3})x|ep?)[ ._-]*(\d{1,4})|第(\d{1,4})集)(?:[^0-9]|$)").expect("episode")
});
static SEASON: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:season[ ._-]*|s|第)(\d{1,3})(?:季)?$").expect("season"));
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum EpisodeSource {
    Media(PathBuf),
    Subtitle(PathBuf),
    Text(PathBuf, u32),
    Audio(PathBuf, u32),
}
impl EpisodeSource {
    fn supports(&self, selection: &Self) -> bool {
        match (self, selection) {
            (Self::Media(path), Self::Text(p, _) | Self::Audio(p, _)) => path == p,
            (Self::Media(_), _) => false,
            _ => self == selection,
        }
    }
    pub fn path(&self) -> &Path {
        match self {
            Self::Media(p) | Self::Subtitle(p) | Self::Text(p, _) | Self::Audio(p, _) => p,
        }
    }
    pub fn label(&self) -> String {
        match self {
            Self::Media(p) | Self::Subtitle(p) => p.display().to_string(),
            Self::Text(p, i) => format!("{} · subtitle #{i}", p.display()),
            Self::Audio(p, i) => format!("{} · audio #{i}", p.display()),
        }
    }
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Episode {
    #[serde(default)]
    pub revision: u32,
    #[serde(default)]
    pub approximate: bool,
    pub id: EpisodeId,
    pub season: u32,
    pub number: u32,
    pub choices: Vec<EpisodeSource>,
    pub source: Option<EpisodeSource>,
    pub state: JobState,
    pub output: Option<PathBuf>,
    pub original: Option<PathBuf>,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceSettings {
    pub auto_sync: bool,
    pub version: Option<u32>,
    pub speech: SpeechOptions,
    pub profile: Option<String>,
    pub source: Option<String>,
    pub target: Option<String>,
    pub mode: Option<crate::configuration::TranslationMode>,
    pub bilingual: Option<bool>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceSnapshot {
    pub episodes: Vec<Episode>,
    pub current: Option<EpisodeId>,
    pub queue: QueueSnapshot,
    pub collapsed: bool,
    pub agent: bool,
    pub left: u16,
    pub right: u16,
    pub scroll: BTreeMap<String, usize>,
}
pub struct Workspace {
    pub root: PathBuf,
    pub snapshot: WorkspaceSnapshot,
    pub settings: WorkspaceSettings,
    _lock: fs::File,
}
fn invalid(e: impl ToString) -> AppError {
    AppError::invalid_input(e.to_string())
}
fn discover(root: &Path, dir: &Path, files: &mut Vec<PathBuf>, cx: &TaskContext) -> AppResult<()> {
    for entry in fs::read_dir(dir)? {
        cx.cancellation.check()?;
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.starts_with('.')
            || name == "subbake output"
            || name.contains(".aligned.")
            || name.contains(".translated.")
            || name.contains(".bilingual.")
            || name.contains(".source.")
        {
            continue;
        }
        if kind.is_dir() {
            discover(root, &path, files, cx)?
        } else if kind.is_file()
            && (is_supported_subtitle_path(&path)
                || matches!(
                    name.rsplit('.').next(),
                    Some(
                        "mp4"
                            | "mkv"
                            | "webm"
                            | "mov"
                            | "m4v"
                            | "avi"
                            | "mp3"
                            | "wav"
                            | "flac"
                            | "m4a"
                            | "ogg"
                            | "aac"
                    )
                ))
        {
            files.push(path.strip_prefix(root).map_err(invalid)?.to_owned());
        }
    }
    Ok(())
}
fn identify(p: &Path) -> (u32, u32, String) {
    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
    let season = p
        .ancestors()
        .skip(1)
        .find_map(|a| SEASON.captures(a.file_name()?.to_str()?)?[1].parse().ok())
        .unwrap_or(1);
    if let Some(m) = NUMBER.captures(&stem) {
        let n = |i| m.get(i).and_then(|s| s.as_str().parse::<u32>().ok());
        let s = n(1).or_else(|| n(2)).unwrap_or(season);
        let e = n(3).or_else(|| n(4)).unwrap_or_default();
        return (s, e, format!("S{s:02}E{e:02}"));
    }
    let base = stem
        .rsplit_once('.')
        .filter(|(_, l)| {
            matches!(
                l.to_ascii_lowercase().as_str(),
                "en" | "ja" | "zh" | "zh-hans" | "zh-hant" | "ko" | "fr" | "de" | "es"
            )
        })
        .map_or(stem.as_ref(), |(b, _)| b);
    (
        season,
        base.parse().unwrap_or(u32::MAX),
        p.with_file_name(base).display().to_string(),
    )
}
pub fn media_tracks(p: &Path) -> AppResult<Vec<EpisodeSource>> {
    let out = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=index,codec_type,codec_name",
            "-of",
            "json",
        ])
        .arg(p.canonicalize()?)
        .output()?;
    if !out.status.success() {
        return Err(invalid("Could not inspect this media file"));
    }
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    Ok(data["streams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let index = u32::try_from(s["index"].as_u64()?).ok()?;
            match s["codec_type"].as_str()? {
                "audio" => Some(EpisodeSource::Audio(p.into(), index)),
                "subtitle"
                    if matches!(
                        s["codec_name"].as_str()?,
                        "subrip" | "ass" | "ssa" | "webvtt" | "mov_text" | "text"
                    ) =>
                {
                    Some(EpisodeSource::Text(p.into(), index))
                }
                _ => None,
            }
        })
        .collect())
}
fn read<T: for<'a> Deserialize<'a> + Default>(p: &Path) -> AppResult<T> {
    if !p.try_exists()? {
        return Ok(T::default());
    }
    let data = fs::read_to_string(p)?;
    if p.extension().is_some_and(|e| e == "toml") {
        toml::from_str(&data).map_err(invalid)
    } else {
        serde_json::from_str(&data).map_err(invalid)
    }
}
impl Workspace {
    pub fn open(root: &Path, cx: &TaskContext) -> AppResult<Self> {
        let root = root.canonicalize()?;
        let dir = root.join(".subbake");
        if dir.is_symlink() {
            return Err(invalid("Unsafe workspace state directory"));
        }
        fs::create_dir_all(&dir)?;
        let lock = fs::File::open(&dir)?;
        rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)
            .map_err(|_| invalid("Workspace already open"))?;
        let mut snapshot: WorkspaceSnapshot = read(&dir.join("workspace-state.json"))?;
        let mut settings: WorkspaceSettings = read(&dir.join("workspace.toml"))?;
        if settings.version.is_some_and(|v| v != 1) {
            return Err(invalid("Unsupported workspace version"));
        }
        settings.version = Some(1);
        let mut files = Vec::new();
        discover(&root, &root, &mut files, cx)?;
        files.sort();
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for path in files {
            groups.entry(identify(&path)).or_default().push(path);
        }
        let mut old: BTreeMap<_, _> = std::mem::take(&mut snapshot.episodes)
            .into_iter()
            .map(|e| (e.id.clone(), e))
            .collect();
        for ((season, number, id), paths) in groups {
            cx.cancellation.check()?;
            let mut choices = vec![];
            let mut videos = 0;

            for p in paths {
                if is_supported_subtitle_path(&p) {
                    choices.push(EpisodeSource::Subtitle(p))
                } else {
                    videos += 1;
                    choices.push(EpisodeSource::Media(p));
                }
            }
            choices.sort_by_key(|s| match s {
                EpisodeSource::Subtitle(_) => 0,
                EpisodeSource::Text(..) => 1,
                EpisodeSource::Audio(..) => 2,
                EpisodeSource::Media(_) => 3,
            });
            let mut ep = Episode {
                id: id.clone(),
                season,
                number,
                choices,
                ..Default::default()
            };
            if let Some(saved) = old.remove(&id)
                && let Some(selected) = saved.source.as_ref()
                && ep.choices.iter().any(|c| c.supports(selected))
            {
                ep.revision = saved.revision;
                ep.approximate = saved.approximate;
                ep.state = saved.state;
                ep.output = saved.output;
                ep.original = saved.original;
                ep.source = saved.source;
                for path in [&mut ep.output, &mut ep.original] {
                    if path.as_ref().is_some_and(|p| {
                        !p.starts_with(OUTPUT)
                            || !p
                                .components()
                                .all(|c| matches!(c, std::path::Component::Normal(_)))
                            || !root.join(p).is_file()
                            || !root
                                .join(p)
                                .canonicalize()
                                .is_ok_and(|path| path.starts_with(root.join(OUTPUT)))
                    }) {
                        *path = None;
                    }
                }
                if matches!(
                    ep.source,
                    Some(EpisodeSource::Audio(..) | EpisodeSource::Text(..))
                ) && ep.original.is_none()
                    && ep.output.is_none()
                {
                    ep.source = None;
                }
                if ep.state == JobState::Running
                    || ep.output.is_none() && ep.state == JobState::Completed
                {
                    ep.state = JobState::Pending;
                }
            } else if videos <= 1
                && let Some(first) = ep.choices.first()
                && matches!(first, EpisodeSource::Subtitle(_))
                && ep.choices.get(1).is_none_or(|next| {
                    std::mem::discriminant(first) != std::mem::discriminant(next)
                })
            {
                ep.source = Some(first.clone());
            }
            snapshot.episodes.push(ep);
        }
        snapshot.queue.recover();
        snapshot.queue.pending.retain(|id| {
            snapshot
                .episodes
                .iter()
                .any(|e| e.id == *id && e.source.is_some() && e.state != JobState::Completed)
        });
        if !snapshot
            .episodes
            .iter()
            .any(|e| Some(&e.id) == snapshot.current.as_ref())
        {
            snapshot.current = snapshot.episodes.first().map(|e| e.id.clone())
        }
        Ok(Self {
            root,
            snapshot,
            settings,
            _lock: lock,
        })
    }
    pub fn save(&self) -> AppResult<()> {
        let dir = self.root.join(".subbake");
        if dir.is_symlink() {
            return Err(invalid("Workspace state directory changed"));
        }
        write_file_atomically(
            &dir.join("workspace.toml"),
            toml::to_string(&self.settings).map_err(invalid)?.as_bytes(),
        )?;
        write_file_atomically(
            &dir.join("workspace-state.json"),
            &serde_json::to_vec(&self.snapshot).map_err(invalid)?,
        )
    }
}
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechOptions {
    pub model: Option<String>,
    pub device: Option<String>,
    pub approximate: bool,
}
impl SpeechOptions {
    pub fn apply(&self, s: &mut crate::transcription::TranscriptionSettings) {
        if let Some(model) = &self.model {
            s.model = Some(model.clone());
        }
        if let Some(device) = &self.device {
            s.device = device.clone();
        }
        s.approximate = self.approximate;
    }
}
impl Episode {
    fn output_stem(&self) -> String {
        let mut name = self.id.replace('/', " - ");
        if self.revision > 0 {
            name.push_str(&format!(".r{}", self.revision))
        }
        name
    }
    pub fn transcript_path(&self, root: &Path) -> PathBuf {
        root.join(OUTPUT)
            .join(format!("Season {:02}", self.season))
            .join(format!("{}.source.srt", self.output_stem()))
    }
}
pub struct JobResult {
    pub original: PathBuf,
    pub translation: TranslationResult,
    pub approximate: bool,
}
pub struct JobRequest {
    pub auto_sync: bool,
    pub speech: SpeechOptions,
    pub root: PathBuf,
    pub episode: Episode,
    pub settings: ResolvedSettings,
}
pub fn extract_track(
    input: PathBuf,
    track: EpisodeSource,
    final_path: &Path,
    settings: crate::transcription::TranscriptionSettings,
    cx: &TaskContext,
) -> AppResult<bool> {
    cx.cancellation.check()?;
    let mut approximate = false;
    let dir = final_path
        .parent()
        .ok_or_else(|| invalid("Missing output folder"))?;
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let temp = tempfile::tempdir_in(dir)?;
    let dest = temp.path().join("source.srt");
    let (idx, audio) = match &track {
        EpisodeSource::Text(_, i) => (i, false),
        EpisodeSource::Audio(_, i) => (i, true),
        _ => return Err(invalid("Choose a media track")),
    };
    let extracted = if audio {
        temp.path().join("track.wav")
    } else {
        dest.clone()
    };
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args(["-nostdin", "-v", "error", "-i"])
        .arg(input)
        .arg("-map")
        .arg(format!("0:{idx}"));
    if audio {
        cmd.args(["-ar", "16000", "-ac", "1"]);
    }
    let mut child = cmd.arg(&extracted).spawn()?;
    loop {
        if cx.cancellation.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::Cancelled);
        }
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(invalid("Track extraction failed"));
            }
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    if audio {
        let transcript = crate::transcription::transcribe(
            crate::transcription::TranscriptionRequest {
                media_path: extracted,
                output_path: Some(dest.clone()),
                overwrite: false,
                settings,
            },
            QualityGate::Never,
            cx,
        )?;
        approximate = transcript.report.fallback_count() > 0;
    }
    cx.cancellation.check()?;
    if final_path.is_symlink() {
        return Err(invalid("Unsafe transcript path"));
    }
    if final_path.exists() {
        if fs::read(&dest)? != fs::read(final_path)? {
            return Err(invalid("Conflicting source output"));
        }
    } else {
        fs::hard_link(dest, final_path)?
    }

    Ok(approximate)
}
impl JobRequest {
    pub fn run(mut self, cx: &TaskContext) -> AppResult<JobResult> {
        let mut approximate = false;
        let name = self.episode.output_stem();
        let source = self
            .episode
            .source
            .ok_or_else(|| invalid("Select a source first"))?;
        if !self.episode.choices.iter().any(|c| c.supports(&source)) {
            return Err(invalid("Unknown episode source"));
        }
        let input = self.root.join(source.path());
        if !input.canonicalize()?.starts_with(&self.root) {
            return Err(invalid("Source outside workspace"));
        }
        let dir = self
            .root
            .join(OUTPUT)
            .join(format!("Season {:02}", self.episode.season));
        if dir.is_symlink() || self.root.join(OUTPUT).is_symlink() {
            return Err(invalid("Unsafe output directory"));
        }
        fs::create_dir_all(&dir)?;
        let runtime = self
            .root
            .join(".subbake")
            .join(format!("season-{}", self.episode.season));
        if self.root.join(".subbake").is_symlink() || runtime.is_symlink() {
            return Err(invalid("Unsafe runtime directory"));
        }
        self.settings.storage.runtime_dir = Some(runtime);
        let glossary = self
            .root
            .join(".subbake/glossary")
            .join(format!("season-{}.json", self.episode.season));
        if glossary.is_file() && glossary.canonicalize()?.starts_with(&self.root) {
            self.settings.storage.glossary_path = Some(glossary);
        }
        let original = match source {
            EpisodeSource::Subtitle(_) if self.auto_sync => {
                let mut media = self.episode.choices.iter().filter_map(|s| {
                    if let EpisodeSource::Media(p) = s {
                        Some(self.root.join(p))
                    } else {
                        None
                    }
                });
                let path = media
                    .next()
                    .ok_or_else(|| invalid("Sync requires matching media"))?;
                if media.next().is_some() || !path.canonicalize()?.starts_with(&self.root) {
                    return Err(invalid("Review ambiguous media before syncing"));
                }
                let target = dir.join(format!(
                    "{name}.aligned.{}",
                    input
                        .extension()
                        .and_then(|e| e.to_str())
                        .ok_or_else(|| invalid("Missing subtitle extension"))?
                ));
                let review =
                    crate::alignment::analyze(crate::alignment::Request::sync(input, path), cx)?;
                if review.decisions.contains(&None) {
                    return Err(invalid("Timing needs review in F7 before translation"));
                }
                if target.try_exists()? {
                    if target.is_symlink() || fs::read(&target)? != review.render()?.0.as_bytes() {
                        return Err(invalid(
                            "Existing alignment differs. Review before retrying.",
                        ));
                    }
                } else {
                    crate::alignment::apply(&review, Some(&target), cx)?;
                }
                target
            }
            EpisodeSource::Subtitle(_) => input,
            track => {
                let final_path = dir.join(format!("{name}.source.srt"));
                if self
                    .episode
                    .original
                    .as_ref()
                    .is_some_and(|rel| self.root.join(rel) == final_path)
                    && final_path.is_file()
                    && !final_path.is_symlink()
                {
                    approximate = self.episode.approximate;
                } else {
                    let mut settings = crate::transcription::TranscriptionSettings::default();
                    crate::transcription::apply_asr_configuration(&mut settings, &self.settings);
                    self.speech.apply(&mut settings);
                    if self.episode.revision > 0 {
                        settings.resume = false;
                        settings.use_cache = false;
                    }
                    approximate = extract_track(input, track, &final_path, settings, cx)?;
                }
                final_path
            }
        };
        let suffix = if self.settings.output.bilingual {
            "bilingual"
        } else {
            &self.settings.translation.target_language
        };
        if suffix.contains('/') {
            return Err(invalid("Invalid language"));
        }
        let ext = self.settings.output_format().unwrap_or_else(|| {
            original
                .extension()
                .and_then(|x| x.to_str())
                .unwrap_or("srt")
        });
        let output = dir.join(format!("{name}.{suffix}.{ext}"));
        if output.is_symlink() || output.try_exists()? {
            return Err(invalid("Output already exists. Move it before retrying."));
        }
        let result = translate(
            TranslationRequest {
                input_path: original.clone(),
                output_path: Some(output),
                output_language_tag: None,
                overwrite: false,
                runtime_reuse: RuntimeReusePolicy::Configured,
                settings: self.settings,
            },
            QualityGate::Never,
            cx,
        )?;
        Ok(JobResult {
            original,
            translation: result,
            approximate,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_does_not_select_media_for_extraction() -> AppResult<()> {
        let tmp = tempfile::tempdir()?;
        fs::write(tmp.path().join("E1.mkv"), b"not media")?;
        let w = Workspace::open(tmp.path(), &TaskContext::default())?;
        let ep = &w.snapshot.episodes[0];
        assert!(matches!(ep.choices.as_slice(), [EpisodeSource::Media(_)]));
        assert!(ep.source.is_none());
        assert!(!tmp.path().join(OUTPUT).exists());
        Ok(())
    }
    #[test]
    fn restored_track_requires_a_confirmed_transcript() -> AppResult<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let path = PathBuf::from("S01E01.mkv");
        fs::write(root.join(&path), b"")?;
        let cx = TaskContext::default();
        let mut w = Workspace::open(root, &cx)?;
        let ep = &mut w.snapshot.episodes[0];
        let out = ep.transcript_path(root);
        fs::create_dir_all(root.join("SubBake Output/Season 01"))?;
        fs::write(&out, b"saved")?;
        ep.source = Some(EpisodeSource::Text(path, 1));
        ep.original = Some(out.strip_prefix(root).map_err(invalid)?.to_owned());
        w.save()?;
        drop(w);
        let w = Workspace::open(root, &cx)?;
        assert!(matches!(
            w.snapshot.episodes[0].source,
            Some(EpisodeSource::Text(_, 1))
        ));
        drop(w);
        fs::remove_file(out)?;
        let w = Workspace::open(root, &cx)?;
        assert!(w.snapshot.episodes[0].source.is_none());
        Ok(())
    }
    #[test]
    fn discover_lock_move_and_recover() -> AppResult<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("series");
        for (s, count) in [(1, 12), (2, 24)] {
            let dir = root.join(format!("Season {s}"));
            fs::create_dir_all(&dir)?;
            for e in 1..=count {
                fs::write(dir.join(format!("E{e}.en.srt")), "")?;
            }
        }
        fs::write(root.join("S01E01.ja.srt"), "")?;
        fs::write(root.join("S01E90.translated.srt"), "")?;
        fs::write(root.join("S01E89.aligned.srt"), "")?;
        fs::create_dir(root.join(OUTPUT))?;
        fs::write(root.join(OUTPUT).join("S01E88.srt"), "")?;
        let cx = TaskContext::default();
        let mut w = Workspace::open(&root, &cx)?;
        assert!(Workspace::open(&root, &cx).is_err());
        assert_eq!(w.snapshot.episodes.len(), 36);
        assert!(w.snapshot.episodes[0].source.is_none());
        assert_eq!(w.snapshot.episodes[9].id, "S01E10");
        assert_eq!(w.snapshot.episodes[35].id, "S02E24");
        let q = &mut w.snapshot.queue;
        for id in ["S01E02", "S01E03", "S01E02"] {
            q.add(id.into())
        }
        q.prioritize("S01E03");
        q.enabled = true;
        assert_eq!(q.start_next().as_deref(), Some("S01E03"));
        w.save()?;
        drop(w);
        let moved = tmp.path().join("moved");
        fs::rename(root, &moved)?;
        let w = Workspace::open(&moved, &cx)?;
        assert_eq!(w.snapshot.queue.pending, ["S01E03", "S01E02"]);
        assert!(!w.snapshot.queue.enabled);
        Ok(())
    }
    #[test]
    fn mock_job_protects_sources_and_published_outputs() -> AppResult<()> {
        let tmp = tempfile::tempdir()?;
        let source = tmp.path().join("S02E01.en.srt");
        let content = "1\n00:00:01,000 --> 00:00:03,000\nHello!\n";
        fs::write(&source, content)?;
        let cx = TaskContext::default();
        let w = Workspace::open(tmp.path(), &cx)?;
        let settings = crate::configuration::ConfigFile::parse("version = 4")?
            .resolve(None, Default::default())?
            .0;
        let job = || JobRequest {
            auto_sync: false,
            speech: SpeechOptions::default(),
            root: w.root.clone(),
            episode: w.snapshot.episodes[0].clone(),
            settings: settings.clone(),
        };
        let output = job()
            .run(&cx)?
            .translation
            .outcome
            .output_path
            .expect("published");
        assert!(output.starts_with(w.root.join("SubBake Output/Season 02")));
        assert!(fs::read_to_string(&output)?.contains("MOCK"));
        fs::write(&output, "protected")?;
        assert!(job().run(&cx).is_err());
        let mut redo = job();
        redo.episode.revision = 1;
        let new_path = redo
            .run(&cx)?
            .translation
            .outcome
            .output_path
            .expect("revision");
        assert_ne!(new_path, output);
        assert_eq!(fs::read_to_string(output)?, "protected");
        assert_eq!(fs::read_to_string(source)?, content);
        Ok(())
    }
    #[test]
    fn mock_season_survives_restart_with_personal_names() -> AppResult<()> {
        let dir = tempfile::tempdir()?;
        let fixture = include_str!("../../subbake-core/tests/fixtures/duck_and_cover_excerpt.srt");
        for i in 1..=12 {
            fs::write(dir.path().join(format!("S01E{i}.srt")), fixture)?;
        }
        let cx = TaskContext::default();
        let mut w = Workspace::open(dir.path(), &cx)?;
        let settings = ResolvedSettings::default();
        for e in &w.snapshot.episodes {
            w.snapshot.queue.add(e.id.clone());
        }
        w.snapshot.queue.enabled = true;
        for i in 0..12 {
            let e = &mut w.snapshot.episodes[i];
            assert_eq!(w.snapshot.queue.start_next().as_ref(), Some(&e.id));
            let job = JobRequest {
                auto_sync: false,
                root: w.root.clone(),
                episode: e.clone(),
                settings: settings.clone(),
                speech: SpeechOptions::default(),
            };
            let result = job.run(&cx)?;
            assert_eq!(fs::read_to_string(result.original)?, fixture);
            let output = result.translation.outcome.output_path.expect("output");
            assert_eq!(
                crate::inspection::inspect_subtitle(&output)?
                    .document
                    .segments
                    .len(),
                8
            );
            e.output = Some(output.strip_prefix(&w.root).expect("relative").into());
            e.state = JobState::Completed;
            w.snapshot.queue.running = None;
            w.save()?;
            if i == 4 {
                drop(w);
                w = Workspace::open(dir.path(), &cx)?;
                assert!(!w.snapshot.queue.enabled);
                assert_eq!(w.snapshot.queue.pending.len(), 7);
                w.snapshot.queue.enabled = true;
            }
        }
        assert!(
            w.snapshot
                .episodes
                .iter()
                .all(|e| e.state == JobState::Completed)
        );
        let report = crate::inspection::inspect_season(&w.root, &w.snapshot.episodes, 1)?;
        assert_eq!(report.summary.segments, 96);
        assert_eq!(report.summary.translated, 12);
        assert_eq!(report.files[1].source_path, "S01E2.srt");
        Ok(())
    }
    #[test]
    fn numbering() {
        for p in ["S01E03.mkv", "1x03.srt", "EP03.srt", "第03集.ass", "E3.srt"] {
            assert_eq!(identify(Path::new(p)).2, "S01E03")
        }
    }
}
