use super::*;
use std::thread::JoinHandle;
use subbake_agent::{AgentEngine, CancellationToken, engine::ApprovalReview};
use subbake_runtime::agent::{Action, Turn, TurnResult, attach_context};
struct Running {
    cancel: CancellationToken,
    rx: Receiver<String>,
    job: JoinHandle<TurnResult>,
}
#[derive(Default)]
pub(super) struct Chat {
    pub visible: bool,
    engine: Option<AgentEngine>,
    root: Option<PathBuf>,
    task: Option<Running>,
    review: Option<ApprovalReview>,
    history: String,
    activity: String,
    offset: u16,
}
impl Chat {
    pub fn working(&self) -> bool {
        self.task.is_some()
    }
    pub fn cancel(&self) {
        if let Some(t) = &self.task {
            t.cancel.cancel()
        }
    }
    pub fn poll(&mut self) {
        let Some(t) = &self.task else { return };
        while let Ok(m) = t.rx.try_recv() {
            self.activity = m
        }
        if !t.job.is_finished() {
            return;
        }
        let Some(task) = self.task.take() else { return };
        let Ok(Ok((engine, result, review, history))) = task.job.join() else {
            self.activity = "Could not open agent session".into();
            return;
        };
        self.engine = Some(engine);
        self.review = review.ok().flatten();
        self.history = history
            .into_iter()
            .map(|(role, text)| format!("{role}   {text}\n"))
            .collect::<Vec<_>>()
            .join("\n");
        self.activity = match result {
            Ok(list) => list
                .into_iter()
                .map(|s| format!("{}   {}", s.id, s.title))
                .collect::<Vec<_>>()
                .join("\n"),
            Err(_) => {
                "Agent request failed or cancelled. Check profile and review pending changes."
                    .into()
            }
        };
        self.offset = 0;
    }
    pub fn draw(&self, f: &mut Frame, a: Rect) {
        let mut text = if self.history.is_empty()
            && self.activity.is_empty()
            && self.review.is_none()
        {
            "\n  How can I help?\n\n  Press i to write a message.\n  Alt+Enter adds a line.\n\n  @cue      Selected subtitle\n  @Issues   Quality report\n  /history  Recent sessions\n  /new      Start a session".to_owned()
        } else {
            format!("{}\n{}", self.history, self.activity)
        };
        let mut hint = " Plan mode ";
        if let Some(r) = &self.review {
            let p = &r.prompt;
            text.push_str(&format!(
                "\n\n{}\n{}\n{}\n{}",
                p.title,
                p.reason,
                p.purpose,
                p.operation.join("\n")
            ));
            for c in &r.changes {
                text.push_str(&format!(
                    "\n{} #{} {}\n- {}\n+ {}",
                    c.path.display(),
                    c.id,
                    c.time,
                    c.before,
                    c.after
                ))
            }
            text.push_str(&r.patches.join("\n"));
            hint = " Review · Y Approve · N Reject · PgUp/Dn Scroll ";
        }
        if self.review.is_none()
            && let Some(a) = self.engine.as_ref().and_then(AgentEngine::queue_suggestion)
        {
            text.push_str(&format!(
                "\nQueue suggestion: {a:?} · Y Confirm · N Dismiss"
            ))
        }
        if self.review.is_none()
            && self
                .engine
                .as_ref()
                .is_some_and(AgentEngine::timing_pending)
        {
            text.push_str("\nReset preview to safe timings? Y Confirm · N Dismiss")
        }
        let p = Paragraph::new(text)
            .wrap(Wrap { trim: false })
            .block(Block::bordered().title(" Agent ").title_bottom(hint));
        let scroll = p
            .line_count(a.width)
            .saturating_sub(a.height as usize)
            .min(65535) as u16;
        f.render_widget(p.scroll((scroll.saturating_sub(self.offset), 0)), a)
    }
}
impl Studio {
    pub(super) fn chat_key(&mut self, k: K) {
        if self.chat.review.is_none()
            && let Some(e) = &mut self.chat.engine
            && e.timing_pending()
            && matches!(k, K::Char('Y' | 'N'))
        {
            let prev = e.take_timing();
            if k == K::Char('Y')
                && let Err(msg) = self.timing.confirm(prev)
            {
                self.status = msg.into()
            }
            return;
        }
        if self.chat.review.is_none()
            && let (Some(e), Some(s)) = (&mut self.chat.engine, &mut self.queue.series)
            && e.queue_suggestion().is_some()
        {
            if k == K::Char('Y') {
                match subbake_runtime::agent::confirm(e, s) {
                    Ok(()) => self.persist(),
                    Err(m) => self.status = m.into(),
                }
                return;
            }
            if k == K::Char('N') {
                e.take_queue_suggestion();
                return;
            }
        }
        match k {
            K::Esc => self.chat.visible = false,
            K::PageUp => self.chat.offset = self.chat.offset.saturating_add(8),
            K::PageDown => self.chat.offset = self.chat.offset.saturating_sub(8),
            K::Char('i') | K::Enter if !self.chat.working() => self.ask("Agent"),
            K::Char('Y') if self.chat.review.is_some() => self.turn(Action::Decide(true)),
            K::Char('N') => self.turn(Action::Decide(false)),
            _ => {}
        }
    }
    pub(super) fn send(&mut self, v: String) {
        self.turn(match v.trim() {
            "/new" => Action::New,
            "/history" => Action::History,
            "/undo" => Action::Undo,
            s if s.starts_with("/resume ") => Action::Resume(s[8..].trim().into()),
            _ => Action::Send(v),
        })
    }
    fn turn(&mut self, mut action: Action) {
        if self.chat.working() {
            return;
        }
        if matches!(action, Action::Undo | Action::Decide(true)) && self.busy() {
            self.status = "Pause and finish the active job before writing".into();
            return;
        }
        let Some(c) = &self.config else {
            self.status = "Check agent configuration".into();
            return;
        };
        let tab = self.reader.current();
        let series = self.queue.series.as_deref();
        let root = series
            .map(|s| s.root.as_path())
            .or_else(|| tab.and_then(|t| t.doc.input.document.path.parent()))
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new("."));
        let Ok(root) = root.canonicalize() else {
            self.status = "Invalid session directory".into();
            return;
        };
        if self.chat.root.as_ref() != Some(&root) {
            self.chat = Chat {
                visible: true,
                root: Some(root.clone()),
                ..Default::default()
            };
            if matches!(action, Action::Decide(_) | Action::Undo) {
                self.status = "Session directory changed".into();
                return;
            }
        }
        if let Action::Send(text) = &mut action {
            let attach = text.split_whitespace().any(|w| w == "@cue");
            attach_context(
                text,
                &root,
                series,
                tab.map(|t| &t.doc),
                attach,
                tab.map(|t| t.row),
            )
        }
        let cancel = CancellationToken::default();
        let turn = Turn {
            timing: self.timing.snapshot(),
            queue: series.map(subbake_runtime::agent::snapshot),
            root,
            config: c.path.clone(),
            file: c.file.clone(),
            profile: c.profile.clone(),
            action,
            review: self.chat.review.clone(),
            cancel: cancel.clone(),
        };
        let old = self.chat.engine.take();
        let (tx, rx) = async_channel::bounded(16);
        self.chat.activity = "Cooking up a reply…".into();
        self.chat.task = Some(Running {
            cancel,
            rx,
            job: std::thread::spawn(move || turn.run(old, tx)),
        })
    }
}
