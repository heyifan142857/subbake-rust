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
    pub(super) fn preview_panel(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let panel = column().relative().flex_1().min_h_0().min_w_0().bg(t.bg);
        let Some(doc) = &self.session.document else {
            if self.series.is_some() {
                return panel
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_color(t.muted)
                    .child(icon("cc", t.muted).size(px(30.)))
                    .child(if self.session.error.is_some() {
                        "Unable to open subtitles. Select a file to retry."
                    } else if self.tabs.active_path().is_some() {
                        "Opening subtitles…"
                    } else {
                        "Select a file in the sidebar"
                    })
                    .child(
                        div()
                            .text_xs()
                            .child("Ctrl P   Quick open     ·     Ctrl B   Toggle sidebar"),
                    );
            }
            return self.welcome(cx);
        };
        let source = &doc.input.document.segments;
        let qa = &doc.input.quality;
        let result_qa = doc.output_quality();
        let count = qa.issues.len() + result_qa.map_or(0, |report| report.issues.len());
        let tab = |id, name: &'static str, kind, n: usize, active| {
            let color = if active { t.accent } else { t.muted };
            tool(t, id)
                .h(px(42.))
                .rounded_none()
                .border_b_2()
                .border_color(if active { t.accent } else { t.bg })
                .child(icon(kind, color))
                .when(width >= 450., |d| d.child(name))
                .child(
                    div()
                        .rounded(px(t.radius * 0.7))
                        .px_1()
                        .text_xs()
                        .bg(if active { t.tint } else { t.raised })
                        .text_color(color)
                        .child(n.to_string()),
                )
        };
        let tabs = row()
            .px_5()
            .gap_4()
            .when(width < 600., |d| d.gap_1().px_2())
            .overflow_hidden()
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
                        v.find = None;
                        v.issues = true;
                        cx.notify();
                    },
                )),
            )
            .child(div().flex_1())
            .when_some(
                self.session.config.as_ref().and_then(|c| c.settings().ok()),
                |el, s| {
                    if width < 820. {
                        return el;
                    }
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
                                v.toggle_options(cx);
                            })),
                    )
                },
            );
        let tabs = tabs.child(
            tool(t, "search-subtitles")
                .h(px(27.))
                .px_1()
                .child(
                    icon(
                        "search",
                        if self.find.is_some() {
                            t.accent
                        } else {
                            t.muted
                        },
                    )
                    .size(px(16.)),
                )
                .tooltip(move |_, cx| {
                    cx.new(|_| dock::Hint(t, "Find in subtitles · Ctrl F".into()))
                        .into()
                })
                .on_click(cx.listener(|v, _, w, cx| {
                    if v.find.is_some() {
                        v.close_find(w, cx)
                    } else {
                        v.open_find(false, w, cx)
                    }
                })),
        );
        let mut panel = panel.child(tabs.child(self.translate_button(width, cx)));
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
                                    let report = doc.output_quality()?;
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
        if let Some(f) = &self.find {
            panel = panel.child(self.find_bar(f, width, cx));
        }
        // Keep the original legible when both side docks are open.
        let compact = width < 640.;
        let compare = !compact || doc.result.is_some() || doc.saved.is_some();
        let number_width = (source.len().to_string().len() as f32 * 9.).max(36.);
        let time_width = if compact { 92. } else { 110. };
        panel = panel.child(
            row()
                .flex_none()
                .px_5()
                .gap_4()
                .when(compact, |r| r.gap_2().px_3())
                .h(px(44.))
                .text_color(t.muted)
                .child(
                    div()
                        .w(px(number_width))
                        .flex_none()
                        .whitespace_nowrap()
                        .child("#"),
                )
                .child(div().w(px(time_width)).child("Time"))
                .child(div().flex_1().child("Original"))
                .when(compare, |r| r.child(div().flex_1().child("Translation")))
                .child(div().w(px(18.))),
        );
        if source.is_empty() {
            return panel.child(div().p_5().child("No subtitles to display"));
        }
        panel = panel.child(
            uniform_list(
                "segments",
                source.len(),
                cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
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
                                    .when(compact, |r| r.gap_2().px_3())
                                    .h(px(60.))
                                    .text_base()
                                    .when(compact, |r| r.text_sm())
                                    .line_height(px(22.))
                                    .border_b_1()
                                    .border_color(t.line)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.raised))
                                    .when(view.selected == Some(ix), |el| el.bg(t.tint))
                                    .child(
                                        div()
                                            .w(px(number_width))
                                            .flex_none()
                                            .whitespace_nowrap()
                                            .text_sm()
                                            .text_color(t.muted)
                                            .child((ix + 1).to_string()),
                                    )
                                    .child(
                                        column()
                                            .w(px(time_width))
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
                                            .child(view.highlighted(left, find::Scope::Original)),
                                    )
                                    .when(compare, |r| {
                                        r.child(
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
                                                .child(right.map_or_else(
                                                    || gpui::StyledText::new("—"),
                                                    |text| {
                                                        view.highlighted(
                                                            text,
                                                            find::Scope::Translation,
                                                        )
                                                    },
                                                )),
                                        )
                                    })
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
            let copy = |id, label: &'static str, text: &str| {
                let content = text.to_owned();
                tool(t, id)
                    .h(px(26.))
                    .text_xs()
                    .child(icon("copy", t.muted).size(px(14.)))
                    .when(width >= 650., |d| d.child(label))
                    .tooltip(move |_, cx| cx.new(|_| dock::Hint(t, format!("Copy {label}"))).into())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(content.clone()));
                        v.session.message = Some(format!("Copied {label} · #{}", ix + 1));
                        cx.notify();
                    }))
            };
            panel =
                panel.child(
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
                                .gap_2()
                                .child(format!("Subtitle #{}", ix + 1))
                                .when(width >= 580., |d| {
                                    d.when_some(start.zip(end), |el, (a, b)| {
                                        el.child(format!("{a} – {b}"))
                                    })
                                })
                                .child(div().flex_1())
                                .child(copy("copy-source", "original", left))
                                .when_some(right, |d, text| {
                                    d.child(copy("copy-target", "translation", text))
                                })
                                .when(doc.pair().is_some(), |r| {
                                    r.child(
                                        primary(t, "edit-cue", "Edit", self.idle())
                                            .h(px(27.))
                                            .on_click(cx.listener(|v, _, w, cx| v.edit_cue(w, cx))),
                                    )
                                })
                                .child(button(t, "close-detail", "Close", true).on_click(
                                    cx.listener(|v, _, _, cx| {
                                        v.selected = None;
                                        cx.notify();
                                    }),
                                )),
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
        let pair = doc.pair();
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
