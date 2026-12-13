mod agent;
mod memory;
mod models;
mod preview;
mod report;
mod series;
use crate::components::{icon, tool};
mod settings;
mod sidebar;

use crate::components::{button, column, primary, row};
use crate::state::Session;
use crate::tasks::{self, Active, Command, Outcome, Update};
use crate::theme::Theme;
use futures_lite::future::FutureExt;
use gpui::{
    App, Context, Div, Entity, ExternalPaths, FocusHandle, FontWeight, KeyDownEvent,
    PathPromptOptions, UniformListScrollHandle, Window, div, prelude::*, px, relative,
};
use settings::Editor;
use std::path::PathBuf;

pub struct Workspace {
    series: Option<Box<subbake_app::workspace::Workspace>>,
    preview_id: u64,
    queue_view: bool,
    report: Option<subbake_app::inspection::ProjectReport>,
    memory: Option<memory::EditorState>,
    checked: std::collections::BTreeSet<String>,
    drag: Option<bool>,
    left: f32,
    right: f32,
    local: models::Local,
    session: Session,
    focus: FocusHandle,
    theme: Theme,
    active: Option<Active>,
    next_id: u64,
    picking: bool,
    closing: bool,
    startup: Option<PathBuf>,
    issues: bool,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    menu: Option<&'static str>,
    editor: Option<Editor>,
    options: bool,
    agent: bool,
    chat: agent::Chat,
}

impl Workspace {
    pub fn create(input: Option<PathBuf>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let view = cx.new(|cx: &mut Context<Self>| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            let mut view = Self {
                series: None,
                preview_id: 0,
                queue_view: false,
                report: None,
                memory: None,
                checked: Default::default(),
                drag: None,
                left: 248.,
                right: 400.,
                local: Default::default(),
                session: Session::default(),
                focus,
                theme: Theme::new(true),
                active: None,
                next_id: 0,
                picking: false,
                closing: false,
                startup: input,
                issues: false,
                selected: None,
                scroll: UniformListScrollHandle::new(),
                menu: None,
                editor: None,
                options: false,
                agent: false,
                chat: agent::Chat::new(cx),
            };
            view.run(Command::Load, cx);
            view
        });
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |view, cx| {
                let top = view.top_row();
                if let Some(s) = &mut view.series
                    && let Some(id) = s.snapshot.current.clone()
                {
                    s.snapshot.scroll.insert(id, top);
                }
                view.persist();
                if let Some(cancel) = &view.chat.cancel {
                    cancel.cancel();
                    view.closing = true;
                    if let Some(active) = &mut view.active {
                        active.cancel()
                    }
                    return false;
                }
                let Some(active) = &mut view.active else {
                    return true;
                };
                view.closing = true;
                active.cancel();
                cx.notify();
                false
            })
            .unwrap_or(true)
        });
        view
    }

    fn idle(&self) -> bool {
        !self.picking && self.active.is_none() && self.chat.cancel.is_none()
    }

    fn run(&mut self, command: Command, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        self.menu = None;
        self.options = false;
        self.session.reset_status();
        self.next_id += 1;
        let id = self.next_id;
        let episode = matches!(command, Command::Episode(_));
        let loading = matches!(command, Command::Load);
        cx.notify();
        let command = match command {
            Command::Open(path) if models::is_media(&path) && path.is_file() => {
                let mut settings = subbake_app::transcription::TranscriptionSettings::default();
                if let Some(Ok(c)) = self.session.config.as_ref().map(|c| c.settings()) {
                    subbake_app::transcription::apply_asr_configuration(&mut settings, &c)
                }
                self.local.speech.apply(&mut settings);
                Command::Media(path, Box::new(settings))
            }
            other => other,
        };
        let (active, updates) = match Active::start(id, command) {
            Ok(pair) => pair,
            Err(error) => {
                self.session.error = Some(error.to_string());
                return;
            }
        };
        self.active = Some(active);
        cx.spawn(async move |this, cx| {
            loop {
                let update = updates.recv().await.ok();
                let finished = !matches!(update, Some(Update::Progress(_)));
                let result = this.update(cx, |view, cx| {
                    let Some(active) = view.active.as_mut().filter(|a| a.id == id) else {
                        return;
                    };
                    cx.notify();
                    if let Some(Update::Progress(p)) = update {
                        active.progress = Some(p);
                        return;
                    }
                    view.active = None;

                    match update {
                        Some(Update::Finished(Ok(outcome))) => view.finish(outcome, loading, cx),
                        Some(Update::Finished(Err(e))) if e.is_cancelled() => {
                            view.session.message = Some("Task cancelled".into())
                        }
                        Some(Update::Finished(Err(e))) if loading => {
                            view.session.config_error = Some(tasks::message(&e))
                        }
                        Some(Update::Finished(Err(e))) => {
                            view.session.error = Some(tasks::message(&e))
                        }
                        _ => {
                            view.session.error =
                                Some("Worker stopped unexpectedly. Try again.".into())
                        }
                    }
                    if episode {
                        view.end_job(cx);
                    }
                    if view.closing && view.chat.cancel.is_none() {
                        cx.quit();
                        return;
                    }
                    if let Some(path) = view.startup.take() {
                        view.run(Command::Open(path), cx);
                    }
                });
                if finished || result.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn finish(&mut self, outcome: Outcome, loading: bool, cx: &mut Context<Self>) {
        let session = &mut self.session;
        match outcome {
            Outcome::Models(models) => {
                self.local.items = models;
                session.message = Some("Model status updated".into());
            }
            Outcome::Transcribed(doc, coarse) => {
                self.finish(Outcome::Opened(doc), false, cx);
                self.session.message = Some(
                    if coarse {
                        "Transcript saved · Approximate timing"
                    } else {
                        "Transcript saved · Aligned"
                    }
                    .into(),
                );
            }
            Outcome::Series(series) => {
                self.chat = agent::Chat::new(cx);
                self.memory = None;
                self.report = None;
                self.attach(series, cx)
            }
            Outcome::Episode(result) => self.record(*result, cx),
            Outcome::Opened(doc) => {
                self.chat = agent::Chat::new(cx);
                self.memory = None;
                self.report = None;
                self.series = None;
                self.preview_id += 1;
                self.queue_view = false;
                if let Some(c) = &mut session.config {
                    c.select_profile(c.file.default_profile.clone());
                }
                session.document = Some(*doc);
                self.issues = false;
                self.selected = None;
                self.scroll = UniformListScrollHandle::new();
            }
            Outcome::Config(config) => {
                session.config = Some(*config);
                session.config_error = None;
                if !loading {
                    session.message = Some("Settings saved".into());
                    if let Some(editor) = &mut self.editor {
                        editor.saved(session, cx);
                    }
                }
            }
            Outcome::Connected(text) => session.message = Some(text),
            Outcome::Confirm(request) => session.pending = Some(request),
            Outcome::Translated(result) => {
                let outcome = &result.outcome;
                session.message = Some(match &outcome.output_path {
                    Some(path) => format!("Saved to {}", path.display()),
                    None => format!(
                        "Dry run complete · {} batches planned · No file written",
                        outcome.result.planned_batches.len()
                    ),
                });
                if let Some(document) = &mut session.document {
                    document.flagged = document
                        .input
                        .quality
                        .issues
                        .iter()
                        .chain(result.outcome.quality.iter().flat_map(|q| &q.issues))
                        .map(|i| i.segment_id.clone())
                        .collect();
                    document.result = Some(*result);
                    self.issues = false;
                    self.selected = None;
                }
            }
        }
    }

    fn pick(&mut self, save: bool, cx: &mut Context<Self>) {
        self.dialog(save, false, cx)
    }
    fn dialog(&mut self, save: bool, folder: bool, cx: &mut Context<Self>) {
        if !self.idle() || self.editor.is_some() {
            return;
        }
        let dialog = if save {
            let Some(doc) = &self.session.document else {
                return;
            };
            let Some(Ok(settings)) = self.session.config.as_ref().map(|c| c.settings()) else {
                return;
            };
            let Ok(path) = doc
                .suggested(&settings)
                .and_then(|p| Ok(std::path::absolute(p)?))
            else {
                return;
            };
            let picker = cx.prompt_for_new_path(
                path.parent().unwrap_or(&path),
                path.file_name().and_then(|f| f.to_str()),
            );
            async move {
                picker
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())
            }
            .boxed_local()
        } else {
            let picker = cx.prompt_for_paths(PathPromptOptions {
                files: !folder,
                directories: folder,
                multiple: false,
                prompt: Some(
                    if folder {
                        "Open folder"
                    } else {
                        "Open subtitles"
                    }
                    .into(),
                ),
            });
            async move {
                picker
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())
                    .map(|paths| paths.and_then(|mut paths| paths.pop()))
            }
            .boxed_local()
        };
        self.menu = None;
        self.picking = true;
        self.session.reset_status();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = dialog.await;
            let _ = this.update(cx, |view, cx| {
                view.picking = false;
                match result {
                    Ok(Some(path)) if save => {
                        if let Some(doc) = &mut view.session.document {
                            doc.destination = Some(path);
                        }
                    }
                    Ok(Some(path)) => view.run(Command::Open(path), cx),
                    Ok(None) => {}
                    Err(error) => view.session.error = Some(format!("File picker failed. {error}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let mut bar = row()
            .px_5()
            .py_2()
            .gap_3()
            .min_h(px(74.))
            .flex_none()
            .border_t_1()
            .border_color(t.line)
            .text_color(t.muted)
            .text_sm();
        if let Some(active) = &self.active {
            let label = if active.cancelling {
                "Cancelling…"
            } else {
                active.label
            };
            let progress = active.progress.as_ref();
            let counts = progress.and_then(|p| {
                if let Some(detail) = &p.translation
                    && detail.segments_total > 0
                {
                    return Some((
                        detail.segments_completed,
                        detail.segments_total,
                        "subtitles".into(),
                    ));
                }
                p.total
                    .filter(|n| *n > 0)
                    .map(|n| (p.current, n, format!("{:?}", p.unit).to_lowercase()))
            });
            let detail = counts
                .as_ref()
                .map(|(done, total, unit)| format!("{done} of {total} {unit}"))
                .or_else(|| progress.map(|p| p.stage.replace('_', " ")))
                .unwrap_or_else(|| "Preheating…".into());
            bar = bar.child(
                column()
                    .gap_1()
                    .child(
                        div()
                            .text_color(t.text)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(div().text_xs().child(detail)),
            );
            let ratio = counts.map(|(done, total, _)| (done as f32 / total as f32).min(1.));
            bar = bar
                .child(
                    div().flex_1().h(px(7.)).rounded_full().bg(t.line).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(t.accent)
                            .w(relative(ratio.unwrap_or(0.))),
                    ),
                )
                .when_some(ratio, |bar, r| {
                    bar.child(
                        div()
                            .text_color(t.accent)
                            .child(format!("{:.0}%", r * 100.)),
                    )
                });
            if let Some(s) = &self.series {
                bar = bar.child(self.totals(s));
            }
            return bar.justify_between().child(
                button(t, "cancel", "Cancel", !active.cancelling).on_click(cx.listener(
                    |view, _, _, cx| {
                        if let Some(active) = &mut view.active {
                            active.cancel();
                            cx.notify();
                        }
                    },
                )),
            );
        }
        if let Some(pending) = &s.pending {
            let path = pending
                .output_path
                .as_deref()
                .unwrap_or(&pending.input_path);
            return bar
                .text_color(t.warning)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(format!("Replace existing file {}?", path.display())),
                )
                .child(button(t, "decline", "Cancel", true).on_click(cx.listener(
                    |view, _, _, cx| {
                        view.session.pending = None;
                        cx.notify();
                    },
                )))
                .child(
                    button(t, "confirm", "Replace", true)
                        .text_color(t.danger)
                        .on_click(cx.listener(|view, _, _, cx| {
                            if let Some(mut request) = view.session.pending.take() {
                                request.overwrite = true;
                                view.run(Command::Translate(request), cx);
                            }
                        })),
                );
        }
        let (color, message) = if let Some(error) = s.error.as_ref().or(s.config_error.as_ref()) {
            (t.danger, error.clone())
        } else if let Some(text) = &s.message {
            (t.accent, text.clone())
        } else if let Some(doc) = &s.document {
            (t.muted, doc.input.document.path.display().to_string())
        } else {
            (t.muted, "Open a file to check subtitles offline".into())
        };
        bar = bar
            .child(div().size(px(7.)).rounded_full().bg(color))
            .child(
                div()
                    .id("status")
                    .flex_1()
                    .min_w_0()
                    .max_h(px(72.))
                    .overflow_y_scroll()
                    .text_color(color)
                    .child(message),
            );
        if let Some(path) = s
            .document
            .as_ref()
            .and_then(|d| d.result.as_ref())
            .and_then(|r| r.outcome.output_path.clone())
        {
            bar = bar.child(
                button(t, "reveal", "Show in folder", true)
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            );
        }
        if self.editor.is_none() && (s.document.is_some() || self.series.is_some()) {
            bar = bar
                .child(
                    tool(t, "options")
                        .child(icon("opts", t.muted))
                        .child("Options")
                        .when(self.options, |b| b.bg(t.tint))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.options = !v.options;
                            v.agent = false;
                            v.menu = None;
                            cx.notify();
                        })),
                )
                .child(self.translate_button(cx));
        }
        bar
    }
    fn splitter(&self, right: bool, cx: &Context<Self>) -> Div {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(6.))
            .when(right, |d| d.left_0())
            .when(!right, |d| d.right_0())
            .cursor(gpui::CursorStyle::ResizeColumn)
            .hover(|d| d.bg(self.theme.tint))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |v, _, _, _| v.drag = Some(right)),
            )
    }
    fn toggle_agent(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_none() {
            self.agent = !self.agent;
            self.options = false;
            self.menu = None;
            cx.notify();
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let idle = self.idle();
        let editing = self.editor.is_some();
        let drawer = window.viewport_size().width
            < px(740.
                + self.right
                + if self.series.as_ref().is_some_and(|s| !s.snapshot.collapsed) {
                    self.left
                } else {
                    0.
                });
        let drawer_height = window.viewport_size().height - px(74.);
        let agent = self.agent && !editing;
        let options =
            self.options && !editing && (self.session.document.is_some() || self.series.is_some());
        let workspace = column()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.panel)
            .text_color(t.text)
            .text_sm()
            .bg(t.panel)
            .text_color(t.text)
            .text_sm()
            .child(
                row()
                    .h(px(56.))
                    .flex_none()
                    .px_5()
                    .gap_3()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .child("SubBake"),
                    )
                    .when_some(self.session.document.as_ref(), |el, _| {
                        el.child(div().text_color(t.muted).child("/"))
                            .child(icon("file", t.muted))
                    })
                    .child(
                        div().flex_1().min_w_0().truncate().child(
                            self.session
                                .document
                                .as_ref()
                                .and_then(|d| d.input.document.path.file_name())
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        ),
                    )
                    .when(!editing, |el| {
                        el.when(self.series.is_some(), |e| {
                            e.child(
                                button(t, "browser", "Episodes", true)
                                    .on_click(cx.listener(|v, _, _, cx| v.toggle_browser(cx))),
                            )
                        })
                        .child(
                            button(t, "folder", "Open Folder", idle)
                                .on_click(cx.listener(|v, _, _, cx| v.dialog(false, true, cx))),
                        )
                        .child(
                            tool(t, "open")
                                .child(icon("folder", t.text))
                                .child("Open File")
                                .when(idle, |b| {
                                    b.on_click(cx.listener(|v, _, _, cx| v.pick(false, cx)))
                                }),
                        )
                        .child(div().w(px(1.)).h(px(22.)).bg(t.line))
                        .child(
                            tool(t, "agent")
                                .when(agent, |b| b.bg(t.tint).text_color(t.accent))
                                .child(icon("star", t.accent))
                                .child("Agent")
                                .child(div().text_xs().text_color(t.muted).child("Ctrl J"))
                                .on_click(cx.listener(|v, _, _, cx| v.toggle_agent(cx))),
                        )
                    })
                    .when(editing, |el| {
                        el.child(
                            button(
                                t,
                                "theme",
                                if t.dark { "Light theme" } else { "Dark theme" },
                                true,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.theme = Theme::new(!v.theme.dark);
                                cx.notify();
                            })),
                        )
                    })
                    .child(
                        tool(t, "settings")
                            .child(icon("gear", t.muted))
                            .when(editing, |b| b.child("Back to workspace"))
                            .on_click(cx.listener(|view, _, window, cx| {
                                if !view.idle() {
                                    return;
                                }
                                view.menu = None;
                                view.session.reset_status();
                                view.focus.focus(window, cx);
                                view.local.page = false;
                                view.editor = if view.editor.is_some() {
                                    None
                                } else {
                                    Some(Editor::new(&view.session, cx))
                                };
                                cx.notify();
                            })),
                    ),
            )
            .child(if let Some(editor) = &self.editor {
                self.settings_panel(editor, cx)
            } else {
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .when(
                        self.series.as_ref().is_some_and(|s| !s.snapshot.collapsed)
                            && window.viewport_size().width >= px(640. + self.left),
                        |el| el.child(self.browser(cx)),
                    )
                    .child(if let Some(r) = &self.report {
                        self.report_panel(r, cx)
                    } else if let Some(e) = &self.memory {
                        self.memory_panel(e, cx)
                    } else {
                        self.preview_panel(cx)
                    })
                    .when(
                        self.series.as_ref().is_some_and(|s| !s.snapshot.collapsed)
                            && window.viewport_size().width < px(640. + self.left),
                        |el| {
                            el.child(
                                self.browser(cx)
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left_0()
                                    .occlude(),
                            )
                        },
                    )
                    .when(options, |el| {
                        el.child(
                            div()
                                .absolute()
                                .right_0()
                                .top_0()
                                .bottom_0()
                                .flex()
                                .occlude()
                                .child(self.sidebar(cx)),
                        )
                    })
            })
            .child(self.footer(cx));
        div()
            .flex()
            .size_full()
            .relative()
            .bg(t.panel)
            .text_color(t.text)
            .text_sm()
            .track_focus(&self.focus)
            .on_mouse_move(cx.listener(|v, e: &gpui::MouseMoveEvent, window, cx| {
                if let Some(right) = v.drag {
                    if e.pressed_button != Some(gpui::MouseButton::Left) {
                        v.drag = None;
                        return;
                    }
                    if right {
                        v.right = f32::from(window.viewport_size().width - e.position.x)
                            .clamp(360., 580.);
                    } else {
                        v.left = f32::from(e.position.x).clamp(224., 400.)
                    }
                    cx.notify()
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|v, _, _, _| {
                    if v.drag.take().is_some() {
                        v.persist();
                    }
                }),
            )
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "j" && (key.modifiers.control || key.modifiers.platform) {
                    view.toggle_agent(cx);
                } else if key.key == "o" && (key.modifiers.control || key.modifiers.platform) {
                    view.dialog(false, key.modifiers.shift, cx);
                } else if key.key == "b" && key.modifiers.control {
                    view.toggle_browser(cx);
                } else if key.key == "enter" && (key.modifiers.control || key.modifiers.platform) {
                    if !view.send_focused(window, cx)
                        && view.report.is_none()
                        && view.memory.is_none()
                        && view.editor.is_none()
                    {
                        view.translate(cx);
                    }
                } else if key.key == "escape" {
                    if let Some(active) = &mut view.active {
                        active.cancel();
                    }
                    view.menu = None;
                    view.options = false;
                    view.session.pending = None;
                    view.selected = None;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|view, drop: &ExternalPaths, _, cx| {
                if !view.idle() || view.editor.is_some() {
                    return;
                }
                if let [path] = drop.paths() {
                    view.run(Command::Open(path.clone()), cx);
                } else {
                    view.session.error = Some("Drop one subtitle file at a time".into());
                    cx.notify();
                }
            }))
            .child(workspace)
            .when(agent, |el| {
                el.child(
                    self.agent_panel(cx)
                        .relative()
                        .child(self.splitter(true, cx))
                        .when(drawer, |p| {
                            p.absolute().right_0().top_0().h(drawer_height).occlude()
                        }),
                )
            })
    }
}
