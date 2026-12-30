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
