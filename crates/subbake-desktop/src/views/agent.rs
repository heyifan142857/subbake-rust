use super::*;
use crate::components::input::Input;
use subbake_agent::{AgentEngine, CancellationToken, SessionChoice, engine::ApprovalReview};
#[cfg(test)]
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
use subbake_runtime::agent::{Action, Turn};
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
            subbake_runtime::agent::attach_context(
                text,
                &root,
                self.series.as_deref(),
                self.session.document.as_ref(),
                self.chat.attach,
                self.selected,
            );
            self.chat.mentions = false;
            self.chat.input = Input::composer(cx);
        }
        let cancel = CancellationToken::default();
        let turn = Turn {
            timing: self.timing.snapshot(),
            queue: self.series.as_deref().map(subbake_runtime::agent::snapshot),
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
        let job = cx
            .background_executor()
            .spawn(async move { turn.run(old, tx) });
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
    pub(super) fn agent_panel(&self, window: &Window, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let chat = &self.chat;
        let idle = chat.cancel.is_none();
        let compact = self.right < 365.;
        let mut header = row()
            .h(px(46.))
            .gap_2()
            .flex_none()
            .px_4()
            .border_b_1()
            .border_color(t.line)
            .bg(if t.glass { t.inset } else { t.panel })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(self.right > 225., |d| d.child("Agent")),
            );
        for (k, label) in [("plus", "New"), ("hist", "History"), ("undo", "Undo")] {
            let action = tool(t, k)
                .h(px(28.))
                .text_xs()
                .text_color(t.muted)
                .when(compact, |b| b.size(px(28.)).px_0().justify_center())
                .child(icon(k, t.muted).size(px(14.)))
                .when(!compact, |b| b.child(label))
                .when(compact, |b| {
                    b.tooltip(move |_, cx| cx.new(|_| dock::Hint(t, label.into())).into())
                })
                .when(!idle, |b| b.opacity(0.4));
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
                .size(px(28.))
                .px_0()
                .justify_center()
                .child(icon("x", t.muted).size(px(15.)))
                .on_click(cx.listener(|v, _, _, cx| v.toggle_agent(cx))),
        );
        let empty = chat.messages.is_empty() && chat.sessions.is_empty();
        let mut body = column()
            .id(("conversation", chat.messages.len()))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_3()
            .p_4();
        if empty {
            let hint = if self.session.document.is_some() || self.series.is_some() {
                "Ask for a wording review, timing check, or a summary of quality issues."
            } else {
                "Open a subtitle file or folder first, then ask for a timing or wording review."
            };
            body = body.child(
                div()
                    .w_full()
                    .max_w(px(310.))
                    .flex_none()
                    .text_sm()
                    .line_height(px(21.))
                    .text_color(t.muted)
                    .child(hint),
            );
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
                    .line_height(px(20.))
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
                    .w_full()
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
        if chat
            .engine
            .as_ref()
            .is_some_and(AgentEngine::timing_pending)
        {
            return panel.child(
                row()
                    .gap_1()
                    .child("Reset to safe timings?")
                    .child(
                        button(t, "reject-sync", "Dismiss", true).on_click(cx.listener(
                            |v, _, _, cx| {
                                if let Some(e) = &mut v.chat.engine {
                                    e.take_timing();
                                }
                                cx.notify()
                            },
                        )),
                    )
                    .child(
                        button(t, "accept-sync", "Preview", self.idle()).on_click(cx.listener(
                            |v, _, _, cx| {
                                if let Some(e) = &mut v.chat.engine {
                                    if let Err(msg) = v.timing.confirm(e.take_timing()) {
                                        v.chat.error = Some(msg.into())
                                    } else {
                                        v.terminal.visible = false
                                    }
                                }
                                cx.notify()
                            },
                        )),
                    ),
            );
        }
        if let Some(action) = chat.engine.as_ref().and_then(AgentEngine::queue_suggestion) {
            return panel.child(
                row()
                    .gap_2()
                    .child(div().child(format!("Queue · {action:?}")))
                    .child(
                        button(t, "dismiss-queue", "Dismiss", true).on_click(cx.listener(
                            |v, _, _, cx| {
                                if let Some(e) = &mut v.chat.engine {
                                    e.take_queue_suggestion();
                                }
                                cx.notify()
                            },
                        )),
                    )
                    .child(
                        button(t, "apply-queue", "Confirm", true).on_click(cx.listener(
                            |v, _, _, cx| {
                                if let (Some(e), Some(s)) = (&mut v.chat.engine, &mut v.series) {
                                    match subbake_runtime::agent::confirm(e, s) {
                                        Ok(()) => {
                                            v.persist();
                                            v.pump(cx)
                                        }
                                        Err(m) => v.chat.error = Some(m.into()),
                                    }
                                }
                                cx.notify()
                            },
                        )),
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
        let mut profile_options = profiles;
        if !profile_options.iter().any(|p| p == "Default") {
            profile_options.insert(0, "Default".into());
        }
        if !profile_options.contains(&profile) {
            profile_options.push(profile.clone());
        }
        let profile_choice = self.choice(
            cx,
            "agent-profile",
            &profile,
            profile_options,
            |v, value, _| {
                v.chat.profile = if value == "Default" {
                    None
                } else {
                    Some(value)
                };
            },
        );
        let composer_focused = chat.input.read(cx).focused(window);
        panel.child(
            column()
                .flex_none()
                .p_3()
                .when(compact, |d| d.p_2())
                .gap_2()
                .bg(if t.glass { t.inset } else { t.surface })
                .border_t_1()
                .border_color(if composer_focused { t.accent } else { t.line })
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .gap_2()
                        .child(
                            row()
                                .gap_2()
                                .child(div().text_xs().text_color(t.muted).child("Profile"))
                                .child(
                                    div()
                                        .w(px(if compact { 96. } else { 124. }))
                                        .min_w_0()
                                        .flex_none()
                                        .child(profile_choice),
                                ),
                        )
                        .when(mock, |r| {
                            r.child(
                                row()
                                    .gap_2()
                                    .child(div().text_xs().text_color(t.warning).child("Mock"))
                                    .child(
                                        tool(t, "agent-config")
                                            .h(px(28.))
                                            .px_2()
                                            .text_xs()
                                            .child("Configure")
                                            .on_click(cx.listener(|v, _, _, cx| {
                                                if v.idle() {
                                                    v.editor = Some(Editor::new(&v.session, cx));
                                                    cx.notify()
                                                }
                                            })),
                                    ),
                            )
                        }),
                )
                .child(chat.input.clone())
                .child(
                    row()
                        .gap_1()
                        .flex_wrap()
                        .child(
                            button(t, "mention", "Mention", true)
                                .h(px(30.))
                                .px_2()
                                .text_xs()
                                .when(chat.mentions, |b| {
                                    b.bg(t.tint)
                                        .text_color(t.accent)
                                        .border_color(t.accent.opacity(0.6))
                                })
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.chat.mentions = !v.chat.mentions;
                                    cx.notify()
                                })),
                        )
                        .child(
                            button(
                                t,
                                "attach",
                                if compact { "Context" } else { "Attach context" },
                                true,
                            )
                            .h(px(30.))
                            .px_2()
                            .text_xs()
                            .when(chat.attach, |b| {
                                b.bg(t.tint)
                                    .text_color(t.accent)
                                    .border_color(t.accent.opacity(0.6))
                            })
                            .tooltip(move |_, cx| {
                                cx.new(|_| dock::Hint(t, "Attach context".into())).into()
                            })
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.chat.attach = !v.chat.attach;
                                cx.notify()
                            })),
                        )
                        .child(div().flex_1())
                        .child(
                            primary(t, "send", "Send", true)
                                .h(px(30.))
                                .px_3()
                                .text_xs()
                                .tooltip(move |_, cx| {
                                    cx.new(|_| dock::Hint(t, "Ctrl+Enter to send".into()))
                                        .into()
                                })
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.turn(Action::Send(v.chat.input.read(cx).text.clone()), cx)
                                })),
                        ),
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
            timing: None,
            queue: None,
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
