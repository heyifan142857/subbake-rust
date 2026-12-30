use super::*;
use std::collections::BTreeSet;
use subbake_app::{
    queue::JobState,
    workspace::{EpisodeSource as Source, Workspace},
};
use subbake_runtime::{
    scheduler::{self, Scope},
    tasks::{MediaInput, TaskDetails},
};

#[derive(Default)]
pub(super) struct Browser {
    pub series: Option<Box<Workspace>>,
    pub visible: bool,
    at: usize,
    marked: BTreeSet<String>,
    pub tracks: Option<(MediaInput, Vec<Source>)>,
}
impl Browser {
    pub fn draw(
        &self,
        f: &mut Frame,
        a: Rect,
        d: Option<TaskDetails>,
        prompt: Option<&str>,
    ) -> bool {
        if let Some((_, v)) = &self.tracks
            && prompt == Some("Extract track #")
        {
            f.render_widget(
                Paragraph::new(options(v)).block(
                    Block::bordered()
                        .title(" Choose track to extract or transcribe · Esc cancels "),
                ),
                a,
            );
            return true;
        }
        let Some(s) = self.series.as_ref().filter(|_| self.visible) else {
            return false;
        };
        let eps = &s.snapshot.episodes;
        let q = &s.snapshot.queue;
        if prompt == Some("Source #")
            && let Some(e) = eps.get(self.at)
        {
            f.render_widget(Paragraph::new(options(&e.choices)), a);
            return true;
        }
        let eta = q.timing.remaining(
            q.pending.len(),
            q.running.as_ref().and(d).map(|v| (v.elapsed, v.remaining)),
        );
        let done = eps
            .iter()
            .filter(|e| e.state == JobState::Completed)
            .count();
        let state = match (q.running.is_some(), q.pending.is_empty(), q.enabled) {
            (false, true, _) if done > 0 && done == eps.len() => "Complete",
            (false, true, _) => "Idle",
            (true, _, false) => "Pausing",
            (_, _, true) => "Active",
            _ => "Paused",
        };
        let mut title = format!(
            " {state} · {done}/{} done · {} queued ",
            eps.len(),
            q.pending.len()
        );
        if q.running.is_some() || !q.pending.is_empty() {
            title.push_str(&format!(
                "· ETA {} ",
                eta.map_or("—".into(), |d| format!("{}s", d.as_secs()))
            ))
        }
        if a.width > 86 {
            title.push_str(&format!(
                "· {} ",
                s.root.file_name().unwrap_or_default().to_string_lossy()
            ))
        }
        let rows = eps
            .iter()
            .enumerate()
            .skip(self.at.saturating_sub(a.height as usize / 2))
            .take(a.height as usize)
            .map(|(i, e)| {
                let label = if let Some(src) = &e.source {
                    src.path().display().to_string()
                } else {
                    "Needs source (s)".into()
                };
                let text = Line::from(format!(
                    " {} {}   {:?}   {} {}",
                    if self.marked.contains(&e.id) {
                        "*"
                    } else {
                        " "
                    },
                    e.id,
                    e.state,
                    label,
                    if e.approximate {
                        "Approximate timing"
                    } else {
                        ""
                    }
                ));
                if i == self.at { text.reversed() } else { text }
            })
            .collect::<Vec<_>>();
        f.render_widget(
            Paragraph::new(rows).block(Block::bordered().title(title)),
            a,
        );
        true
    }
}
fn options(v: &[Source]) -> String {
    v.iter()
        .enumerate()
        .map(|(i, t)| format!(" {}  {t:?}", i + 1))
        .collect::<Vec<_>>()
        .join("\n")
}
fn choice(v: &[Source], n: &str) -> Option<Source> {
    v.get(n.parse::<usize>().ok()?.checked_sub(1)?).cloned()
}
impl Studio {
    pub(super) fn attach(&mut self, mut s: Box<Workspace>) {
        s.snapshot.queue.enabled = false;
        let at = s
            .snapshot
            .episodes
            .iter()
            .position(|e| Some(&e.id) == s.snapshot.current.as_ref())
            .unwrap_or(0);
        self.reader = Default::default();
        self.chat = Default::default();
        self.queue = Browser {
            series: Some(s),
            visible: true,
            at,
            ..Default::default()
        };
        self.restore_options();
    }
    pub(super) fn persist(&mut self) {
        if let Some(s) = &mut self.queue.series
            && let Err(e) = s.save()
        {
            s.snapshot.queue.enabled = false;
            self.status = tasks::message(&e)
        }
    }
    pub(super) fn pump(&mut self) {
        if self.busy() || self.quitting || self.prompt.is_some() {
            return;
        }
        let Some(s) = &mut self.queue.series else {
            return;
        };
        let speech = s.settings.speech.clone();
        match scheduler::next(s, self.config.as_ref(), &speech) {
            Ok(Some(c)) => {
                self.start(c);
                if self.job.is_none() {
                    scheduler::finish(
                        self.queue.series.as_mut().expect("attached series"),
                        None,
                        true,
                    );
                    self.persist()
                }
            }
            Err(e) => {
                s.snapshot.queue.enabled = false;
                self.status = tasks::message(&e)
            }
            _ => {}
        }
    }
    pub(super) fn finish_episode(
        &mut self,
        result: &Result<Update, async_channel::TryRecvError>,
        elapsed: Duration,
        cancelled: bool,
    ) -> bool {
        let Some(s) = &mut self.queue.series else {
            return false;
        };
        if s.snapshot.queue.running.is_none() {
            return false;
        }
        let error = match result {
            Ok(Update::Finished(Ok(Outcome::Episode(r)))) => match scheduler::record(s, r) {
                Ok(_) => {
                    s.snapshot.queue.timing.complete(elapsed);
                    None
                }
                Err(e) => Some(tasks::message(&e)),
            },
            _ if cancelled => None,
            Ok(Update::Finished(Err(e))) => Some(tasks::message(e)),
            _ => Some("Worker failed".into()),
        };
        self.status = error.clone().unwrap_or_default();
        scheduler::finish(s, error, self.quitting);
        self.persist();
        true
    }
    pub(super) fn queue_key(&mut self, k: K) {
        let Some(s) = &mut self.queue.series else {
            return;
        };
        let a = &mut s.snapshot;
        let Some(e) = a.episodes.get(self.queue.at) else {
            return;
        };
        let id = e.id.clone();
        a.current = Some(id.clone());
        match k {
            K::Down | K::Char('j') => self.queue.at = (self.queue.at + 1).min(a.episodes.len() - 1),
            K::Up | K::Char('k') => self.queue.at = self.queue.at.saturating_sub(1),
            K::Enter => {
                if let Some(p) = e.original.as_ref().or(match &e.source {
                    Some(Source::Subtitle(p)) => Some(p),
                    _ => None,
                }) {
                    let path = s.root.join(p);
                    if self.preview.is_none() && (self.job.is_none() || a.queue.running.is_some()) {
                        self.serial += 1;
                        match Active::start(
                            self.serial,
                            Command::Preview(path, e.output.as_ref().map(|p| s.root.join(p))),
                        ) {
                            Ok(j) => self.preview = Some(j),
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                } else {
                    self.ask("Source #")
                }
                return;
            }
            K::Char('s') => {
                self.ask("Source #");
                return;
            }
            K::Char(' ') => {
                if !self.queue.marked.remove(&id) {
                    self.queue.marked.insert(id);
                }
                return;
            }
            K::Char('+') => a.queue.prioritize(&id),
            K::Char('p') => a.queue.enabled = !a.queue.enabled,
            K::Char('X') => scheduler::cancel(s, self.job.as_mut().map(|j| &mut j.0)),
            K::Char('a') => scheduler::enqueue(s, Scope::All),
            K::Char('S') => scheduler::enqueue(s, Scope::Season),
            K::F(5) => scheduler::enqueue(s, Scope::Current),
            K::Char('m') => scheduler::enqueue(s, Scope::Selected(&self.queue.marked)),
            K::Char('R') => scheduler::enqueue(s, Scope::Retry),
            _ => return,
        }
        s.snapshot.current = s.snapshot.episodes.get(self.queue.at).map(|e| e.id.clone());
        self.persist()
    }
    pub(super) fn source(&mut self, n: &str) {
        if self.busy() {
            self.status = "Wait for the current task".into();
            return;
        }
        let Some(s) = &mut self.queue.series else {
            return;
        };
        let Some(e) = s.snapshot.episodes.get_mut(self.queue.at) else {
            return;
        };
        if s.snapshot.queue.pending.contains(&e.id) || e.state == JobState::Completed {
            self.status = "Source locked".into();
            return;
        }
        match choice(&e.choices, n) {
            Some(Source::Media(p)) => {
                let input = MediaInput {
                    path: s.root.join(p),
                    episode: Some((e.id.clone(), e.transcript_path(&s.root))),
                };
                self.start(Command::Probe(input))
            }
            Some(src @ Source::Subtitle(_)) => {
                e.original = None;
                e.source = Some(src);
                e.state = JobState::Pending;
                self.persist()
            }
            _ => self.status = "Invalid source".into(),
        }
    }
    pub(super) fn extract(&mut self, n: &str) {
        let Some((input, v)) = self.queue.tracks.take() else {
            return;
        };
        let Some(track) = choice(&v, n) else {
            self.status = "Invalid track".into();
            return;
        };
        let mut settings = subbake_app::transcription::TranscriptionSettings::default();
        if let Some(Ok(c)) = self.config.as_ref().map(Configuration::settings) {
            subbake_app::transcription::apply_asr_configuration(&mut settings, &c)
        }
        if let Some(s) = &self.queue.series {
            s.settings.speech.apply(&mut settings)
        }
        self.start(Command::Media(input, track, Box::new(settings)))
    }
    pub(super) fn import(
        &mut self,
        d: subbake_runtime::state::Document,
        coarse: bool,
        i: MediaInput,
        t: Source,
    ) {
        if let Some((id, out)) = i.episode
            && let Some(s) = &mut self.queue.series
            && let Some(e) = s.snapshot.episodes.iter_mut().find(|e| e.id == id)
            && let Ok(p) = i.path.strip_prefix(&s.root)
        {
            e.source = Some(match t {
                Source::Text(_, n) => Source::Text(p.into(), n),
                Source::Audio(_, n) => Source::Audio(p.into(), n),
                _ => return,
            });
            e.original = out.strip_prefix(&s.root).ok().map(Into::into);
            e.approximate = coarse;
            e.state = JobState::Pending;
            self.persist()
        }
        self.reader.add(d);
        self.queue.visible = false;
        self.status = if coarse {
            "Approximate timing"
        } else {
            "Subtitles imported"
        }
        .into()
    }
}
