use super::*;
use gpui::{ScrollStrategy, uniform_list};
use subbake_app::inspection::QualitySeverity;

struct SegmentRow<'a> {
    flagged: bool,
    end: Option<&'a str>,
    start: Option<&'a str>,

    left: &'a str,
    right: Option<&'a str>,
}

impl Workspace {
    pub(super) fn preview_panel(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let panel = column().flex_1().min_w_0().bg(t.bg);
        let Some(doc) = &self.session.document else {
            if let Some(s) = &self.series {
                let current = s
                    .snapshot
                    .episodes
                    .iter()
                    .find(|e| Some(&e.id) == s.snapshot.current.as_ref());
                let mut empty = panel.items_center().justify_center().gap_4();
                if let Some(ep) = current {
                    empty = empty.child(div().text_2xl().child(ep.id.clone()));
                    if let Some(source) = &ep.source {
                        empty = empty.child(div().text_color(t.muted).child(source.label()));
                        if matches!(source, subbake_app::workspace::EpisodeSource::Audio(..)) {
                            empty = empty.child(
                                "Transcribe locally, then translate with the current profile.",
                            );
                        }
                        return empty.child(
                            primary(t, "translate-current", "Process episode", self.idle())
                                .on_click(cx.listener(|v, _, _, cx| v.enqueue("Current", cx))),
                        );
                    }
                    return empty.child("Needs attention · Select a source in Episodes.");
                }
                return empty.child("No episodes found in this folder.");
            }
            let bars = [
                8., 18., 34., 16., 26., 46., 25., 12., 34., 56., 33., 18., 29., 12., 22., 8.,
            ];
            return panel
                .items_center()
                .justify_center()
                .gap_4()
                .child(
                    row().h(px(72.)).gap_1().children(
                        bars.map(|h| div().w(px(5.)).h(px(h)).bg(t.accent).rounded_full()),
                    ),
                )
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Drop a subtitle, media file or folder here"),
                )
                .child(
                    div()
                        .text_color(t.muted)
                        .child("SRT   ·   VTT   ·   ASS / SSA   ·   TTML / DFXP   ·   TXT"),
                )
                .child(
                    primary(t, "choose", "Open file", self.idle())
                        .mt_4()
                        .px_6()
                        .h(px(40.))
                        .on_click(cx.listener(|v, _, _, cx| v.pick(false, cx))),
                );
        };
        let source = &doc.input.document.segments;
        let qa = &doc.input.quality;
        let result_qa = doc.result.as_ref().and_then(|r| r.outcome.quality.as_ref());
        let count = qa.issues.len() + result_qa.map_or(0, |report| report.issues.len());
        let tab = |id, name: &'static str, kind, n: usize, active| {
            let color = if active { t.accent } else { t.muted };
            tool(t, id)
                .h(px(50.))
                .rounded_none()
                .border_b_2()
                .border_color(if active { t.accent } else { t.bg })
                .child(icon(kind, color))
                .child(name)
                .child(div().text_color(color).child(n.to_string()))
        };
        let tabs = row()
            .px_5()
            .gap_4()
            .flex_none()
            .border_b_1()
            .border_color(t.line)
            .child(
                tab("compare", "Subtitles", "cc", source.len(), !self.issues).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.issues = false;
                        cx.notify();
                    }),
                ),
            )
            .child(
                tab("issues", "Issues", "warn", count, self.issues).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.issues = true;
                        cx.notify();
                    },
                )),
            )
            .child(div().flex_1())
            .when_some(
                self.session.config.as_ref().and_then(|c| c.settings().ok()),
                |el, s| {
                    let opts = s.translation;
                    el.child(
                        tool(t, "summary")
                            .text_color(t.muted)
                            .child(div().truncate().child(format!(
                                "{}  →  {}",
                                sidebar::language_name(&opts.source_language),
                                sidebar::language_name(&opts.target_language)
                            )))
                            .child(
                                div()
                                    .pl_3()
                                    .text_color(t.text)
                                    .child(opts.mode.as_str().to_ascii_uppercase()),
                            )
                            .child(icon("down", t.muted))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.options = !v.options;
                                v.menu = None;
                                v.agent = false;
                                cx.notify();
                            })),
                    )
                },
            );
        let mut panel = panel.child(tabs);
        if self.issues {
            if count == 0 {
                return panel.child(div().p_6().text_color(t.accent).child("No issues found"));
            }
            return panel.child(
                uniform_list(
                    "qa",
                    count,
                    cx.processor(|view, range: std::ops::Range<usize>, _, cx| {
                        let Some(doc) = &view.session.document else {
                            return Vec::new();
                        };
                        let t = view.theme;
                        let issues = &doc.input.quality.issues;
                        range
                            .filter_map(|index| {
                                let (issue, origin) = if let Some(issue) = issues.get(index) {
                                    (issue, "Original")
                                } else {
                                    let report = doc.result.as_ref()?.outcome.quality.as_ref()?;
                                    (report.issues.get(index - issues.len())?, "Translation")
                                };
                                let id = issue.segment_id.clone();
                                let error = issue.severity == QualitySeverity::Error;
                                Some(
                                    row()
                                        .id(("issue", index))
                                        .w_full()
                                        .h(px(60.))
                                        .px_5()
                                        .gap_4()
                                        .border_b_1()
                                        .border_color(t.line)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(t.raised))
                                        .child(
                                            div()
                                                .text_color(if error {
                                                    t.danger
                                                } else {
                                                    t.warning
                                                })
                                                .child(if error { "Error" } else { "Warning" }),
                                        )
                                        .child(format!("{origin} · {id}"))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .child(issue.message.clone()),
                                        )
                                        .child(div().text_color(t.accent).child("Show →"))
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            if let Some(ix) =
                                                v.session.document.as_ref().and_then(|d| {
                                                    d.input
                                                        .document
                                                        .segments
                                                        .iter()
                                                        .position(|s| s.id == id)
                                                })
                                            {
                                                v.issues = false;
                                                v.selected = Some(ix);
                                                v.scroll.scroll_to_item(ix, ScrollStrategy::Center);
                                                cx.notify();
                                            }
                                        })),
                                )
                            })
                            .collect()
                    }),
                )
                .flex_1()
                .min_h_0(),
            );
        }
        panel = panel.child(
            row()
                .flex_none()
                .px_5()
                .gap_4()
                .h(px(44.))
                .text_color(t.muted)
                .child(div().w(px(36.)).child("#"))
                .child(div().w(px(110.)).child("Time"))
                .child(div().flex_1().child("Original"))
                .child(div().flex_1().child("Translation"))
                .child(div().w(px(18.))),
        );
        if source.is_empty() {
            return panel.child(div().p_5().child("No subtitles to display"));
        }
        panel = panel.child(
            uniform_list(
                "segments",
                source.len(),
                cx.processor(|view, range: std::ops::Range<usize>, _, cx| {
                    let t = view.theme;
                    range
                        .filter_map(|ix| {
                            let SegmentRow {
                                start,
                                left,
                                right,
                                flagged,
                                ..
                            } = view.segment(ix)?;
                            Some(
                                row()
                                    .id(("segment", ix))
                                    .w_full()
                                    .px_5()
                                    .gap_4()
                                    .h(px(60.))
                                    .text_base()
                                    .line_height(px(22.))
                                    .border_b_1()
                                    .border_color(t.line)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.raised))
                                    .when(view.selected == Some(ix), |el| el.bg(t.tint))
                                    .child(
                                        div()
                                            .w(px(36.))
                                            .text_sm()
                                            .text_color(t.muted)
                                            .child((ix + 1).to_string()),
                                    )
                                    .child(
                                        column()
                                            .w(px(110.))
                                            .font_family("monospace")
                                            .text_xs()
                                            .text_color(t.muted)
                                            .gap_1()
                                            .child(start.map_or_else(|| "—".into(), str::to_owned)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .max_h(px(44.))
                                            .line_clamp(2)
                                            .child(left.replace('\n', "  ")),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .max_h(px(44.))
                                            .line_clamp(2)
                                            .text_color(if right.is_some() {
                                                t.text
                                            } else {
                                                t.muted
                                            })
                                            .child(right.unwrap_or("—").replace('\n', "  ")),
                                    )
                                    .child(
                                        div()
                                            .w(px(18.))
                                            .when(flagged, |el| el.child(icon("warn", t.warning))),
                                    )
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.selected = (v.selected != Some(ix)).then_some(ix);
                                        cx.notify();
                                    })),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0(),
        );
        if let Some(ix) = self.selected
            && let Some(SegmentRow {
                left,
                right,
                start,
                end,
                ..
            }) = self.segment(ix)
        {
            panel = panel.child(
                column()
                    .bg(t.panel)
                    .border_t_1()
                    .border_color(t.line)
                    .px_5()
                    .py_3()
                    .gap_2()
                    .child(
                        row()
                            .justify_between()
                            .child(format!("Subtitle #{}", ix + 1))
                            .when_some(start.zip(end), |el, (a, b)| el.child(format!("{a} – {b}")))
                            .child(
                                button(t, "close-detail", "Close", true).on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.selected = None;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        column()
                            .id(("detail", ix))
                            .gap_2()
                            .max_h(px(110.))
                            .overflow_y_scroll()
                            .child(left.to_owned())
                            .when_some(right, |el, text| {
                                el.child(div().text_color(t.accent).child(text.to_owned()))
                            }),
                    ),
            );
        }
        panel
    }

    fn segment(&self, index: usize) -> Option<SegmentRow<'_>> {
        let doc = self.session.document.as_ref()?;
        let original = doc.input.document.segments.get(index)?;
        let pair = doc.result.as_ref().and_then(|r| r.comparison.as_ref());
        let left = pair
            .and_then(|p| {
                p.source
                    .get(index)
                    .filter(|s| s.id == original.id)
                    .or_else(|| p.source.iter().find(|s| s.id == original.id))
            })
            .unwrap_or(original);
        let right = pair
            .and_then(|p| {
                p.translated
                    .get(index)
                    .filter(|s| s.id == left.id)
                    .or_else(|| p.translated.iter().find(|s| s.id == left.id))
            })
            .or_else(|| {
                doc.saved
                    .as_ref()?
                    .document
                    .segments
                    .get(index)
                    .filter(|s| s.id == left.id)
            });
        Some(SegmentRow {
            flagged: doc.flagged.contains(&original.id),
            end: left.end.as_deref(),
            start: left.start.as_deref(),

            left: &left.text,
            right: right.map(|s| s.text.as_str()),
        })
    }
}
