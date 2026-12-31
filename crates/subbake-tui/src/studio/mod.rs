//! Full-screen Studio owns the terminal, never the translation pipeline.
use crate::{input_editor::InputEditor, tui::terminal::TerminalSessionGuard};
use async_channel::Receiver;
use crossterm::event::{self, Event, KeyCode as K, KeyEvent, KeyEventKind, KeyModifiers as M};
use ratatui::{
    prelude::*,
    widgets::{Block, Paragraph, Wrap},
};
use std::{
    io::{self, IsTerminal},
    path::PathBuf,
    time::Duration,
};
use subbake_runtime::{
    state::Configuration,
    tasks::{self, Active, Command, Outcome, Update},
};

mod alignment;
mod chat;
mod reader;
mod series;
mod settings;
#[derive(Default)]
struct Studio {
    timing: subbake_runtime::alignment::Panel,
    options: settings::Options,
    chat: chat::Chat,
    queue: series::Browser,
    reader: reader::Reader,
    config: Option<Configuration>,
    first: Option<PathBuf>,
    job: Option<(Active, Receiver<Update>)>,
    serial: u64,
    preview: Option<(Active, Receiver<Update>)>,
    status: String,
    quitting: bool,
    help: bool,
    input: InputEditor,
    prompt: Option<&'static str>,
}
pub fn run(first: Option<PathBuf>) -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other("Studio requires an interactive terminal"));
    }
    let mut guard = TerminalSessionGuard::enter()?;
    guard.enter_alternate_screen()?;
    guard.enable_paste()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut app = Studio {
        first,
        ..Default::default()
    };
    app.start(Command::Load);
    let result = app.events(&mut terminal);
    app.stop();
    while app.busy() {
        app.poll();
        std::thread::sleep(Duration::from_millis(30))
    }
    terminal.show_cursor()?;
    guard.restore()?;
    result
}
impl Studio {
    fn busy(&self) -> bool {
        self.job.is_some() || self.preview.is_some() || self.chat.working()
    }
    fn stop(&mut self) {
        self.quitting = true;
        self.cancel()
    }
    fn cancel(&mut self) {
        self.chat.cancel();
        if let Some((a, _)) = &mut self.preview {
            a.cancel()
        }
        if let Some((job, _)) = &mut self.job {
            job.cancel()
        }
    }
    fn start(&mut self, c: Command) {
        if self.busy() || self.quitting {
            self.status = "Task in progress".into();
            return;
        }
        self.serial += 1;
        match Active::start(self.serial, c) {
            Ok(pair) => {
                self.status.clear();
                self.job = Some(pair)
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn poll(&mut self) {
        self.chat.poll();
        if let Some((_, rx)) = &self.preview {
            match rx.try_recv() {
                Ok(Update::Finished(r)) => {
                    self.preview = None;
                    match r {
                        Ok(o) => self.done(o),
                        Err(e) => self.status = tasks::message(&e),
                    }
                }
                Err(async_channel::TryRecvError::Closed) => self.preview = None,
                _ => {}
            }
        }
        while let Some((job, rx)) = &mut self.job {
            match rx.try_recv() {
                Ok(Update::Progress(p)) => job.progress = Some(p),
                Err(async_channel::TryRecvError::Empty) => break,
                result => {
                    let elapsed = job.details().elapsed;
                    let cancelled = job.cancelling;
                    self.job = None;
                    if self.finish_episode(&result, elapsed, cancelled) {
                        break;
                    }
                    match result {
                        Ok(Update::Finished(Ok(out))) => self.done(out),
                        Ok(Update::Finished(Err(e))) => self.status = tasks::message(&e),
                        _ => self.status = "Worker stopped unexpectedly".into(),
                    }
                    if !self.quitting
                        && let Some(path) = self.first.take()
                    {
                        self.open(path)
                    }
                    break;
                }
            }
        }
    }
    fn open(&mut self, path: PathBuf) {
        if path.is_file() && !subbake_app::inspection::is_supported_subtitle_path(&path) {
            self.start(Command::Probe(tasks::MediaInput {
                path,
                episode: None,
            }))
        } else {
            self.start(Command::Open(path))
        }
    }
    fn done(&mut self, out: Outcome) {
        match out {
            Outcome::Aligned(r) => {
                self.options.show = false;
                self.timing
                    .open(r, self.reader.current().map_or(0, |t| t.row));
                self.status = "Alignment ready".into()
            }
            Outcome::Published(p) => self.status = format!("Saved {}", p.display()),
            Outcome::Config(c) => {
                self.config = Some(*c);
                self.restore_options()
            }
            Outcome::Models(v) => {
                self.options.models = v;
                self.options.show = true
            }
            Outcome::Connected(msg, _) => self.status = msg,
            Outcome::Opened(d) => {
                if self.queue.series.as_ref().is_some_and(|s| {
                    !d.input
                        .document
                        .path
                        .canonicalize()
                        .is_ok_and(|p| p.starts_with(&s.root))
                }) {
                    self.queue = Default::default();
                    self.reader = Default::default();
                    self.chat = Default::default();
                    if let Some(c) = &mut self.config {
                        c.select_profile(c.file.default_profile.clone())
                    }
                }
                self.queue.visible = false;
                self.options.show = false;
                self.chat.visible = false;
                self.reader.add(*d)
            }
            Outcome::Translated(r) => {
                self.status = format!(
                    "Translation complete · {}",
                    r.outcome
                        .output_path
                        .as_deref()
                        .and_then(|p| p.file_name())
                        .unwrap_or_default()
                        .to_string_lossy()
                );
                self.reader.tab().doc.translated(*r)
            }
            Outcome::Confirm(r) => {
                self.status = format!(
                    "File exists · {}",
                    r.output_path
                        .as_deref()
                        .unwrap_or(std::path::Path::new(""))
                        .display()
                );
                self.reader.pending = Some(r);
                self.ask("Type OVERWRITE")
            }
            Outcome::Revised(k, c, q) => {
                let t = self.reader.tab();
                t.row = c.index;
                t.doc.revised(k, c, q);
                self.status = "Revision saved".into()
            }
            Outcome::Series(s) => self.attach(s),
            Outcome::Tracks(i, v) => {
                if v.is_empty() {
                    self.status = "No usable media tracks".into()
                } else {
                    self.queue.tracks = Some((i, v));
                    self.ask("Extract track #")
                }
            }
            Outcome::Imported(d, coarse, i, t) => self.import(*d, coarse, i, t),
            _ => self.status = "Done".into(),
        }
    }
    fn events(&mut self, t: &mut Terminal<CrosstermBackend<io::Stdout>>) -> io::Result<()> {
        let mut dirty = true;
        loop {
            let running = self.busy();
            self.poll();
            self.pump();
            if self.quitting && !self.busy() {
                return Ok(());
            }
            if dirty || running || self.busy() {
                t.draw(|f| self.draw(f))?;
            }
            dirty = event::poll(Duration::from_millis(if self.busy() { 80 } else { 400 }))?;
            if dirty && !self.quitting {
                match event::read()? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => self.key(key),
                    Event::Paste(text) if self.prompt.is_some() => {
                        if self.prompt == Some("Agent") {
                            let base = self
                                .queue
                                .series
                                .as_deref()
                                .map(|s| s.root.clone())
                                .or_else(|| {
                                    self.reader.current().and_then(|t| {
                                        t.doc
                                            .input
                                            .document
                                            .path
                                            .parent()
                                            .map(std::path::PathBuf::from)
                                    })
                                })
                                .unwrap_or_else(|| {
                                    std::env::current_dir()
                                        .unwrap_or_else(|_| std::path::PathBuf::from("."))
                                });
                            let insert = crate::file_ref::normalize_dropped_paste(&text, &base)
                                .unwrap_or(text);
                            self.input.paste(&insert);
                        } else {
                            self.input.paste(&text);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    fn ask(&mut self, p: &'static str) {
        self.prompt = Some(p);
        self.input.clear()
    }
    fn submit(&mut self, p: &str, v: String) {
        match p {
            "Reference" | "Auto media" | "Qwen media" | "Shift ms" => self.align(p, &v),
            "Open" => self.open(v.into()),
            "Command" => self.command(&v),
            "Agent" => self.send(v),
            "Extract track #" => self.extract(&v),
            "Source #" => self.source(&v),
            _ => self.reader_submit(p, v),
        }
    }
    fn key(&mut self, k: KeyEvent) {
        if k.modifiers.contains(M::CONTROL) && k.code == K::Char('c') {
            if self.busy() {
                self.cancel()
            } else {
                self.stop()
            }
            return;
        }
        if let Some(p) = self.prompt {
            match k.code {
                K::Esc => self.prompt = None,
                K::Enter if k.modifiers.contains(M::ALT) => self.input.insert_newline(),
                K::Enter => {
                    self.prompt = None;
                    let v = self.input.take();
                    if !v.is_empty() {
                        self.submit(p, v)
                    }
                }
                K::Backspace => self.input.backspace(),
                K::Left => self.input.move_left(),
                K::Right => self.input.move_right(),
                K::Char(c) => self.input.insert_char(c),
                _ => {}
            }
            return;
        }
        if self.help {
            self.help = false;
            return;
        }
        match k.code {
            K::F(7) => {
                self.options.show = false;
                self.timing.visible = !self.timing.visible;
                self.timing.stop()
            }
            _ if self.timing.visible
                && !matches!(k.code, K::Char('q' | 'x' | ':' | '?') | K::F(1)) =>
            {
                self.timing_key(k.code)
            }
            K::Char('q') => self.stop(),
            K::F(1) | K::Char('?') => self.help = true,
            K::F(3) => self.options.show = !self.options.show,
            K::Char(':') => self.ask("Command"),
            K::Char('x') if self.chat.working() => self.chat.cancel(),
            K::Char('x') => self.cancel(),
            K::Esc if self.options.show => self.options.show = false,
            K::F(4) => self.toggle_chat(),
            K::Char('j') if k.modifiers.contains(M::CONTROL) => self.toggle_chat(),
            K::F(6) => self.toggle_series(),
            K::Char('b') if k.modifiers.contains(M::CONTROL) => self.toggle_series(),
            K::Char('o') => self.ask("Open"),
            _ if self.options.show => {}
            _ if self.chat.visible => self.chat_key(k.code),
            _ if self.queue.visible => self.queue_key(k.code),
            _ => self.reader_key(k.code),
        }
    }

    fn toggle_chat(&mut self) {
        self.chat.visible = self.options.show || !self.chat.visible;
        self.options.show = false;
    }
    fn toggle_series(&mut self) {
        if self.queue.series.is_none() {
            self.ask("Open");
            return;
        }
        self.queue.visible = self.options.show || self.chat.visible || !self.queue.visible;
        self.options.show = false;
        self.chat.visible = false;
    }
    fn header(&self, width: u16) -> String {
        let mut title = if width >= 80 {
            " SubBake   /   Studio ".to_string()
        } else {
            " SubBake ".into()
        };
        let entries = if width >= 90 {
            [
                "o Open",
                "F3 Settings",
                "F4 Agent",
                "F6 Queue",
                "F7 Align",
                "? Help",
                "q Quit",
            ]
        } else {
            [
                "? Help", "q Quit", "o Open", "F4 Agent", "F3 Setup", "F6 Queue", "F7 Align",
            ]
        };
        for e in entries {
            if title.len() + e.len() + 2 > usize::from(width) {
                break;
            }
            title.push_str("  ");
            title.push_str(e)
        }
        title
    }
    fn hints(&self, width: u16) -> String {
        let items: &[&str] = if self.help {
            &["Any key to return"]
        } else if self.timing.visible {
            &["Esc Close", "x Cancel", "F7 Hide", ": Command"]
        } else if self.options.show {
            &[": Command", "Esc Close", "F4 Agent", "F6 Queue"]
        } else if self.chat.visible {
            if self.chat.working() {
                &["x Cancel Agent", "F4 Hide"]
            } else {
                &[
                    "i Compose",
                    "PgUp/Dn Scroll",
                    "Esc Close",
                    "@file Reference file",
                ]
            }
        } else if self.queue.visible {
            &[
                "Enter Preview",
                "s Source",
                "F5 Run",
                "p Pause/resume",
                "Space Mark",
                "X Cancel all",
            ]
        } else if self.reader.current().is_some() {
            &[
                "↑↓ Move",
                "/ Find",
                "n Issue",
                if self.queue.series.is_some() {
                    "F6 Queue"
                } else {
                    "F5 Translate"
                },
                "F2 Edit",
                "[ ] Tabs",
                "x Cancel",
            ]
        } else {
            &["o Open file or folder", ": Command", "? Help"]
        };
        let mut line = Line::default();
        for item in items {
            if line.width() + item.len() + 2 > usize::from(width) {
                break;
            }
            line.push_span("  ");
            line.push_span(*item);
        }
        line.to_string()
    }
    fn draw(&mut self, f: &mut Frame) {
        let height = if matches!(self.prompt, Some("Agent" | "Edit")) {
            self.input
                .desired_height(f.area().width.saturating_sub(10).max(1))
                .clamp(1, 5)
        } else {
            1
        };
        let [bar, body, status, line] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(height),
        ])
        .areas(f.area());
        f.render_widget(
            Paragraph::new(self.header(bar.width)).style(self.accent()),
            bar,
        );
        if self.timing.review.as_ref().is_some_and(|r| {
            Some(&r.preview.source) != self.reader.current().map(|t| &t.doc.input.document.path)
        }) {
            self.timing = Default::default()
        }
        if self.timing.visible && !self.help {
            self.timeline(f, body)
        } else if self.options.show && !self.help {
            self.settings(f, body)
        } else if self.help {
            f.render_widget(
                Paragraph::new(HELP)
                    .wrap(Wrap { trim: false })
                    .block(Block::bordered().title(" Shortcuts · any key to return ")),
                body,
            )
        } else {
            if self.chat.visible {
                if body.width >= 96 {
                    let [l, r] =
                        Layout::horizontal([Constraint::Min(48), Constraint::Percentage(42)])
                            .areas(body);
                    self.body(f, l);
                    self.chat.draw(f, r)
                } else {
                    self.chat.draw(f, body)
                }
            } else {
                self.body(f, body)
            }
        }
        let info = if let Some((a, _)) = &self.job {
            progress(a)
        } else {
            if self.config.is_none() && self.status.is_empty() {
                "Preview only · Fix configuration and :reload".into()
            } else {
                self.status.clone()
            }
        };
        if let Some((job, _)) = &self.job {
            let [meter, numbers] =
                Layout::horizontal([Constraint::Percentage(20), Constraint::Min(0)]).areas(status);
            f.render_widget(
                ratatui::widgets::LineGauge::default()
                    .ratio(ratio(job))
                    .filled_style(Style::default().yellow()),
                meter,
            );
            f.render_widget(Paragraph::new(info), numbers)
        } else {
            f.render_widget(Paragraph::new(info).yellow(), status)
        }
        if let Some(p) = self.prompt {
            let [label, field] =
                Layout::horizontal([Constraint::Length(p.len() as u16 + 3), Constraint::Min(0)])
                    .areas(line);
            f.render_widget(Paragraph::new(format!("{p} > ")), label);
            if field.width > 1 && field.height > 0 {
                let w = field.width - 1;
                let text = self.input.visible_lines(w, field.height).join("\n");
                if text.is_empty() {
                    let tip = match p {
                        "Agent" => "Ask SubBake…",
                        "Open" => "File or folder path",
                        "Command" => "Command · F3 lists options",
                        _ => "Enter to submit · Esc to cancel",
                    };
                    f.render_widget(Paragraph::new(tip).dim(), field)
                } else {
                    f.render_widget(Paragraph::new(text), field);
                }
                f.set_cursor_position((
                    field.x + self.input.cursor_position(w).0.min(w),
                    field.y + self.input.cursor_position(w).1.min(field.height - 1),
                ));
            }
        } else {
            f.render_widget(Paragraph::new(self.hints(line.width)).dim(), line)
        }
        if self.mono() {
            for cell in f.buffer_mut().content.iter_mut() {
                cell.set_fg(Color::Reset).set_bg(Color::Reset);
            }
        }
    }
    fn body(&self, f: &mut Frame, a: Rect) {
        if !self
            .queue
            .draw(f, a, self.job.as_ref().map(|j| j.0.details()), self.prompt)
        {
            self.reader.draw(f, a)
        }
    }
}
const HELP: &str = "F7 Align · F3 Settings · : Command · F4 Agent · i Compose · @file · /new /history /resume ID /undo · Y Approve · N Reject\nF6 Episodes · Enter Preview · s Source · F5 Current · a All · S Season · Space Mark · m Marked · p Pause/resume · X Cancel queue · R Retry · + Prioritize\no Open file or folder   [ ] Tabs   w Close   / Find   n Next issue   F5 Translate   d Destination   F2 Edit translation   u Undo   r Redo   x Cancel task   Esc Dismiss input   q Quit";
pub(crate) fn ratio(a: &Active) -> f64 {
    a.progress
        .as_ref()
        .and_then(|p| {
            let (n, total) = if let Some(t) = &p.translation {
                (t.segments_completed, t.segments_total)
            } else {
                (p.current, p.total?)
            };
            (total > 0).then(|| n.min(total) as f64 / total as f64)
        })
        .unwrap_or_default()
}
pub(crate) fn progress(a: &Active) -> String {
    let d = a.details();
    let p = a
        .progress
        .as_ref()
        .map(|p| {
            format!(
                "{} {} / {}",
                p.stage,
                p.current,
                p.total.map_or("?".into(), |n| n.to_string())
            )
        })
        .unwrap_or_default();
    format!(
        "{}  {p}  {}s  ETA {}  retries {}  {:.1}/min",
        if a.cancelling { "Stopping" } else { a.label },
        d.elapsed.as_secs(),
        d.remaining
            .map_or("—".into(), |t| format!("{}s", t.as_secs())),
        d.retries,
        d.speed.unwrap_or_default()
    )
}

#[cfg(test)]
mod tests;
