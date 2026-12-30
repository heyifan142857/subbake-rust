//! Alignment previews are immutable snapshots. Decisions belong to a review session.
use crate::{AppError, AppResult, TaskContext};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use subbake_adapters::{
    fs::write_file_with_policy,
    transcription::alignment::{Audio, force},
};
pub use subbake_core::alignment::{TimeSpan, TimingChange, clock};
use subbake_core::{
    QualityPolicy, QualityReport,
    alignment::{
        self,
        sync::{SyncFit, synchronize},
    },
    formats::parse_document_text,
    inspect_quality,
    transcription::RecognitionToken,
};

#[derive(Debug, Clone)]
pub enum Mode {
    Shift { offset_ms: i64, scale: f64 },
    Reference,
    AutoSync,
    Forced { language: String, device: String },
}
#[derive(Debug, Clone)]
pub struct Request {
    pub subtitle: PathBuf,
    pub media: Option<PathBuf>,
    pub mode: Mode,
}
impl Request {
    pub fn shift(subtitle: PathBuf, offset_ms: i64) -> Self {
        Self {
            subtitle,
            media: None,
            mode: Mode::Shift {
                offset_ms,
                scale: 1.,
            },
        }
    }
    pub fn sync(subtitle: PathBuf, media: PathBuf) -> Self {
        Self {
            subtitle,
            media: Some(media),
            mode: Mode::AutoSync,
        }
    }
}
#[derive(Serialize)]
pub struct Preview {
    pub source: PathBuf,
    pub output: PathBuf,
    pub changes: Vec<TimingChange>,
    pub fit: Option<SyncFit>,
    pub words: Vec<Vec<RecognitionToken>>,
    #[serde(skip)]
    raw: String,
    #[serde(skip)]
    pub audio: Option<Audio>,
}
#[derive(Clone)]
pub struct Review {
    pub preview: Arc<Preview>,
    pub decisions: Vec<Option<TimeSpan>>,
    undo: Vec<Vec<(usize, Option<TimeSpan>)>>,
}
#[derive(Serialize)]
pub struct Report {
    pub accepted: usize,
    pub flagged: usize,
    pub quality: QualityReport,
    pub output: Option<PathBuf>,
}
pub fn destination(path: &Path) -> PathBuf {
    let mut name = path.file_stem().unwrap_or_default().to_owned();
    name.push(".aligned.");
    name.push(path.extension().unwrap_or_default());
    path.with_file_name(name)
}
pub fn analyze(req: Request, cx: &TaskContext) -> AppResult<Review> {
    cx.cancellation.check()?;
    let raw = fs::read_to_string(&req.subtitle)?;
    let doc = parse_document_text(&req.subtitle, &raw, None)?;
    let mut changes = alignment::timeline(&doc)?;
    let mut audio = None;
    let mut fit = None;
    let mut words = vec![];
    match req.mode {
        Mode::Shift { offset_ms, scale } => {
            if !scale.is_finite() || !(0.25..=4.).contains(&scale) {
                return Err(AppError::invalid_input("Scale must be between 0.25 and 4"));
            }
            alignment::shift(&mut changes, offset_ms, scale)
        }
        Mode::Reference => {
            let path = req
                .media
                .ok_or_else(|| AppError::invalid_input("Select a timed reference subtitle"))?;
            let reference = parse_document_text(&path, &fs::read_to_string(&path)?, None)?;
            alignment::reference::transfer(&doc, &reference, &mut changes, &cx.cancellation)?;
        }
        mode => {
            let media = req
                .media
                .ok_or_else(|| AppError::invalid_input("Select a media file"))?;
            let track = Audio::open(&media, &cx.cancellation, &cx.progress)?;
            if let Mode::Forced { language, device } = mode {
                words = force(
                    &track,
                    &doc.segments,
                    &mut changes,
                    &language,
                    &device,
                    &cx.cancellation,
                    &cx.progress,
                )?;
            } else {
                fit = Some(synchronize(
                    &mut changes,
                    &track.activity,
                    &cx.cancellation,
                )?);
            }
            audio = Some(track)
        }
    }
    alignment::constrain(&mut changes, &doc.format);
    protect_skipped_neighbors(&mut changes);
    let decisions = changes
        .iter()
        .map(|r| r.safe().then_some(r.aligned))
        .collect();
    Ok(Review {
        decisions,
        undo: vec![],
        preview: Arc::new(Preview {
            source: req.subtitle.clone(),
            output: destination(&req.subtitle),
            raw,
            changes,
            fit,
            words,
            audio,
        }),
    })
}
impl Review {
    pub fn toggle(&mut self, i: usize) {
        if let Some(v) = self.decisions.get(i) {
            let new = if v.is_some() {
                None
            } else {
                Some(self.preview.changes[i].aligned)
            };
            self.set(i, new)
        }
    }
    pub fn set(&mut self, i: usize, time: Option<TimeSpan>) {
        if let Some(v) = self.decisions.get_mut(i) {
            self.undo.push(vec![(i, *v)]);
            *v = time
        }
    }
    pub fn adjust(&mut self, i: usize, left: i64, right: i64) {
        if let Some(r) = self.preview.changes.get(i) {
            let time = self.decisions[i].unwrap_or(r.aligned);
            let start_ms = time.start_ms.saturating_add_signed(left);
            // Moving a whole cue against the origin must preserve its duration.
            let end_ms = if left == right {
                start_ms.saturating_add(time.end_ms.saturating_sub(time.start_ms))
            } else {
                time.end_ms.saturating_add_signed(right)
            };
            if start_ms < end_ms {
                self.set(i, Some(TimeSpan { start_ms, end_ms }))
            }
        }
    }
    pub fn undo(&mut self) {
        if let Some(batch) = self.undo.pop() {
            for (i, v) in batch {
                self.decisions[i] = v
            }
        }
    }
    pub fn select(&mut self, all: bool) {
        self.undo
            .push(self.decisions.iter().copied().enumerate().collect());
        self.decisions = self
            .preview
            .changes
            .iter()
            .map(|r| (all || r.safe()).then_some(r.aligned))
            .collect();
    }
    pub fn render(&self) -> AppResult<(String, Report)> {
        let p = &self.preview;
        let doc = parse_document_text(&p.source, &p.raw, None)?;
        let mut rows = p.changes.clone();
        for (r, v) in rows.iter_mut().zip(&self.decisions) {
            r.aligned = v.unwrap_or(r.original);
            r.warnings.clear()
        }
        alignment::constrain(&mut rows, &doc.format);
        if rows.iter().any(|r| !r.safe()) {
            return Err(AppError::invalid_input(
                "Selection would introduce overlap or invalid timing. Review adjacent cues.",
            ));
        }
        let times = rows.iter().map(|r| r.aligned).collect::<Vec<_>>();
        let text = alignment::render(&doc, &p.raw, &times)?;
        let quality = inspect_quality(
            &parse_document_text(&p.source, &text, None)?,
            QualityPolicy::default(),
        );
        Ok((
            text,
            Report {
                quality,
                accepted: self.decisions.iter().flatten().count(),
                flagged: p.changes.iter().filter(|r| !r.safe()).count(),
                output: None,
            },
        ))
    }
}
pub fn apply(review: &Review, output: Option<&Path>, cx: &TaskContext) -> AppResult<Report> {
    let p = &review.preview;
    let path = output.unwrap_or(&p.output);
    if path.extension() != p.source.extension() || path.exists() || path.is_symlink() {
        return Err(AppError::invalid_input(
            "Choose a new output with the input extension",
        ));
    }
    let (text, mut report) = review.render()?;
    if report.accepted == 0 {
        return Err(AppError::invalid_input(
            "No changes accepted. Review unmatched cues first.",
        ));
    }
    if fs::read(&p.source)? != p.raw.as_bytes() {
        return Err(AppError::invalid_input("Source changed. Analyze again."));
    }
    cx.cancellation.check()?;
    write_file_with_policy(path, text.as_bytes(), None, false)?;
    report.output = Some(path.to_owned());
    Ok(report)
}
#[test]
fn alignment_protects_source() -> AppResult<()> {
    let tmp = tempfile::tempdir()?;
    let p = tmp.path().join("a.srt");
    fs::write(&p, "1\n00:00:01,000 --> 00:00:02,000\nHello.\n")?;
    let cx = TaskContext::default();
    let mut r = analyze(Request::shift(p.clone(), 350), &cx)?;
    r.adjust(0, -2000, -2000);
    assert_eq!(
        r.decisions[0],
        Some(TimeSpan {
            start_ms: 0,
            end_ms: 1000
        })
    );
    r.undo();
    r.adjust(0, 100, 100);
    r.undo();
    apply(&r, None, &cx)?;
    assert!(fs::read_to_string(destination(&p))?.contains("01,350"));
    assert!(apply(&r, None, &cx).is_err());
    fs::write(&p, "changed")?;
    assert!(apply(&r, Some(&tmp.path().join("x.srt")), &cx).is_err());
    Ok(())
}

#[test]
fn bilingual_reference_keeps_target_words_and_flags_splits() -> AppResult<()> {
    let tmp = tempfile::tempdir()?;
    let subtitle = tmp.path().join("zh.srt");
    let reference = tmp.path().join("en.srt");
    fs::write(
        &subtitle,
        "1\n00:00:01,000 --> 00:00:02,000\n你好\n\n2\n00:00:02,000 --> 00:00:03,000\n世界\n",
    )?;
    let run = || {
        analyze(
            Request {
                subtitle: subtitle.clone(),
                media: Some(reference.clone()),
                mode: Mode::Reference,
            },
            &TaskContext::default(),
        )
    };
    fs::write(
        &reference,
        "1\n00:00:01,500 --> 00:00:02,500\nHello\n\n2\n00:00:02,500 --> 00:00:03,500\nworld\n",
    )?;
    let (out, report) = run()?.render()?;
    assert!(out.contains("01,500") && out.contains("你好") && report.accepted == 2);
    fs::write(
        &reference,
        "1\n00:00:01,000 --> 00:00:03,000\nHello world\n",
    )?;
    assert_eq!(run()?.decisions, vec![None, None]);
    Ok(())
}

// Skipping one uncertain cue can create a conflict with a previously safe
// neighbour. Propagate the warning until the default subset is exportable.
fn protect_skipped_neighbors(rows: &mut [TimingChange]) {
    let mut pending: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| (!r.safe()).then_some(i))
        .collect();
    while let Some(i) = pending.pop() {
        for j in [i.checked_sub(1), Some(i + 1)].into_iter().flatten() {
            if j >= rows.len() || !rows[j].safe() {
                continue;
            }
            let before = rows[i.min(j)].original;
            let after = rows[i.max(j)].original;
            if before.end_ms > after.start_ms {
                continue;
            }
            let fixed = rows[i].original;
            let proposed = rows[j].aligned;
            if (j < i && proposed.end_ms > fixed.start_ms)
                || (j > i && proposed.start_ms < fixed.end_ms)
            {
                rows[j]
                    .warnings
                    .push("Review with adjacent skipped cue".into());
                pending.push(j);
            }
        }
    }
}

#[test]
fn skipped_cues_propagate_conflicts() -> AppResult<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("adjacent.srt");
    std::fs::write(
        &path,
        "1\n00:00:00,050 --> 00:00:01,000\nFirst\n\n2\n00:00:01,010 --> 00:00:02,000\nNext\n",
    )?;
    let r = analyze(Request::shift(path, -100), &TaskContext::default())?;
    assert_eq!(r.render()?.1.flagged, 2);
    Ok(())
}
