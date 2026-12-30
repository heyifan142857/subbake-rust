use super::*;
use gpui::{MouseButton, ScrollStrategy};
use subbake_app::alignment::{Mode, Request};

impl Workspace {
    pub(super) fn toggle_timing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.timing.visible = !self.timing.visible;
        self.terminal.visible = false;
        self.timing.stop();
        self.drag_time = None;
        self.focus.focus(w, cx);
        cx.notify()
    }
    fn timing_request(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        let Some(doc) = &self.session.document else {
            return;
        };
        let mut req = Request {
            subtitle: doc.input.document.path.clone(),
            media: None,
            mode,
        };
        if matches!(req.mode, Mode::Shift { .. }) {
            self.run(Command::Align(req), cx);
            return;
        }
        self.picking = true;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                if matches!(req.mode, Mode::Reference) {
                    "Select timed reference subtitles"
                } else {
                    "Select matching media"
                }
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = this.update(cx, |v, cx| {
                v.picking = false;
                if let Ok(Ok(Some(mut paths))) = result
                    && let Some(path) = paths.pop()
                {
                    req.media = Some(path);
                    v.run(Command::Align(req), cx)
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn timeline(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let p = &self.timing;
        let mut panel = column()
            .flex_none()
            .bg(t.bg)
            .border_t_1()
            .border_color(t.line)
            .p_2()
            .gap_1()
            .text_xs()
            .overflow_hidden();
        if self.session.document.is_none() {
            return panel.child("Open a timed subtitle to align it.");
        }
        let ok = self.idle();
        let mut head = row()
            .gap_1()
            .flex_wrap()
            .child(
                button(t, "sync", "Auto sync…", ok)
                    .on_click(cx.listener(|v, _, _, cx| v.timing_request(Mode::AutoSync, cx))),
            )
            .child(
                button(t, "reference", "Reference…", ok)
                    .on_click(cx.listener(|v, _, _, cx| v.timing_request(Mode::Reference, cx))),
            )
            .child(
                button(t, "spoken", format!("Speech · {}", p.language()), ok).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.timing.next_language();
                        cx.notify()
                    }),
                ),
            )
            .child(
                button(t, "force", "Qwen…", ok)
                    .on_click(cx.listener(|v, _, _, cx| v.timing_request(v.timing.forced(), cx))),
            )
            .child(
                button(t, "manual", "Manual", ok).on_click(cx.listener(|v, _, _, cx| {
                    v.timing_request(
                        Mode::Shift {
                            offset_ms: 0,
                            scale: 1.,
                        },
                        cx,
                    )
                })),
            );
        let (Some(r), Some(time)) = (&p.review, p.time()) else {
            return panel
                .child(head)
                .child("Choose media for automatic sync or use Manual to adjust subtitle times.");
        };
        let i = p.index;
        let change = &r.preview.changes[i];
        head = head.child(
            button(
                t,
                "publish",
                format!("Export {} cues", r.decisions.iter().flatten().count()),
                ok,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                if v.idle()
                    && let Some(r) = v.timing.review.clone()
                {
                    v.run(Command::Publish(r), cx)
                }
            })),
        );
        panel = panel.child(head).child(format!(
            "#{}   {}–{} → {}–{} ms   {}",
            change.segment_id,
            change.original.start_ms,
            change.original.end_ms,
            time.start_ms,
            time.end_ms,
            change.warnings.join(" · ")
        ));
        let width = (width - 24.).max(1.);
        let span = (time.end_ms - time.start_ms) as f32;
        let range = span + 8000. / 2_f32.powi(p.zoom as i32);
        let ratio = range / width;
        let begin = time.start_ms as f32 - (range - span) / 2.;
        let mut track = row()
            .relative()
            .w(px(width))
            .h(px(48.))
            .bg(t.tint)
            .overflow_hidden();
        if let Some(a) = &r.preview.audio {
            let n = (width / 4.).max(1.) as usize;
            let heights = (0..n)
                .map(|j| {
                    let pos = |x: usize| {
                        ((begin - a.activity.origin as f32 + range * x as f32 / n as f32) / 20.)
                            as usize
                    };
                    a.peaks
                        .get(pos(j)..pos(j + 1).max(pos(j) + 1).min(a.peaks.len()))
                        .unwrap_or_default()
                        .iter()
                        .copied()
                        .max()
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>();
            let max = heights.iter().copied().max().unwrap_or(1).max(1);
            track = track.children(heights.into_iter().map(|h| {
                div()
                    .w(px(width / n as f32))
                    .border_r_1()
                    .border_color(t.bg)
                    .h(px(1. + 44. * h as f32 / max as f32))
                    .bg(t.muted)
            }));
        }
        for (edge, x, w) in [
            (0, (range - span) / 2. / ratio, span / ratio),
            (1, (range - span) / 2. / ratio, 6.),
            (2, (range + span) / 2. / ratio - 6., 6.),
        ] {
            track = track.child(
                div()
                    .absolute()
                    .left(px(x))
                    .w(px(w.max(1.)))
                    .h_full()
                    .border_1()
                    .border_color(t.accent)
                    .when(edge != 0, |el| el.bg(t.accent))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &gpui::MouseDownEvent, _, _| {
                            v.drag_time = Some((e.position.x.into(), ratio, edge))
                        }),
                    ),
            );
        }
        panel = panel.child(track);
        let mut tools = row().gap_1().flex_wrap();
        for (id, label) in [
            ("prev", "‹"),
            ("next", "›"),
            (
                "accept",
                if r.decisions[i].is_some() {
                    "Skip"
                } else {
                    "Accept"
                },
            ),
            ("left", "−50 ms"),
            ("right", "+50 ms"),
            ("out", "−"),
            ("in", "+"),
            ("play", "Play"),
            ("safe", "Safe only"),
            ("undo", "Undo"),
        ] {
            if id == "play" && r.preview.audio.is_none() {
                continue;
            }
            tools = tools.child(button(t, id, label, true).on_click(cx.listener(
                move |v, _, _, cx| {
                    let p = &mut v.timing;
                    let Some(r) = &mut p.review else { return };
                    match id {
                        "prev" | "next" => {
                            p.step(if id == "next" { 1 } else { -1 });
                            v.selected = Some(p.index);
                            v.scroll.scroll_to_item(p.index, ScrollStrategy::Center)
                        }
                        "accept" => r.toggle(p.index),
                        "left" => r.adjust(p.index, -50, -50),
                        "right" => r.adjust(p.index, 50, 50),
                        "safe" => r.select(false),
                        "undo" => r.undo(),
                        "out" => p.zoom = p.zoom.saturating_sub(1),
                        "in" => p.zoom = (p.zoom + 1).min(6),
                        _ => {
                            if let Err(e) = p.play() {
                                v.session.error = Some(e.to_string())
                            }
                        }
                    }
                    cx.notify()
                },
            )))
        }
        panel.child(tools)
    }
}
