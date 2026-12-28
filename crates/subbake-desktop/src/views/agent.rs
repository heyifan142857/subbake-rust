use super::*;
use crate::components::input::Input;
use subbake_agent::{
    AgentEngine, AgentError, AgentResult, AgentRuntimePolicy, ApprovalKind, CancellationToken,
    CommandDecision, EngineObserver, PlanDecision, SessionChoice, engine::ApprovalReview,
};
use subbake_app::configuration::ConfigFile;

pub(super) struct Chat {
    engine: Option<AgentEngine>,
    pub cancel: Option<CancellationToken>,
    messages: Vec<(String, String)>,
    activity: String,
    review: Option<ApprovalReview>,
    sessions: Vec<SessionChoice>,
    input: Entity<Input>,
    attach: bool,
    mentions: bool,
    profile: Option<String>,
    error: Option<String>,
}
impl Chat {
    pub fn new(cx: &mut App) -> Self {
        Self {
            engine: None,
            cancel: None,
            messages: Vec::new(),
            activity: String::new(),
            review: None,
            sessions: vec![],
            input: Input::composer(cx),
            attach: false,
            mentions: false,
            profile: None,
            error: None,
        }
    }
}
struct Observer(async_channel::Sender<String>);
impl EngineObserver for Observer {
    fn on_tool_call(&mut self, _: &str, name: &str, _: &serde_json::Value) {
        let _ = self.0.try_send(format!("Using {name}…"));
    }
    fn on_commentary(&mut self, text: &str) {
        let _ = self.0.try_send(text.to_owned());
    }
}
enum Action {
    New,
    History,
    Resume(String),
    Send(String),
    Decide(bool),
    Undo,
}
struct Turn {
    root: PathBuf,
    config: PathBuf,
    file: ConfigFile,
    profile: Option<String>,
    action: Action,
    review: Option<ApprovalReview>,
    cancel: CancellationToken,
}
impl Turn {
    fn execute(self, e: &mut AgentEngine) -> AgentResult<Vec<SessionChoice>> {
        e.begin_operation(self.cancel.guard());
        match &self.action {
            Action::History => return e.session_choices(30),
            Action::Resume(id) => e.resume_session(Some(id))?,
            Action::New => e.start_session()?,
            _ => {}
        }
        e.set_config_path(self.config.is_file().then_some(self.config.as_path()))?;
        if !e.is_plan_mode() {
            e.set_plan_mode(true)?;
        }
        if matches!(self.action, Action::New | Action::Resume(_)) {
            return Ok(vec![]);
        }
        if matches!(self.action, Action::Undo) {
            e.undo_last()?;
            e.save()?;
            return Ok(vec![]);
        }
        let settings = self
            .file
            .resolve(self.profile.as_deref(), Default::default())
            .map_err(|_| AgentError::invalid_input("Invalid agent profile"))?
            .0;
        e.set_runtime_policy(AgentRuntimePolicy::new(settings.agent.max_steps, false)?);
        let mut backend = subbake_agent::build_decision_backend(&settings)?;
        match self.action {
            Action::Send(text) => {
                if e.pending_approval_prompt().is_some() {
                    return Err(AgentError::invalid_state("Resolve pending approval first"));
                }
                e.run_line(&text, backend.as_mut())?;
            }
            Action::Decide(approve) => {
                let Some(prompt) = e.pending_approval_prompt() else {
                    return Err(AgentError::invalid_state("No pending approval"));
                };
                if approve && e.approval_review()? != self.review {
                    return Err(AgentError::invalid_state(
                        "Files changed. Review the updated approval before continuing.",
                    ));
                }
                if prompt.kind == ApprovalKind::Plan {
                    e.handle_plan_decision(if approve {
                        PlanDecision::Approve
                    } else {
                        PlanDecision::Reject
                    })?;
                } else {
                    e.handle_command_decision(
                        if approve {
                            CommandDecision::Approve
                        } else {
                            CommandDecision::Reject
                        },
                        backend.as_mut(),
                    )?;
                }
            }
            _ => {}
        }
        e.save()?;
        Ok(vec![])
    }
}
impl Workspace {
    pub(super) fn send_focused(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.agent || !self.chat.input.read(cx).focused(window) {
            return false;
        }
        if self.chat.review.is_none() {
            self.turn(Action::Send(self.chat.input.read(cx).text.clone()), cx);
        }
        true
    }
    fn turn(&mut self, mut action: Action, cx: &mut Context<Self>) {
        if self.chat.cancel.is_some() || self.closing || self.picking {
            return;
        }
        let writes = matches!(action, Action::Undo | Action::Decide(true));
        if writes && self.active.is_some() {
            self.chat.error =
                Some("Pause the queue and wait for the current job to finish.".into());
            cx.notify();
            return;
        }
        let Some(c) = &self.session.config else {
            return;
        };
        let Some(root) = self.series.as_ref().map(|w| w.root.clone()).or_else(|| {
            self.session
                .document
                .as_ref()
                .and_then(|d| d.input.document.path.parent().map(PathBuf::from))
        }) else {
            return;
        };
        let root = if root.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            root
        };
        if let Action::Send(text) = &mut action {
            if text.trim().is_empty() {
                return;
            }
            let mentions = text
                .split_whitespace()
                .filter_map(|w| w.strip_prefix('@'))
                .map(|w| w.trim_end_matches([',', '.', ':']).to_owned())
                .collect::<Vec<_>>();
            if let Some(series) = &self.series {
                for ep in &series.snapshot.episodes {
                    if mentions.contains(&ep.id)
                        && let Some(src) = &ep.source
                    {
                        let path = ep.original.as_deref().unwrap_or_else(|| src.path());
                        text.push_str(&format!("\nEpisode {}: {}", ep.id, path.display()));
                        if let Some(output) = &ep.output {
                            text.push_str(&format!(" (translation: {})", output.display()));
                        }
                    }
                    if mentions.iter().any(|m| m == "Glossary")
                        && Some(&ep.id) == series.snapshot.current.as_ref()
                    {
                        text.push_str(&format!("\nSeason glossary override: .subbake/glossary/season-{}.json. Runtime directory: .subbake/season-{}",ep.season,ep.season));
                    }
                }
            }
            if mentions.iter().any(|m| m == "Issues")
                && let Some(doc) = &self.session.document
            {
                for issue in doc.input.quality.issues.iter().take(30) {
                    text.push_str(&format!("\nIssue #{}: {}", issue.segment_id, issue.message));
                }
            }
            if self.chat.attach
                && let Some(doc) = &self.session.document
            {
                let path = &doc.input.document.path;
                text.push_str(&format!(
                    "\nAttached file: {}",
                    path.strip_prefix(&root).unwrap_or(path).display()
                ));
                if let Some(i) = self.selected
                    && let Some(cue) = doc.input.document.segments.get(i)
                {
                    text.push_str(&format!(
                        "\nSelected cue #{} (content only): {}",
                        cue.id, cue.text
                    ));
                }
            }
            self.chat.mentions = false;
            self.chat.input = Input::composer(cx);
        }
        let cancel = CancellationToken::default();
        let turn = Turn {
            root,
            config: c.path.clone(),
            file: c.file.clone(),
            profile: self.chat.profile.clone(),
            action,
            review: self.chat.review.clone(),
            cancel: cancel.clone(),
        };
        let old = self.chat.engine.take();
        self.chat.cancel = Some(cancel);
        self.chat.activity = "Cooking up a reply…".into();
        self.chat.error = None;
        self.chat.sessions.clear();
        let (tx, rx) = async_channel::bounded(16);
        let job = cx.background_executor().spawn(async move {
            let mut e = match old {
                Some(e) => e,
                None => {
                    let mut e = AgentEngine::new(turn.root.clone())?;
                    if !matches!(turn.action, Action::New | Action::Resume(_)) {
                        e.start_session()?;
                    }
                    e
                }
            };
            e = e.with_observer(Box::new(Observer(tx.clone())));
            let result = turn.execute(&mut e);
            tx.close();
            let review = e.approval_review();
            let history = e
                .session_events()
                .into_iter()
                .filter(|m| {
                    matches!(
                        m.kind.as_str(),
                        "user" | "assistant" | "commentary" | "ask_user"
                    )
                })
                .map(|m| (m.kind, m.text))
                .collect::<Vec<_>>();
            Ok::<_, AgentError>((e, result, review, history))
        });
        cx.spawn(async move |this, cx| {
            while let Ok(line) = rx.recv().await {
                if this
                    .update(cx, |v, cx| {
                        v.chat.activity = line;
                        cx.notify()
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this,cx| {
            let out = job.await;
            let _ = this.update(cx, |v,cx| {
                v.chat.cancel = None;
                v.chat.activity.clear();
                if v.closing {
                    if v.active.is_none(){cx.quit()}
                    return
                }
                match out {
                    Err(_) => v.chat.error=Some("Unable to open the workspace session.".into()),
                    Ok((e,result,review,history)) => {
                        v.chat.engine=Some(e);
                        v.chat.messages=history;
                        v.chat.review=match review {
                            Ok(review)=>review,
                            Err(_)=>{
                                v.chat.error=Some("Cannot verify approval targets. Reject or start a new session.".into());
                                None
                            }
                        };
                        match result {
                            Ok(sessions)=>{
                                v.chat.sessions=sessions;
                                if writes && v.series.is_some(){v.preview_episode(cx)}
                            }
                            Err(err)=>{
                                v.chat.error=Some(if err.to_string().contains("Files changed"){
                                    "Files changed. Review again or reject the stale plan."
                                }else{
                                    "Agent operation stopped. Check the profile and workspace permissions."
                                }.into())
                            }
                        }
                    }
                }
                v.pump(cx);
                cx.notify()
            });
        }).detach();
        cx.notify();
    }
    pub(super) fn agent_panel(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let chat = &self.chat;
        let idle = chat.cancel.is_none();
        let compact = self.right < 365.;
        let mut header = row()
            .gap_2()
            .flex_none()
            .border_b_1()
            .border_color(t.line)
            .p_3()
            .when(compact, |d| d.p_1().gap_1())
            .child(icon("star", t.accent))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(self.right > 225., |d| d.child("Agent")),
            );
        for (k, label) in [("plus", "New"), ("hist", "History"), ("undo", "Undo")] {
            let action = if compact {
                tool(t, k)
                    .size(px(27.))
                    .px_0()
                    .justify_center()
                    .child(icon(k, t.muted).size(px(15.)))
                    .tooltip(move |_, cx| cx.new(|_| dock::Hint(t, label.into())).into())
                    .when(!idle, |d| d.opacity(0.4))
            } else {
                button(t, k, label, idle)
            };
            header = header.child(action.on_click(cx.listener(move |v, _, _, cx| {
                if !idle {
                    return;
                }
                v.turn(
                    match k {
                        "plus" => Action::New,
                        "hist" => Action::History,
                        _ => Action::Undo,
                    },
                    cx,
                )
            })));
        }
        header = header.child(
            tool(t, "close-agent")
                .child(icon("x", t.muted))
                .on_click(cx.listener(|v, _, _, cx| v.toggle_agent(cx))),
        );
        let mut body = column()
            .id(("conversation", chat.messages.len()))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_3()
            .p_4();
        if chat.messages.is_empty() && chat.sessions.is_empty() {
            body = body
                .child(div().text_lg().child("How can I help?"))
                .child(div().text_color(t.muted).child(
                "Open a file or folder. Attach the current file and selection only when needed.",
            ));
        }
        for (i, s) in chat.sessions.iter().enumerate() {
            let id = s.id.clone();
            body =
                body.child(button(t, ("history", i), s.title.clone(), idle).on_click(
                    cx.listener(move |v, _, _, cx| v.turn(Action::Resume(id.clone()), cx)),
                ));
        }
        for (msg, (kind, text)) in chat.messages.iter().enumerate() {
            body = body.child(
                div()
                    .flex_none()
                    .when(kind == "user", |d| {
                        d.ml_6().p_3().bg(t.raised).rounded(px(t.radius * 1.25))
                    })
                    .child(text.clone()),
            );
            if let Some(series) = &self.series {
                let words = text.split_whitespace().collect::<Vec<_>>();
                for (i, pair) in words.windows(2).enumerate() {
                    if let Some(ep) = series
                        .snapshot
                        .episodes
                        .iter()
                        .find(|ep| ep.id == pair[0].trim_start_matches('@'))
                        && let Some(n) = pair[1]
                            .strip_prefix('#')
                            .and_then(|s| s.trim_end_matches([',', '.']).parse::<usize>().ok())
                        && let Some(index) = n.checked_sub(1)
                        && let Some(path) = ep
                            .original
                            .clone()
                            .or_else(|| ep.source.as_ref().map(|e| e.path().to_owned()))
                    {
                        body = body.child(
                            button(
                                t,
                                ("ref", msg * 100000 + i),
                                format!("{} · #{n} →", ep.id),
                                true,
                            )
                            .on_click(
                                cx.listener(move |v, _, _, cx| v.jump_path(&path, index, cx)),
                            ),
                        );
                    }
                }
            }
        }
        if !idle {
            body = body.child(div().text_color(t.accent).child(chat.activity.clone()));
        }
        let mut panel = column()
            .w(px(self.right))
            .h_full()
            .flex_none()
            .border_l_1()
            .border_color(t.line)
            .bg(t.surface)
            .child(header);
        if let Some(review) = &chat.review {
            let p = &review.prompt;
            body = body.child(
                column()
                    .flex_none()
                    .gap_2()
                    .p_3()
                    .bg(t.raised)
                    .rounded(px(t.radius * 1.25))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(p.title.clone()),
                    )
                    .child(p.purpose.clone())
                    .child(p.reason.clone())
                    .child(p.operation.join("\n")),
            );
            for (i, change) in review.changes.iter().enumerate() {
                let path = change.path.clone();
                let index = change.index;
                body = body.child(
                    column()
                        .flex_none()
                        .p_2()
                        .gap_1()
                        .rounded(px(t.radius))
                        .bg(t.raised)
                        .child(
                            button(
                                t,
                                ("cue", i),
                                format!("{} · #{} · {}", path.display(), change.id, change.time),
                                true,
                            )
                            .on_click(
                                cx.listener(move |v, _, _, cx| v.jump_path(&path, index, cx)),
                            ),
                        )
                        .child(div().text_color(t.danger).child(change.before.clone()))
                        .child(div().text_color(t.accent).child(change.after.clone())),
                );
            }
            for patch in &review.patches {
                for line in patch.lines() {
                    body = body.child(
                        div()
                            .flex_none()
                            .text_color(if line.starts_with('+') {
                                t.accent
                            } else if line.starts_with('-') {
                                t.danger
                            } else {
                                t.muted
                            })
                            .child(line.to_owned()),
                    )
                }
            }
        }
        panel = panel.child(body);
        if let Some(error) = &chat.error {
            panel = panel.child(div().p_3().text_color(t.warning).child(error.clone()))
        }
        if !idle {
            return panel.child(
                button(t, "stop-agent", "Cancel", true).on_click(cx.listener(|v, _, _, _| {
                    if let Some(c) = &v.chat.cancel {
                        c.cancel()
                    }
                })),
            );
        }
        if chat.review.is_some()
            || chat
                .engine
                .as_ref()
                .and_then(AgentEngine::pending_approval_prompt)
                .is_some()
        {
            return panel.child(
                row()
                    .gap_2()
                    .p_3()
                    .child(
                        button(t, "reject", "Reject", true)
                            .on_click(cx.listener(|v, _, _, cx| v.turn(Action::Decide(false), cx))),
                    )
                    .child(
                        primary(
                            t,
                            "approve",
                            "Approve",
                            self.idle() && chat.review.is_some(),
                        )
                        .when(chat.review.is_some(), |b| {
                            b.on_click(cx.listener(|v, _, _, cx| v.turn(Action::Decide(true), cx)))
                        }),
                    ),
            );
        }
        let mut profiles = self
            .session
            .config
            .as_ref()
            .map(|c| c.file.profiles.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        profiles.sort();
        let profile = chat.profile.clone().unwrap_or_else(|| "Default".into());
        let mock = self
            .session
            .config
            .as_ref()
            .and_then(|c| {
                c.file
                    .resolve(chat.profile.as_deref(), Default::default())
                    .ok()
            })
            .is_none_or(|s| s.0.decision_config().id == "mock");
        if chat.mentions {
            let mut refs = vec!["Issues".to_owned()];
            if let Some(w) = &self.series {
                refs.push("Glossary".into());
                refs.extend(
                    w.snapshot
                        .episodes
                        .iter()
                        .filter(|e| e.source.is_some())
                        .map(|e| e.id.clone()),
                );
            }
            let mut menu = column()
                .id("mention-list")
                .max_h(px(142.))
                .overflow_y_scroll()
                .gap_1()
                .px_3();
            for (i, name) in refs.into_iter().enumerate() {
                menu = menu.child(
                    button(t, ("mention", i), format!("@{name}"), true).on_click(cx.listener(
                        move |v, _, w, cx| {
                            v.chat
                                .input
                                .update(cx, |input, cx| input.add_mention(&name, w, cx));
                            v.chat.mentions = false;
                            cx.notify()
                        },
                    )),
                );
            }
            panel = panel.child(menu);
        }
        panel.child(
            column()
                .m_3()
                .p_3()
                .when(compact, |d| d.m_1().p_1())
                .gap_2()
                .rounded(px(t.radius * 1.25))
                .bg(t.raised)
                .when(mock, |p| {
                    p.child(
                        button(
                            t,
                            "agent-config",
                            if compact {
                                "Mock · Configure"
                            } else {
                                "Mock · Configure a model"
                            },
                            true,
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            if v.idle() {
                                v.editor = Some(Editor::new(&v.session, cx));
                                cx.notify()
                            }
                        })),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted)
                        .child("@S01E01 · @Issues · @Glossary   /   Ctrl+Enter to send"),
                )
                .child(chat.input.clone())
                .child(
                    row()
                        .gap_1()
                        .flex_wrap()
                        .child(button(t, "mention", "@", true).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.chat.mentions = !v.chat.mentions;
                                cx.notify()
                            },
                        )))
                        .child(
                            button(
                                t,
                                "attach",
                                if chat.attach {
                                    "✓ Context"
                                } else {
                                    "+ Context"
                                },
                                true,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.chat.attach = !v.chat.attach;
                                cx.notify()
                            })),
                        )
                        .child(
                            button(t, "agent-profile", profile, true).on_click(cx.listener(
                                move |v, _, _, cx| {
                                    let i = v
                                        .chat
                                        .profile
                                        .as_ref()
                                        .and_then(|p| profiles.iter().position(|x| x == p))
                                        .map_or(0, |i| i + 1);
                                    v.chat.profile = profiles.get(i).cloned();
                                    cx.notify()
                                },
                            )),
                        )
                        .child(div().flex_1())
                        .child(primary(t, "send", "Send", true).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.turn(Action::Send(v.chat.input.read(cx).text.clone()), cx)
                            },
                        ))),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversation_survives_reopen() {
        let tmp = tempfile::tempdir().expect("root");
        let root = tmp.path().to_owned();
        let mut e = AgentEngine::new(root.clone()).expect("engine");
        e.start_session().expect("session");
        let turn = |action| Turn {
            root: root.clone(),
            config: root.join("config.toml"),
            file: ConfigFile::parse("version = 4").expect("defaults"),
            profile: None,
            action,
            review: None,
            cancel: CancellationToken::default(),
        };
        turn(Action::Send("Hello".into()))
            .execute(&mut e)
            .expect("message");
        let id = e.session_choices(1).expect("choices")[0].id.clone();
        let mut resumed = AgentEngine::new(root.clone()).expect("reopen");
        turn(Action::Resume(id))
            .execute(&mut resumed)
            .expect("resume");
        assert!(
            resumed
                .session_events()
                .iter()
                .any(|item| item.kind == "assistant")
        );
        assert!(resumed.is_plan_mode());
    }
}
