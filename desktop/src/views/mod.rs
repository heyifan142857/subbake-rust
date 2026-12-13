mod preview;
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
    collapsed: bool,
}

impl Workspace {
    pub fn create(input: Option<PathBuf>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let view = cx.new(|cx: &mut Context<Self>| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            let mut view = Self {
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
                collapsed: false,
            };
            view.run(Command::Load, cx);
            view
        });
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |view, cx| {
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
        !self.picking && self.active.is_none()
    }

    fn run(&mut self, command: Command, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        self.menu = None;
        self.session.reset_status();
        self.next_id += 1;
        let id = self.next_id;
        let loading = matches!(command, Command::Load);
        cx.notify();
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
                    if view.closing {
                        cx.quit();
                        return;
                    }
                    match update {
                        Some(Update::Finished(Ok(outcome))) => view.finish(outcome, loading, cx),
                        Some(Update::Finished(Err(e))) if e.is_cancelled() => {
                            view.session.message = Some("任务已取消".into())
                        }
                        Some(Update::Finished(Err(e))) if loading => {
                            view.session.config_error = Some(tasks::message(&e))
                        }
                        Some(Update::Finished(Err(e))) => {
                            view.session.error = Some(tasks::message(&e))
                        }
                        _ => view.session.error = Some("后台任务意外退出，请重试".into()),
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
            Outcome::Opened(doc) => {
                session.document = Some(*doc);
                self.issues = false;
                self.selected = None;
                self.scroll = UniformListScrollHandle::new();
            }
            Outcome::Config(config) => {
                session.config = Some(*config);
                session.config_error = None;
                if !loading {
                    session.message = Some("设置已保存".into());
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
                    Some(path) => format!("已保存到 {}", path.display()),
                    None => format!(
                        "试运行完成，计划 {} 批，未写入字幕",
                        outcome.result.planned_batches.len()
                    ),
                });
                if let Some(document) = &mut session.document {
                    document.result = Some(*result);
                    self.issues = false;
                    self.selected = None;
                }
            }
        }
    }

    fn pick(&mut self, save: bool, cx: &mut Context<Self>) {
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
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("打开字幕".into()),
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
                    Err(error) => view.session.error = Some(format!("无法选择文件。{error}")),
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
            .min_h(px(46.))
            .flex_none()
            .border_t_1()
            .border_color(t.line)
            .text_color(t.muted)
            .text_sm();
        if let Some(active) = &self.active {
            let label = if active.cancelling {
                "正在取消…"
            } else {
                active.label
            };
            bar = bar.child(label);
            if let Some(p) = &active.progress {
                bar = bar.child(p.stage.clone());
                if let Some(total) = p.total.filter(|total| *total > 0) {
                    let ratio = (p.current as f32 / total as f32).min(1.);
                    bar = bar
                        .child(
                            div().flex_1().h(px(5.)).bg(t.raised).rounded_full().child(
                                div()
                                    .w(relative(ratio))
                                    .h_full()
                                    .rounded_full()
                                    .bg(t.accent),
                            ),
                        )
                        .child(format!("{} / {total}", p.current));
                }
            }
            return bar.justify_between().child(
                button(t, "cancel", "取消", !active.cancelling).on_click(cx.listener(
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
                        .child(format!("文件已存在，确认覆盖 {}？", path.display())),
                )
                .child(button(t, "decline", "取消", true).on_click(cx.listener(
                    |view, _, _, cx| {
                        view.session.pending = None;
                        cx.notify();
                    },
                )))
                .child(
                    button(t, "confirm", "确认覆盖", true)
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
            (t.muted, "打开字幕后自动进行本地质检".into())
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
                button(t, "reveal", "定位文件", true)
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            );
        }
        bar
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let idle = self.idle();
        let editing = self.editor.is_some();
        column()
            .size_full()
            .bg(t.panel)
            .text_color(t.text)
            .text_sm()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                if key.key == "o" && (key.modifiers.control || key.modifiers.platform) {
                    view.pick(false, cx);
                } else if key.key == "enter" && (key.modifiers.control || key.modifiers.platform) {
                    view.translate(cx);
                } else if key.key == "escape" {
                    if let Some(active) = &mut view.active {
                        active.cancel();
                    }
                    view.menu = None;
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
                    view.session.error = Some("请一次拖入一个字幕文件".into());
                    cx.notify();
                }
            }))
            .child(
                row()
                    .h(px(64.))
                    .flex_none()
                    .px_5()
                    .gap_3()
                    .border_b_1()
                    .border_color(t.line)
                    .child(
                        column()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .size(px(32.))
                            .bg(t.accent)
                            .rounded_lg()
                            .child(div().w(px(20.)).h(px(3.)).rounded_full().bg(t.bg))
                            .child(div().w(px(13.)).h(px(3.)).rounded_full().bg(t.bg)),
                    )
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .child("SubBake"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pl_4()
                            .text_color(t.muted)
                            .truncate()
                            .when_some(self.session.document.as_ref(), |el, d| {
                                el.child(
                                    d.input
                                        .document
                                        .path
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .into_owned(),
                                )
                            }),
                    )
                    .when(!editing, |el| {
                        el.child(
                            button(t, "open", "打开字幕", idle)
                                .on_click(cx.listener(|view, _, _, cx| view.pick(false, cx))),
                        )
                    })
                    .child(
                        button(t, "theme", if t.dark { "浅色" } else { "深色" }, true).on_click(
                            cx.listener(|view, _, _, cx| {
                                view.theme = Theme::new(!view.theme.dark);
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        button(
                            t,
                            "settings",
                            if editing { "返回工作台" } else { "设置" },
                            idle,
                        )
                        .on_click(cx.listener(|view, _, window, cx| {
                            if !view.idle() {
                                return;
                            }
                            view.menu = None;
                            view.session.reset_status();
                            view.focus.focus(window, cx);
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
                    .child(self.preview_panel(cx))
                    .when(self.session.document.is_some() && !self.collapsed, |el| {
                        el.child(self.sidebar(cx))
                    })
            })
            .child(self.footer(cx))
    }
}
