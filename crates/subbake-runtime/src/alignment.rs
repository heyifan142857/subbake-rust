//! Shared interactive timeline. Keep audio and undo history alive while hidden.
use std::process::{Child, Command};
use subbake_app::alignment::{Mode, Review, TimeSpan};
#[derive(Default)]
pub struct Panel {
    pub visible: bool,
    pub review: Option<Box<Review>>,
    pub index: usize,
    pub zoom: u32,
    language: usize,
    player: Option<Child>,
}
const LANGS: [&str; 11] = [
    "en", "zh", "ja", "ko", "de", "es", "fr", "it", "pt", "ru", "yue",
];
impl Panel {
    pub fn language(&self) -> &str {
        LANGS[self.language]
    }
    pub fn next_language(&mut self) {
        self.language = (self.language + 1) % LANGS.len()
    }
    pub fn forced(&self) -> Mode {
        Mode::Forced {
            language: self.language().into(),
            device: "auto".into(),
        }
    }
    pub fn open(&mut self, r: Box<Review>, index: usize) {
        self.stop();
        self.visible = true;
        self.index = index.min(r.decisions.len().saturating_sub(1));
        self.review = Some(r);
    }
    pub fn step(&mut self, n: isize) {
        if let Some(r) = &self.review {
            self.index = self
                .index
                .saturating_add_signed(n)
                .min(r.decisions.len().saturating_sub(1))
        }
    }
    pub fn time(&self) -> Option<TimeSpan> {
        let r = self.review.as_ref()?;
        Some(
            r.decisions
                .get(self.index)?
                .unwrap_or(r.preview.changes[self.index].aligned),
        )
    }
    pub fn stop(&mut self) {
        if let Some(mut p) = self.player.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
    }
    pub fn play(&mut self) -> std::io::Result<()> {
        self.stop();
        if let Some(t) = self.time()
            && let Some(a) = self.review.as_ref().and_then(|r| r.preview.audio.as_ref())
        {
            self.player = Some(
                Command::new("ffplay")
                    .args([
                        "-nodisp",
                        "-autoexit",
                        "-loglevel",
                        "quiet",
                        "-ss",
                        &(t.start_ms.saturating_add_signed(-a.activity.origin) as f64 / 1000.)
                            .to_string(),
                        "-t",
                        &((t.end_ms - t.start_ms) as f64 / 1000.).to_string(),
                    ])
                    .arg(a.path())
                    .spawn()?,
            );
        }
        Ok(())
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.stop()
    }
}

impl Panel {
    pub fn snapshot(&self) -> Option<String> {
        use std::hash::{Hash, Hasher};
        let r = self.review.as_ref()?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        r.preview.source.hash(&mut h);
        for (row, d) in r.preview.changes.iter().zip(&r.decisions) {
            (
                row.original.start_ms,
                row.original.end_ms,
                row.aligned.start_ms,
                row.aligned.end_ms,
                &row.warnings,
                d.as_ref().map(|t| (t.start_ms, t.end_ms)),
            )
                .hash(&mut h)
        }
        let mut s = format!(
            "Preview {} · {} cues · {} flagged · fit {:?}",
            h.finish(),
            r.decisions.len(),
            r.preview.changes.iter().filter(|c| !c.safe()).count(),
            r.preview.fit
        );
        for (i, c) in r
            .preview
            .changes
            .iter()
            .enumerate()
            .skip(self.index.saturating_sub(10))
            .take(24)
        {
            s.push_str(&format!(
                "\n#{} {}-{} to {}-{} ms {:?}",
                i + 1,
                c.original.start_ms,
                c.original.end_ms,
                c.aligned.start_ms,
                c.aligned.end_ms,
                c.warnings
            ))
        }
        Some(s)
    }
    pub fn confirm(&mut self, s: Option<String>) -> Result<(), &'static str> {
        if s.is_none() || s != self.snapshot() {
            return Err("Timing preview changed. Request a new review.");
        }
        let Some(r) = &mut self.review else {
            return Err("Missing review");
        };
        r.select(false);
        self.visible = true;
        Ok(())
    }
}

#[test]
fn suggestions_detect_stale_review_and_undo_as_one_action() -> subbake_app::AppResult<()> {
    use subbake_app::{
        TaskContext,
        alignment::{Request, analyze},
    };
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("episode.srt");
    std::fs::write(&path, "1\n00:00:01,000 --> 00:00:02,000\nHello\n")?;
    let mut panel = Panel::default();
    panel.open(
        Box::new(analyze(Request::shift(path, 100), &TaskContext::default())?),
        0,
    );
    let old = panel.snapshot();
    panel.review.as_mut().expect("review").adjust(0, 50, 50);
    assert!(panel.confirm(old).is_err());
    panel.confirm(panel.snapshot()).expect("apply");
    assert_eq!(panel.time().expect("cue").start_ms, 1100);
    panel.review.as_mut().expect("review").undo();
    assert_eq!(panel.time().expect("cue").start_ms, 1150);
    Ok(())
}
