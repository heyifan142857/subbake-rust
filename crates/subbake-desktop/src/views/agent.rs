mod markdown;
mod model;

use super::*;
use crate::components::input::Input;
use gpui::ScrollHandle;
use model::{Block, ContextChipKind, NoticeTone, ReplyKind, ToolRow, ToolState, TurnView};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use subbake_agent::engine::ApprovalReview;
use subbake_agent::event::EventKind;
use subbake_agent::{AgentEngine, AgentEvent, CancellationToken, SessionChoice};
#[cfg(test)]
use subbake_app::configuration::ConfigFile;
use subbake_runtime::agent::{Action, LiveTurnResult, LiveUpdate, Turn};

#[derive(Clone)]
pub(super) struct FileDrag {
    pub path: PathBuf,
    pub theme: Theme,
}
impl Render for FileDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let name = self
            .path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string());
        row()
            .gap_1()
            .px_2()
            .py_1()
            .rounded(px(t.radius))
            .bg(t.popover)
            .border_1()
            .border_color(t.accent)
            .text_xs()
            .text_color(t.text)
            .child(icon("file", t.accent).size(px(13.)))
            .child(name)
    }
}

pub(super) struct Chat {
    engine: Option<AgentEngine>,
    pub cancel: Option<CancellationToken>,
    events: Vec<AgentEvent>,
    activity: String,
    review: Option<ApprovalReview>,
    sessions: Vec<SessionChoice>,
    input: Entity<Input>,
    profile: Option<String>,
    error: Option<String>,
    attachments: Vec<PathBuf>,
    scroll: ScrollHandle,
    follow: bool,
    force_follow: bool,
    turn_overrides: HashMap<usize, bool>,
    group_overrides: HashMap<String, bool>,
    open_tools: HashSet<String>,
    turn_started: Option<Instant>,
}
impl Chat {
    pub fn new(cx: &mut App) -> Self {
        Self {
            engine: None,
            cancel: None,
            events: Vec::new(),
            activity: String::new(),
            review: None,
            sessions: vec![],
            input: Input::composer(cx),
            profile: None,
            error: None,
            attachments: Vec::new(),
            scroll: ScrollHandle::new(),
            follow: true,
            force_follow: false,
            turn_overrides: HashMap::new(),
            group_overrides: HashMap::new(),
            open_tools: HashSet::new(),
            turn_started: None,
        }
    }

    fn add_attachments(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            let path = if path.is_absolute() {
                path
            } else {
                std::path::absolute(&path).unwrap_or(path)
            };
            if !self.attachments.contains(&path) {
                self.attachments.push(path);
            }
        }
    }
}

fn format_elapsed_secs(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

fn format_duration_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else {
        format!("{:.1}s", ms as f64 / 1000.)
    }
}

impl Workspace {
    pub(super) fn send_focused(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.agent || !self.chat.input.read(cx).focused(window) {
            return false;
        }
        if self.chat.review.is_none() {
            self.send_composer(cx);
        }
        true
    }

    fn send_composer(&mut self, cx: &mut Context<Self>) {
        if self.chat.review.is_some() || self.chat.cancel.is_some() {
            return;
        }
        let text = self.chat.input.read(cx).text.clone();
        if text.trim().is_empty() && self.chat.attachments.is_empty() {
            return;
        }
        self.turn(Action::Send(text), cx);
    }

    fn pick_chat_attachments(&mut self, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some(self.tr("Attach files", "选择要附加的文件").into()),
        });
        self.picking = true;
        cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = this.update(cx, |v, cx| {
                v.picking = false;
                match result {
                    Ok(Ok(Some(paths))) => v.chat.add_attachments(paths),
                    Ok(Ok(None)) => {}
                    Ok(Err(err)) => v.chat.error = Some(format!("File picker failed. {err}")),
                    Err(err) => v.chat.error = Some(format!("File picker failed. {err}")),
                }
                cx.notify();
            });
        })
        .detach();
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
        let mut optimistic_user = None;
        if let Action::Send(text) = &mut action {
            let attachments = self.chat.attachments.clone();
            if text.trim().is_empty() && attachments.is_empty() {
                return;
            }
            if text.trim().is_empty() {
                *text = "Review the attached files.".to_owned();
            }
            text.push_str(&model::attachment_prompt_lines(&attachments, &root));
            optimistic_user = Some(AgentEvent::from_kind(&EventKind::User {
                text: text.clone(),
            }));
            self.chat.attachments.clear();
            self.chat.input = Input::composer(cx);
        }
        let reset_toggles = matches!(action, Action::New | Action::Resume(_) | Action::History);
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
        self.chat.activity = self.tr("Cooking up a reply…", "正在生成回复…").to_owned();
        self.chat.error = None;
        self.chat.sessions.clear();
        self.chat.follow = true;
        self.chat.force_follow = true;
        self.chat.turn_started = Some(Instant::now());
        if let Some(ev) = optimistic_user {
            self.chat.events.push(ev);
        }
        let (tx, rx) = async_channel::unbounded();
        let job = cx
            .background_executor()
            .spawn(async move { turn.run_live(old, tx) });
        cx.spawn(async move |this, cx| {
            while let Ok(update) = rx.recv().await {
                if this
                    .update(cx, |v, cx| {
                        match update {
                            LiveUpdate::Event(ev) => v.chat.events.push(ev),
                            LiveUpdate::Status(line) => v.chat.activity = line,
                        }
                        cx.notify()
                    })
                    .is_err()
                {
                    return;
                }
            }
            let out = job.await;
            let _ = this.update(cx, |v, cx| {
                v.chat.cancel = None;
                v.chat.activity.clear();
                v.chat.turn_started = None;
                if v.closing {
                    if v.active.is_none() {
                        cx.quit()
                    }
                    return;
                }
                if reset_toggles {
                    v.chat.turn_overrides.clear();
                    v.chat.group_overrides.clear();
                    v.chat.open_tools.clear();
                }
                v.chat.force_follow = true;
                match out {
                    Err(_) => {
                        v.chat.error = Some("Unable to open the workspace session.".into());
                    }
                    Ok(LiveTurnResult {
                        engine,
                        result,
                        review,
                        events,
                    }) => {
                        v.chat.engine = Some(engine);
                        v.chat.events = events;
                        v.chat.review = match review {
                            Ok(review) => review,
                            Err(_) => {
                                v.chat.error = Some(
                                    "Cannot verify approval targets. Reject or start a new session."
                                        .into(),
                                );
                                None
                            }
                        };
                        match result {
                            Ok(sessions) => {
                                v.chat.sessions = sessions;
                                if writes && v.series.is_some() {
                                    v.preview_episode(cx)
                                }
                            }
                            Err(err) => {
                                v.chat.error = Some(if err.to_string().contains("Files changed") {
                                    "Files changed. Review again or reject the stale plan."
                                } else {
                                    "Agent operation stopped. Check the profile and workspace permissions."
                                }
                                .into())
                            }
                        }
                    }
                }
                v.pump(cx);
                cx.notify()
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let keep = this
                    .update(cx, |v, cx| {
                        if v.chat.cancel.is_some() {
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn user_bubble(&self, turn_idx: usize, user: &model::UserView, t: Theme) -> Div {
        let root = self
            .series
            .as_ref()
            .map(|s| s.root.as_path())
            .or_else(|| {
                self.session
                    .document
                    .as_ref()
                    .and_then(|d| d.input.document.path.parent())
            })
            .map(PathBuf::from);
        let mut bubble = column()
            .max_w(relative(0.92))
            .min_w_0()
            .p_3()
            .gap_1()
            .rounded(px(t.radius * 1.4))
            .bg(t.raised)
            .text_sm()
            .text_color(t.text)
            .line_height(px(20.));
        if !user.prompt.is_empty() {
            bubble = bubble.child(div().w_full().min_w_0().child(user.prompt.clone()));
        }
        if !user.chips.is_empty() {
            let mut chips = row().w_full().flex_wrap().gap_1().mt_1();
            for (ci, chip) in user.chips.iter().enumerate() {
                let sym = match chip.kind {
                    ContextChipKind::File => "file",
                    ContextChipKind::Directory => "folder",
                    ContextChipKind::Cue => "cc",
                    ContextChipKind::Episode => "cc",
                    ContextChipKind::Issue => "warn",
                    ContextChipKind::Glossary => "star",
                };
                let mut pill = row()
                    .id(("user-chip", turn_idx * 1000 + ci))
                    .gap_1()
                    .max_w(relative(1.))
                    .px_2()
                    .py_0p5()
                    .rounded(px(t.radius))
                    .bg(t.inset)
                    .text_xs()
                    .text_color(t.muted)
                    .child(icon(sym, t.muted).size(px(12.)))
                    .child(div().max_w(relative(0.85)).truncate().child(
                        if chip.kind == ContextChipKind::Glossary {
                            self.tr("Glossary", "术语表").to_owned()
                        } else {
                            chip.label.clone()
                        },
                    ));
                if let Some(path) = &chip.path {
                    let full = match (&root, path.is_absolute()) {
                        (Some(r), false) => r.join(path),
                        _ => path.clone(),
                    };
                    let tip = full.display().to_string();
                    pill = pill.tooltip(move |_, cx| cx.new(|_| dock::Hint(t, tip.clone())).into());
                }
                chips = chips.child(pill);
            }
            bubble = bubble.child(chips);
        }
        div().w_full().flex().justify_end().child(bubble)
    }

    fn reply_block(
        &self,
        kind: ReplyKind,
        text: &str,
        ref_seed: &mut usize,
        t: Theme,
        cx: &Context<Self>,
    ) -> Div {
        let mono = self
            .prefs
            .mono_font_family()
            .unwrap_or("monospace")
            .to_owned();
        let mut col = column()
            .w_full()
            .min_w_0()
            .text_sm()
            .line_height(px(21.))
            .text_color(t.text)
            .gap_2();
        let body = markdown::render(t, text, &mono);
        if kind == ReplyKind::AskUser {
            col = col.child(
                div()
                    .w_full()
                    .pl_3()
                    .border_l_2()
                    .border_color(t.accent)
                    .child(body),
            );
        } else {
            col = col.child(body);
        }
        if let Some(series) = &self.series {
            let words = text.split_whitespace().collect::<Vec<_>>();
            let mut refs = row().flex_wrap().gap_1();
            let mut count = 0usize;
            for pair in words.windows(2) {
                if count >= 8 {
                    break;
                }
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
                    let id = *ref_seed;
                    *ref_seed += 1;
                    count += 1;
                    refs = refs.child(
                        button(t, ("ref", id), format!("{} · #{n} →", ep.id), true)
                            .h(px(26.))
                            .px_2()
                            .text_xs()
                            .on_click(
                                cx.listener(move |v, _, _, cx| v.jump_path(&path, index, cx)),
                            ),
                    );
                }
            }
            if count > 0 {
                col = col.child(refs);
            }
        }
        col
    }

    fn tool_row(
        &self,
        turn_idx: usize,
        tool_row: &ToolRow,
        t: Theme,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let open_id = format!("tool-{turn_idx}-{}", tool_row.key);
        let is_open = self.chat.open_tools.contains(&open_id);
        let (sym, color) = match tool_row.state {
            ToolState::Running => ("play", t.accent),
            ToolState::Done => ("check", t.muted),
            ToolState::Failed => ("x", t.danger),
            ToolState::Cancelled => ("stop", t.warning),
        };
        let headline_color = match tool_row.state {
            ToolState::Failed => t.danger,
            ToolState::Running => t.text,
            _ => t.muted,
        };
        let mut right = String::new();
        if tool_row.state != ToolState::Running
            && let Some(ms) = tool_row.duration_ms
            && tool_row.detail.is_none()
        {
            right = format_duration_ms(ms);
        }
        let tip = match &tool_row.detail {
            Some(d) => format!("{} · {d}", tool_row.name),
            None => tool_row.name.clone(),
        };
        let mut row_el = row()
            .gap_2()
            .w_full()
            .px_2()
            .py_1()
            .rounded(px(t.radius))
            .hover(move |s| s.bg(t.raised))
            .child(icon(sym, color).size(px(12.)))
            .child(
                div()
                    .max_w(relative(0.62))
                    .truncate()
                    .text_color(headline_color)
                    .child(tool_row.headline.clone()),
            );
        if !right.is_empty() {
            row_el = row_el.child(div().flex_1());
        } else if let Some(detail) = &tool_row.detail {
            row_el = row_el.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(t.muted)
                    .child(detail.clone()),
            );
        }
        if !right.is_empty() {
            row_el = row_el.child(div().text_color(t.muted).child(right));
        }
        let mut wrap = column().w_full().gap_0p5().child(row_el);
        if is_open {
            let body_text = match (&tool_row.body, &tool_row.detail) {
                (Some(b), _) if b != tool_row.detail.as_deref().unwrap_or("") => Some(b.clone()),
                (_, Some(d)) => Some(d.clone()),
                _ => None,
            };
            let mut detail_col = column()
                .w_full()
                .p_2()
                .rounded(px(t.radius))
                .bg(t.inset)
                .text_xs()
                .line_height(px(18.))
                .text_color(t.muted)
                .gap_1()
                .child(tool_row.name.clone());
            if let Some(body) = body_text {
                detail_col = detail_col.child(
                    div()
                        .text_color(if tool_row.state == ToolState::Failed {
                            t.danger
                        } else {
                            t.text
                        })
                        .child(body),
                );
            }
            wrap = wrap.child(detail_col);
        }
        div()
            .id(gpui::SharedString::from(open_id.clone()))
            .cursor_pointer()
            .tooltip(move |_, cx| cx.new(|_| dock::Hint(t, tip.clone())).into())
            .on_click(cx.listener(move |v, _, _, cx| {
                if !v.chat.open_tools.remove(&open_id) {
                    v.chat.open_tools.insert(open_id.clone());
                }
                cx.notify();
            }))
            .child(wrap)
            .into_any_element()
    }

    fn group_block(
        &self,
        turn: &TurnView,
        turn_idx: usize,
        group_idx: usize,
        group: &model::GroupView,
        t: Theme,
        cx: &Context<Self>,
    ) -> Div {
        let gkey = format!("{turn_idx}-{}", group.key);
        let open = self
            .chat
            .group_overrides
            .get(&gkey)
            .copied()
            .unwrap_or_else(|| turn.default_group_open(group));
        let chevron = if open { "down" } else { "expand" };
        let title_color = if group.has_error {
            t.danger
        } else if !group.closed {
            t.text
        } else {
            t.muted
        };
        let mut col = column().w_full().gap_0p5();
        col = col.child(
            row()
                .id(gpui::SharedString::from(format!(
                    "grp-hdr-{turn_idx}-{group_idx}"
                )))
                .w_full()
                .gap_2()
                .px_1()
                .py_1()
                .rounded(px(t.radius))
                .cursor_pointer()
                .hover(move |s| s.bg(t.raised))
                .child(icon(chevron, t.muted).size(px(12.)))
                .child(
                    icon(group.icon, if group.has_error { t.danger } else { t.muted })
                        .size(px(13.)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(title_color)
                        .child(group.title.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted)
                        .child(format!("{}", group.tools.len())),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.chat.group_overrides.insert(gkey.clone(), !open);
                    cx.notify();
                })),
        );
        if open {
            let mut list = column()
                .w_full()
                .pl(px(24.))
                .pr(px(2.))
                .gap_0p5()
                .text_xs()
                .line_height(px(18.));
            for tool_row in &group.tools {
                list = list.child(self.tool_row(turn_idx, tool_row, t, cx));
            }
            col = col.child(list);
        }
        col
    }

    fn plan_card(&self, message: &str, calls: &[String], t: Theme) -> Div {
        let mono = self
            .prefs
            .mono_font_family()
            .unwrap_or("monospace")
            .to_owned();
        let mut col = column()
            .w_full()
            .min_w_0()
            .p_3()
            .gap_2()
            .rounded(px(t.radius))
            .bg(t.inset)
            .border_1()
            .border_color(t.line)
            .child(
                row()
                    .gap_2()
                    .text_xs()
                    .text_color(t.accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon("opts", t.accent).size(px(13.)))
                    .child(self.tr("Plan", "计划")),
            );
        if !message.trim().is_empty() {
            col = col.child(markdown::render(t, message, &mono));
        }
        if !calls.is_empty() {
            col = col.child(
                div()
                    .font_family(mono)
                    .text_xs()
                    .text_color(t.muted)
                    .child(calls.join(" → ")),
            );
        }
        col
    }

    fn notice_row(&self, text: &str, tone: NoticeTone, t: Theme) -> Div {
        let (color, sym) = match tone {
            NoticeTone::Muted => (t.muted, "info"),
            NoticeTone::Warning => (t.warning, "warn"),
            NoticeTone::Danger => (t.danger, "warn"),
        };
        row()
            .w_full()
            .items_start()
            .gap_2()
            .px_1()
            .py_1()
            .text_xs()
            .text_color(color)
            .child(div().pt(px(2.)).child(icon(sym, color).size(px(13.))))
            .child(div().flex_1().min_w_0().child(text.to_owned()))
    }

    pub(super) fn agent_panel(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let idle = self.chat.cancel.is_none();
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
        for (k, _) in [("plus", "New"), ("hist", "History"), ("undo", "Undo")] {
            let label = match k {
                "plus" => self.tr("New", "新建"),
                "hist" => self.tr("History", "历史"),
                _ => self.tr("Undo", "撤销"),
            };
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

        let max_off = self.chat.scroll.max_offset().y;
        let off_y = self.chat.scroll.offset().y;
        let near_bottom = (-off_y - max_off).abs() <= px(32.);
        let follow = self.chat.follow && (near_bottom || self.chat.force_follow);
        self.chat.follow = follow;
        self.chat.force_follow = false;

        let turns = model::build_turns(&self.chat.events, !idle, self.zh());
        let mut body = column()
            .id("agent-conversation")
            .w_full()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.chat.scroll)
            .gap_3()
            .p_3()
            .text_sm()
            .line_height(px(20.));

        let empty = turns.is_empty() && self.chat.sessions.is_empty();
        if empty && self.chat.review.is_none() {
            body = body.child(
                column()
                    .w_full()
                    .max_w(px(340.))
                    .flex_none()
                    .text_sm()
                    .line_height(px(21.))
                    .text_color(t.muted)
                    .gap_2()
                    .child(
                        if self.session.document.is_some() || self.series.is_some() {
                            self.tr(
                            "Ask for a wording review, timing check, or a summary of quality issues.",
                            "可以让助手检查用词、时间轴，或总结字幕质量问题。",
                        )
                        } else {
                            self.tr(
                            "Open a subtitle file or folder first, then ask for a timing or wording review.",
                            "先打开一个字幕文件或文件夹，再让助手检查时间轴或用词。",
                        )
                        },
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.muted)
                            .child(self.tr(
                            "Drop files here or drag them from Files to attach.",
                            "可直接把文件拖到这里，或从左侧“文件”列表拖入附件。",
                        )),
                    ),
            );
        }

        if !self.chat.sessions.is_empty() {
            let mut list = column()
                .w_full()
                .gap_1()
                .p_2()
                .rounded(px(t.radius))
                .bg(t.inset)
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .text_xs()
                        .text_color(t.muted)
                        .child(self.tr("Recent sessions", "最近会话")),
                );
            for (i, s) in self.chat.sessions.iter().enumerate() {
                let id = s.id.clone();
                list = list.child(
                    row()
                        .id(("history", i))
                        .w_full()
                        .px_2()
                        .py_1()
                        .rounded(px(t.radius))
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.raised))
                        .text_color(t.text)
                        .when(!idle, |r| r.opacity(0.5))
                        .child(div().flex_1().min_w_0().truncate().child(s.title.clone()))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if v.chat.cancel.is_none() {
                                v.turn(Action::Resume(id.clone()), cx);
                            }
                        })),
                );
            }
            body = body.child(list);
        }

        let mut ref_seed = 0usize;
        for (ti, turn) in turns.iter().enumerate() {
            if let Some(user) = &turn.user
                && (!user.prompt.is_empty() || !user.chips.is_empty())
            {
                body = body.child(self.user_bubble(ti, user, t));
            }
            let process_open = self
                .chat
                .turn_overrides
                .get(&ti)
                .copied()
                .unwrap_or_else(|| turn.default_process_open());
            if turn.has_process() {
                let label = if turn.running {
                    self.tr("Working", "正在处理").to_owned()
                } else {
                    let state = if turn.failed {
                        self.tr("Failed", "已失败")
                    } else if turn.stopped {
                        self.tr("Stopped", "已停止")
                    } else {
                        self.tr("Completed", "已完成")
                    };
                    let n = turn.tool_count;
                    if self.zh() {
                        format!("{state} · 共 {n} 次工具调用")
                    } else {
                        format!("{state} · {n} tool call{}", if n == 1 { "" } else { "s" })
                    }
                };
                let mut control = row()
                    .id(("turn-fold", ti))
                    .w_full()
                    .gap_1()
                    .px_1()
                    .py_1()
                    .text_xs()
                    .text_color(if turn.failed {
                        t.danger
                    } else if turn.running {
                        t.accent
                    } else {
                        t.muted
                    });
                if !turn.running {
                    control = control
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.raised))
                        .rounded(px(t.radius))
                        .child(
                            icon(if process_open { "down" } else { "expand" }, t.muted)
                                .size(px(12.)),
                        );
                } else {
                    control = control.child(icon("play", t.accent).size(px(11.)));
                }
                control = control.child(label);
                if !turn.running {
                    control = control.on_click(cx.listener(move |v, _, _, cx| {
                        let cur = v
                            .chat
                            .turn_overrides
                            .get(&ti)
                            .copied()
                            .unwrap_or(process_open);
                        v.chat.turn_overrides.insert(ti, !cur);
                        cx.notify();
                    }));
                }
                body = body.child(control);
            }
            for (bi, block) in turn.blocks.iter().enumerate() {
                match block {
                    Block::Group(group) => {
                        if process_open {
                            body = body.child(self.group_block(turn, ti, bi, group, t, cx));
                        }
                    }
                    Block::Reply { kind, text } => {
                        body = body.child(self.reply_block(*kind, text, &mut ref_seed, t, cx));
                    }
                    Block::Plan { message, calls } => {
                        body = body.child(self.plan_card(message, calls, t));
                    }
                    Block::Notice { text, tone } => {
                        body = body.child(self.notice_row(text, *tone, t));
                    }
                }
            }
            if turn.running {
                let elapsed = self
                    .chat
                    .turn_started
                    .map(|start| format_elapsed_secs(start.elapsed().as_secs()))
                    .unwrap_or_default();
                let status = if self.chat.activity.trim().is_empty() {
                    self.tr("Thinking…", "正在思考…").to_owned()
                } else {
                    self.chat.activity.lines().next().unwrap_or("").to_owned()
                };
                body = body.child(
                    row()
                        .w_full()
                        .gap_2()
                        .pt_1()
                        .text_xs()
                        .text_color(t.accent)
                        .child(icon("star", t.accent).size(px(13.)))
                        .child(div().flex_1().min_w_0().truncate().child(status))
                        .child(div().text_color(t.muted).child(elapsed)),
                );
            }
        }

        if let Some(review) = &self.chat.review {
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

        if follow {
            self.chat.scroll.scroll_to_bottom();
        }
        let conversation = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(body)
            .when(!follow, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom_3()
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            button(
                                t,
                                "jump-bottom",
                                self.tr("↓ Jump to latest", "↓ 回到最新"),
                                true,
                            )
                            .h(px(28.))
                            .text_xs()
                            .shadow_md()
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.chat.force_follow = true;
                                v.chat.follow = true;
                                v.chat.scroll.scroll_to_bottom();
                                cx.notify();
                            })),
                        ),
                )
            });

        let mut panel = column()
            .w(px(self.right))
            .h_full()
            .flex_none()
            .border_l_1()
            .border_color(t.line)
            .bg(t.surface)
            .child(header)
            .child(conversation)
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(t.tint.opacity(0.35)))
            .drag_over::<FileDrag>(move |s, _, _, _| s.bg(t.tint.opacity(0.35)))
            .on_drop(cx.listener(|v, drop: &ExternalPaths, _, cx| {
                v.chat.add_attachments(drop.paths().to_vec());
                cx.stop_propagation();
                cx.notify();
            }))
            .on_drop(cx.listener(|v, d: &FileDrag, _, cx| {
                v.chat.add_attachments([d.path.clone()]);
                cx.stop_propagation();
                cx.notify();
            }));

        if let Some(error) = &self.chat.error {
            panel = panel.child(
                row()
                    .items_start()
                    .gap_2()
                    .p_3()
                    .text_xs()
                    .text_color(t.warning)
                    .child(div().flex_1().min_w_0().child(error.clone())),
            );
        }

        let mut footer = column()
            .flex_none()
            .p_3()
            .when(compact, |d| d.p_2())
            .gap_2();

        if chat_review_buttons(self) {
            footer = footer.child(
                row()
                    .gap_2()
                    .justify_end()
                    .child(
                        button(t, "reject", self.tr("Reject", "拒绝"), true)
                            .on_click(cx.listener(|v, _, _, cx| v.turn(Action::Decide(false), cx))),
                    )
                    .child(
                        primary(
                            t,
                            "approve",
                            self.tr("Approve", "批准"),
                            self.idle() && self.chat.review.is_some(),
                        )
                        .when(self.chat.review.is_some(), |b| {
                            b.on_click(cx.listener(|v, _, _, cx| v.turn(Action::Decide(true), cx)))
                        }),
                    ),
            );
        } else if self
            .chat
            .engine
            .as_ref()
            .is_some_and(AgentEngine::timing_pending)
        {
            footer = footer.child(
                row()
                    .gap_1()
                    .flex_wrap()
                    .text_xs()
                    .child(self.tr("Reset to safe timings?", "重置为安全时间轴？"))
                    .child(
                        button(t, "reject-sync", self.tr("Dismiss", "忽略"), true).on_click(
                            cx.listener(|v, _, _, cx| {
                                if let Some(e) = &mut v.chat.engine {
                                    e.take_timing();
                                }
                                cx.notify()
                            }),
                        ),
                    )
                    .child(
                        button(t, "accept-sync", self.tr("Preview", "预览"), self.idle()).on_click(
                            cx.listener(|v, _, _, cx| {
                                if let Some(e) = &mut v.chat.engine {
                                    if let Err(msg) = v.timing.confirm(e.take_timing()) {
                                        v.chat.error = Some(msg.into())
                                    } else {
                                        v.terminal.visible = false
                                    }
                                }
                                cx.notify()
                            }),
                        ),
                    ),
            );
        } else if let Some(action) = self
            .chat
            .engine
            .as_ref()
            .and_then(AgentEngine::queue_suggestion)
        {
            footer = footer.child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .text_xs()
                    .child(format!("Queue · {action:?}"))
                    .child(
                        button(t, "dismiss-queue", self.tr("Dismiss", "忽略"), true).on_click(
                            cx.listener(|v, _, _, cx| {
                                if let Some(e) = &mut v.chat.engine {
                                    e.take_queue_suggestion();
                                }
                                cx.notify()
                            }),
                        ),
                    )
                    .child(
                        button(t, "apply-queue", self.tr("Confirm", "确认"), self.idle()).on_click(
                            cx.listener(|v, _, _, cx| {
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
                            }),
                        ),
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
        let profile = self
            .chat
            .profile
            .clone()
            .unwrap_or_else(|| "Default".into());
        let mock = self
            .session
            .config
            .as_ref()
            .and_then(|c| {
                c.file
                    .resolve(self.chat.profile.as_deref(), Default::default())
                    .ok()
            })
            .is_none_or(|s| s.0.decision_config().id == "mock");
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
        let composer_focused = self.chat.input.read(cx).focused(window);
        let mut card = column()
            .w_full()
            .min_w_0()
            .rounded(px(t.radius * 1.4))
            .border_1()
            .border_color(if composer_focused { t.accent } else { t.line })
            .bg(t.inset)
            .gap_1()
            .p_2();

        if !self.chat.attachments.is_empty() {
            let mut chips = row().w_full().flex_wrap().gap_1().p_1();
            for (i, path) in self.chat.attachments.iter().enumerate() {
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let full_tip = path.display().to_string();
                chips = chips.child(
                    row()
                        .id(("attach-chip", i))
                        .gap_1()
                        .max_w(relative(0.48))
                        .pl_2()
                        .pr_1()
                        .py_0p5()
                        .rounded(px(t.radius))
                        .bg(t.raised)
                        .border_1()
                        .border_color(t.line)
                        .text_xs()
                        .text_color(t.text)
                        .tooltip(move |_, cx| cx.new(|_| dock::Hint(t, full_tip.clone())).into())
                        .child(icon("file", t.muted).size(px(12.)))
                        .child(div().max_w(relative(0.8)).truncate().child(name))
                        .child(
                            div()
                                .id(("attach-remove", i))
                                .px_1()
                                .cursor_pointer()
                                .text_color(t.muted)
                                .hover(move |s| s.text_color(t.danger))
                                .child(icon("x", t.muted).size(px(11.)))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if i < v.chat.attachments.len() {
                                        v.chat.attachments.remove(i);
                                    }
                                    cx.stop_propagation();
                                    cx.notify();
                                })),
                        ),
                );
            }
            card = card.child(chips);
        }

        let file_tip = self.tr(
            "Attach files (or drop them here)",
            "附加文件（也可直接拖入）",
        );
        card = card.child(self.chat.input.clone()).child(
            row()
                .w_full()
                .justify_between()
                .gap_1()
                .child(
                    row()
                        .gap_1()
                        .min_w_0()
                        .flex_wrap()
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.muted)
                                .child(self.tr("Profile", "配置方案")),
                        )
                        .child(
                            div()
                                .w(px(if compact { 84. } else { 108. }))
                                .min_w_0()
                                .flex_none()
                                .child(profile_choice),
                        )
                        .when(mock, |r| {
                            r.child(div().text_xs().text_color(t.warning).child("Mock"))
                                .child(
                                    tool(t, "agent-config")
                                        .h(px(24.))
                                        .px_1()
                                        .text_xs()
                                        .child(self.tr("Config", "设置"))
                                        .on_click(cx.listener(|v, _, _, cx| {
                                            if v.idle() {
                                                v.editor = Some(Editor::new(&v.session, cx));
                                                cx.notify()
                                            }
                                        })),
                                )
                        }),
                )
                .child(
                    row()
                        .gap_1()
                        .flex_wrap()
                        .child(
                            tool(t, "attach-file")
                                .h(px(26.))
                                .px_1()
                                .text_xs()
                                .tooltip(move |_, cx| {
                                    cx.new(|_| dock::Hint(t, file_tip.into())).into()
                                })
                                .child(icon("file", t.muted).size(px(13.)))
                                .when(!compact, |b| b.child(self.tr("File", "文件")))
                                .on_click(cx.listener(|v, _, _, cx| v.pick_chat_attachments(cx))),
                        )
                        .child(if idle {
                            primary(t, "send", self.tr("Send", "发送"), true)
                                .h(px(28.))
                                .px_3()
                                .text_xs()
                                .tooltip({
                                    let tip = self.tr("Ctrl+Enter to send", "Ctrl+Enter 发送");
                                    move |_, cx| cx.new(|_| dock::Hint(t, tip.into())).into()
                                })
                                .on_click(cx.listener(|v, _, _, cx| v.send_composer(cx)))
                                .into_any_element()
                        } else {
                            button(t, "stop-agent", self.tr("Stop", "停止"), true)
                                .h(px(28.))
                                .px_2()
                                .text_xs()
                                .text_color(t.danger)
                                .on_click(cx.listener(|v, _, _, _| {
                                    if let Some(c) = &v.chat.cancel {
                                        c.cancel()
                                    }
                                }))
                                .into_any_element()
                        }),
                ),
        );
        footer = footer.child(card);
        panel.child(footer)
    }
}

fn chat_review_buttons(w: &Workspace) -> bool {
    w.chat.review.is_some()
        || w.chat
            .engine
            .as_ref()
            .and_then(AgentEngine::pending_approval_prompt)
            .is_some()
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
