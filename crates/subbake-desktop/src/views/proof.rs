use super::*;
use crate::{
    components::input::Input,
    state::{Change, EditKind},
};
use subbake_app::{
    inspection::QualityReport,
    proofreading::{Revision, Suggestion},
};

pub(super) struct Editor {
    index: usize,
    input: Entity<Input>,
    observed: String,
    timer: Option<gpui::Task<()>>,
    _observe: gpui::Subscription,
    pub(super) suggestion: Option<String>,
    closing: bool,
}

impl Workspace {
    pub(super) fn edit_cue(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.idle()
            || self.issues
            || self.memory.is_some()
            || self.report.is_some()
            || self.session.pending.is_some()
        {
            return;
        }
        let Some(index) = self.selected else { return };
        let Some(doc) = &self.session.document else {
            return;
        };
        let Some(cue) = doc.pair().and_then(|p| p.translated.get(index)) else {
            return;
        };
        let input = Input::composer(cx);
        input.update(cx, |v, cx| {
            v.set_text(cue.text.clone());
            v.focus_all(w, cx);
        });
        let observed = cue.text.clone();
        let observe = cx.observe(&input, |v, input, cx| {
            let Some(p) = &mut v.proof else { return };
            if p.input != input || p.observed == input.read(cx).text || input.read(cx).composing() {
                return;
            }
            p.observed.clone_from(&input.read(cx).text);
            p.closing = false;
            v.session.reset_status();
            v.schedule_save(cx);
            cx.notify();
        });
        self.menu = None;
        self.session.reset_status();
        self.proof = Some(Editor {
            index,
            input,
            observed,
            timer: None,
            _observe: observe,
            suggestion: None,
            closing: false,
        });
        cx.notify();
    }

    pub(super) fn proof_dirty(&self, cx: &App) -> bool {
        let Some(p) = &self.proof else { return false };
        self.session
            .document
            .as_ref()
            .and_then(|d| d.pair())
            .and_then(|pair| pair.translated.get(p.index))
            .is_some_and(|s| s.text != p.input.read(cx).text)
    }

    pub(super) fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.proof {
            p.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1200))
                    .await;
                let _ = this.update(cx, |v, cx| v.revise(EditKind::Change, false, cx));
            }));
        }
    }

    fn revise(&mut self, kind: EditKind, close: bool, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        let dirty = self.proof_dirty(cx);
        let (Some(p), Some(d)) = (&mut self.proof, &self.session.document) else {
            return;
        };
        let (Some(pair), Some(output)) = (d.pair(), d.output_path()) else {
            return;
        };
        let Some(current) = pair.translated.get(p.index) else {
            return;
        };
        if p.input.read(cx).composing() {
            return;
        }
        if dirty && kind != EditKind::Change {
            if kind == EditKind::Undo {
                p.input.update(cx, |v, cx| {
                    v.set_text(current.text.clone());
                    cx.notify();
                });
                self.session.reset_status();
                cx.notify();
            }
            return;
        }
        let change = match kind {
            EditKind::Undo => d.history.undo.last().cloned(),
            EditKind::Redo => d.history.redo.last().cloned(),
            EditKind::Change => {
                let after = p.input.read(cx).text.clone();
                if current.text == after {
                    if close {
                        self.proof = None;
                        cx.notify();
                    }
                    return;
                }
                Some(Change {
                    index: p.index,
                    before: current.text.clone(),
                    after,
                })
            }
        };
        let Some(change) = change else { return };
        let text = if kind == EditKind::Undo {
            &change.before
        } else {
            &change.after
        };
        p.closing = close;
        p.suggestion = None;
        let edit = Revision {
            original: d.input.document.clone(),
            comparison: pair.clone(),
            output: output.to_owned(),
            index: change.index,
            text: text.clone(),
        };
        self.run(Command::Revise(Box::new(edit), kind, change), cx);
    }

    pub(super) fn finish_change(
        &mut self,
        kind: EditKind,
        change: Change,
        quality: QualityReport,
        cx: &mut Context<Self>,
    ) {
        let (Some(p), Some(d)) = (&mut self.proof, &mut self.session.document) else {
            return;
        };
        let index = change.index;
        let text = if kind == EditKind::Undo {
            change.before.clone()
        } else {
            change.after.clone()
        };
        d.revised(kind, change, quality);
        self.selected = Some(index);
        p.index = index;
        if kind != EditKind::Change {
            p.observed.clone_from(&text);
            p.input.update(cx, |i, cx| {
                i.set_text(text.clone());
                cx.notify()
            });
            self.scroll
                .scroll_to_item(index, gpui::ScrollStrategy::Center);
        }
        self.session.message = Some(format!("Saved subtitle #{}", index + 1));
        if p.input.read(cx).text != text {
            self.schedule_save(cx);
        } else if p.closing {
            self.proof = None;
        }
        self.refresh_find(false, cx);
        cx.notify();
    }

    fn suggest_cue(&mut self, cx: &mut Context<Self>) {
        if !self.idle() || self.proof_dirty(cx) {
            return;
        }
        let (Some(p), Some(d), Some(c)) = (
            &mut self.proof,
            &self.session.document,
            &self.session.config,
        ) else {
            return;
        };
        let Some(source) = d.pair().and_then(|pair| pair.source.get(p.index)) else {
            return;
        };
        match c.settings() {
            Ok(settings) => {
                p.suggestion = None;
                self.run(
                    Command::Suggest(Box::new(Suggestion {
                        source: source.clone(),
                        settings,
                    })),
                    cx,
                )
            }
            Err(e) => {
                self.session.error = Some(tasks::message(&e));
                cx.notify();
            }
        }
    }

    fn dismiss_proof(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(job) = &mut self.active {
            if job.suggesting {
                job.cancel();
            }
        } else {
            self.proof = None;
            self.focus.focus(w, cx);
        }
        cx.notify()
    }
    pub(super) fn proof_key(
        &mut self,
        k: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (k.modifiers.control, k.key.as_str()) {
            (_, "escape") => self.dismiss_proof(w, cx),
            (true, "s") => self.revise(EditKind::Change, false, cx),
            (true, "enter") => self.revise(EditKind::Change, true, cx),
            (true, "z" | "y") => self.revise(
                if k.modifiers.shift || k.key == "y" {
                    EditKind::Redo
                } else {
                    EditKind::Undo
                },
                false,
                cx,
            ),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn proof_dialog(&self, p: &Editor, cx: &Context<Self>) -> Div {
        let Some(d) = &self.session.document else {
            return div();
        };
        let Some(source) = d.pair().and_then(|pair| pair.source.get(p.index)) else {
            return div();
        };
        let t = self.theme;
        let dirty = self.proof_dirty(cx);
        let idle = self.idle();
        let undo = idle && (dirty || !d.history.undo.is_empty());
        let redo = idle && !dirty && !d.history.redo.is_empty();
        let settings = self.session.config.as_ref().and_then(|c| c.settings().ok());
        let status = if let Some(job) = &self.active {
            job.label
        } else if let Some(e) = &self.session.error {
            e
        } else if dirty {
            "Unsaved · Auto-saving after a pause"
        } else {
            "Saved · Auto-save on"
        };
        let panel =
            column()
                .w(px(600.))
                .max_w_full()
                .max_h_full()
                .p_5()
                .gap_3()
                .bg(t.popover)
                .border_1()
                .border_color(t.line)
                .rounded_lg()
                .shadow_lg()
                .child(
                    row()
                        .gap_2()
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("Edit translation  ·  #{}", p.index + 1)),
                        )
                        .child(div().flex_1())
                        .child(button(t, "proof-undo", "Undo", undo).on_click(
                            cx.listener(|v, _, _, cx| v.revise(EditKind::Undo, false, cx)),
                        ))
                        .child(button(t, "proof-redo", "Redo", redo).on_click(
                            cx.listener(|v, _, _, cx| v.revise(EditKind::Redo, false, cx)),
                        )),
                )
                .child(
                    div().text_xs().text_color(t.muted).truncate().child(
                        d.output_path()
                            .and_then(|p| p.file_name())
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    ),
                )
                .child(
                    div()
                        .id("proof-source")
                        .max_h(px(95.))
                        .overflow_y_scroll()
                        .child(source.text.clone()),
                )
                .child(div().text_xs().text_color(t.muted).child("TRANSLATION"))
                .child(p.input.clone())
                .child(
                    div()
                        .text_sm()
                        .text_color(if self.session.error.is_some() {
                            t.danger
                        } else {
                            t.muted
                        })
                        .child(status.to_owned()),
                )
                .when_some(p.suggestion.as_ref(), |d, s| {
                    d.child(
                        column()
                            .gap_2()
                            .bg(t.tint)
                            .p_3()
                            .rounded_md()
                            .child(div().text_xs().text_color(t.accent).child("SUGGESTION"))
                            .child(
                                div()
                                    .id("proof-suggestion")
                                    .max_h(px(104.))
                                    .overflow_y_scroll()
                                    .child(s.clone()),
                            )
                            .child(
                                row()
                                    .gap_2()
                                    .child(
                                        button(t, "accept-cue", "Use suggestion", idle && !dirty)
                                            .on_click(cx.listener(|v, _, _, cx| {
                                                if v.idle()
                                                    && !v.proof_dirty(cx)
                                                    && let Some(p) = &mut v.proof
                                                    && let Some(s) = p.suggestion.take()
                                                {
                                                    p.input.update(cx, |i, cx| {
                                                        i.set_text(s);
                                                        cx.notify();
                                                    });
                                                    v.revise(EditKind::Change, false, cx);
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(button(t, "reject-cue", "Dismiss", true).on_click(
                                        cx.listener(|v, _, _, cx| {
                                            if let Some(p) = &mut v.proof {
                                                p.suggestion = None;
                                                cx.notify();
                                            }
                                        }),
                                    )),
                            ),
                    )
                })
                .when_some(settings.as_ref(), |d, s| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(t.muted)
                            .truncate()
                            .child(format!(
                                "{}  →  {}  ·  {}  ·  {}",
                                s.translation.source_language,
                                s.translation.target_language,
                                s.backend.model,
                                if s.backend.id == "mock" {
                                    "Mock"
                                } else {
                                    "One cue · May incur charges"
                                }
                            )),
                    )
                })
                .child(
                    row()
                        .gap_2()
                        .child(
                            button(
                                t,
                                "proof-suggest",
                                "Retranslate",
                                idle && !dirty && settings.is_some(),
                            )
                            .on_click(cx.listener(|v, _, _, cx| v.suggest_cue(cx))),
                        )
                        .child(div().flex_1())
                        .when(dirty, |r| {
                            r.child(
                                button(t, "proof-discard", "Discard draft", idle)
                                    .on_click(cx.listener(|v, _, w, cx| v.dismiss_proof(w, cx))),
                            )
                        })
                        .child(
                            primary(
                                t,
                                "proof-done",
                                if dirty { "Save & close" } else { "Done" },
                                idle,
                            )
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.revise(EditKind::Change, true, cx);
                                if v.proof.is_none() {
                                    v.focus.focus(w, cx);
                                }
                            })),
                        ),
                );
        let panel = if self.prefs.motion {
            panel
                .with_animation(
                    "proof-dialog-enter",
                    Animation::new(Duration::from_millis(
                        (140.0 * self.prefs.pace_factor()).round() as u64,
                    ))
                    .with_easing(ease_out_quint()),
                    |d, delta| d.opacity(delta),
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x09070699))
            .p_4()
            .child(panel)
    }
}
