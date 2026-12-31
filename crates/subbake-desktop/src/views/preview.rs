use super::*;
use crate::components::tool_base;
use gpui::{ScrollStrategy, uniform_list};
use subbake_app::inspection::QualitySeverity;

struct SegmentRow<'a> {
    flagged: bool,
    end: Option<&'a str>,
    start: Option<&'a str>,

    left: &'a str,
    right: Option<&'a str>,
}

trait OptionalFontFamily: Sized {
    fn font_family_opt(self, family: Option<String>) -> Self;
}
impl OptionalFontFamily for Div {
    fn font_family_opt(self, family: Option<String>) -> Self {
        match family {
            Some(fam) => self.font_family(fam),
            None => self,
        }
    }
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
                            .child("Ctrl+P for quick open, Ctrl+B to toggle the sidebar"),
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
                .h(px(40.))
                .rounded_none()
                .border_b_2()
                .border_color(if active { t.accent } else { t.bg })
                .when(active, |d| d.font_weight(FontWeight::MEDIUM))
                .child(icon(kind, color).size(px(17.)))
                .when(width >= 450., |d| d.child(name))
                .child(
                    div()
                        .text_xs()
                        .text_color(if active { t.accent } else { t.muted })
                        .child(n.to_string()),
                )
        };
        let tabs = row()
            .px_5()
            .gap_4()
            .when(width < 600., |d| d.gap_1().px_2())
            .overflow_hidden()
            .h(px(40.))
            .flex_none()
            .bg(if t.glass { t.inset } else { t.bg })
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
                    let opts = &s.translation;
                    let mode_label = crate::state::MODES
                        .iter()
                        .find(|(m, _)| m == &opts.mode)
                        .map_or(opts.mode.as_str(), |(_, label)| *label)
                        .to_owned();
                    let open = self.options;
                    el.child(
                        tool_base(t, "summary")
                            .h(px(30.))
                            .px_2()
                            .gap_2()
                            .min_w_0()
                            .when(open, |d| d.bg(t.tint))
                            .hover(move |d| d.bg(if open { t.tint } else { t.raised }))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(t.muted)
                                    .child(format!(
                                        "{} → {}",
                                        sidebar::language_name(&opts.source_language),
                                        sidebar::language_name(&opts.target_language)
                                    )),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if open { t.accent } else { t.text })
                                    .child(mode_label),
                            )
                            .child(
                                icon("down", if open { t.accent } else { t.muted }).size(px(14.)),
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.toggle_options(cx);
                            })),
                    )
                },
            );
        let tabs = tabs.child(
            tool(t, "search-subtitles")
                .h(px(30.))
                .px_2()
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
                    cx.new(|_| dock::Hint(t, "Find in subtitles (Ctrl+F)".into()))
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
        let toolbar = div()
            .flex_none()
            .w_full()
            .child(tabs.child(self.translate_button(width, cx)));
        let mut panel = panel.child(toolbar);
        if self.issues {
            if count == 0 {
                return panel.child(
                    div()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .text_color(t.muted)
                        .child(icon("check", t.accent).size(px(24.)))
                        .child("No issues found"),
                );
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
        let number_width = (source.len().to_string().len() as f32 * 9. + 22.).max(48.);
        let time_width = if compact { 88. } else { 104. };
        let sub_size = f32::from(
            self.css_overrides
                .subtitle_size
                .unwrap_or(self.prefs.subtitle_size),
        );
        let sub_lh = (sub_size * 1.3).round();
        let density_base = match self.prefs.row_size.as_str() {
            "compact" => 44.,
            "spacious" => 64.,
            _ => 54.,
        };
        let row_h = (sub_lh * 2. + 12.).max(density_base);
        let max_text_h = sub_lh * 2.;
        let mono_font = self
            .prefs
            .mono_font_family()
            .unwrap_or("monospace")
            .to_owned();
        let sub_font = self.css_overrides.subtitle_font_family.clone().or_else(|| {
            self.prefs
                .subtitle_font_family()
                .or_else(|| self.prefs.ui_font_family())
                .map(str::to_owned)
        });
        let cell_pad_x = if compact { px(12.) } else { px(20.) };
        let col_gap = if compact { px(12.) } else { px(20.) };
        panel = panel.child(
            row()
                .flex_none()
                .px(cell_pad_x)
                .gap(col_gap)
                .h(px(36.))
                .bg(if t.glass { t.inset } else { t.panel })
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.muted)
                .border_b_1()
                .border_color(t.line)
                .child(
                    div()
                        .w(px(number_width))
                        .flex_none()
                        .whitespace_nowrap()
                        .child("#"),
                )
                .child(div().w(px(time_width)).flex_none().child("Time"))
                .child(div().flex_1().min_w_0().child("Original"))
                .when(compare, |r| {
                    r.child(div().flex_1().min_w_0().child("Translation"))
                }),
        );
        if source.is_empty() {
            return panel.child(div().p_5().child("No subtitles to display"));
        }
        let list_sub_font = sub_font.clone();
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
                                    .px(cell_pad_x)
                                    .gap(col_gap)
                                    .h(px(row_h))
                                    .border_b_1()
                                    .border_color(t.line.opacity(0.5))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.raised.opacity(0.55)))
                                    .when(view.selected == Some(ix), |el| el.bg(t.tint))
                                    .child(
                                        row()
                                            .w(px(number_width))
                                            .flex_none()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(t.muted)
                                                    .child((ix + 1).to_string()),
                                            )
                                            .when(flagged, |el| {
                                                el.child(icon("warn", t.warning).size(px(14.)))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .w(px(time_width))
                                            .flex_none()
                                            .font_family(mono_font.clone())
                                            .text_xs()
                                            .text_color(t.muted)
                                            .child(start.map_or_else(|| "—".into(), str::to_owned)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .font_family_opt(list_sub_font.clone())
                                            .overflow_hidden()
                                            .text_size(px(sub_size))
                                            .line_height(px(sub_lh))
                                            .max_h(px(max_text_h))
                                            .line_clamp(2)
                                            .child(view.highlighted(left, find::Scope::Original)),
                                    )
                                    .when(compare, |r| {
                                        r.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .font_family_opt(list_sub_font.clone())
                                                .overflow_hidden()
                                                .text_size(px(sub_size))
                                                .line_height(px(sub_lh))
                                                .max_h(px(max_text_h))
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
                let lower = label.to_ascii_lowercase();
                let tooltip = format!("Copy {lower}");
                tool(t, id)
                    .size(px(28.))
                    .px_0()
                    .justify_center()
                    .child(icon("copy", t.muted).size(px(14.)))
                    .tooltip(move |_, cx| cx.new(|_| dock::Hint(t, tooltip.clone())).into())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(content.clone()));
                        v.session.message = Some(format!("Copied {lower} #{}", ix + 1));
                        cx.notify();
                    }))
            };
            let caption = |text: &'static str| {
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.muted)
                    .child(text)
            };
            let right_text = right.unwrap_or("—").to_owned();
            let right_color = if right.is_some() { t.text } else { t.muted };
            panel = panel.child(
                column()
                    .flex_none()
                    .bg(if t.glass { t.inset } else { t.panel })
                    .border_t_1()
                    .border_color(t.line)
                    .px_5()
                    .py_3()
                    .gap_2()
                    .child(
                        row()
                            .flex_wrap()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(format!("Subtitle #{}", ix + 1)),
                            )
                            .when(width >= 580., |d| {
                                d.when_some(start.zip(end), |el, (a, b)| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .font_family("monospace")
                                            .text_color(t.muted)
                                            .child(format!("{a} – {b}")),
                                    )
                                })
                            })
                            .child(div().flex_1())
                            .child(copy("copy-source", "Original", left))
                            .when_some(right, |d, text| {
                                d.child(copy("copy-target", "Translation", text))
                            })
                            .when(doc.pair().is_some(), |r| {
                                r.child(
                                    button(t, "edit-cue", "Edit", self.idle())
                                        .h(px(28.))
                                        .text_xs()
                                        .on_click(cx.listener(|v, _, w, cx| v.edit_cue(w, cx))),
                                )
                            })
                            .child(
                                tool(t, "close-detail")
                                    .size(px(28.))
                                    .px_0()
                                    .justify_center()
                                    .child(icon("x", t.muted).size(px(14.)))
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| dock::Hint(t, "Close".into())).into()
                                    })
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.selected = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id(("detail", ix))
                            .max_h(px(96.))
                            .overflow_y_scroll()
                            .child(
                                row()
                                    .gap_4()
                                    .child(
                                        column()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(caption("Original"))
                                            .child(
                                                div()
                                                    .font_family_opt(sub_font.clone())
                                                    .text_size(px(sub_size))
                                                    .line_height(px(sub_lh))
                                                    .child(left.to_owned()),
                                            ),
                                    )
                                    .child(
                                        column()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(caption("Translation"))
                                            .child(
                                                div()
                                                    .font_family_opt(sub_font.clone())
                                                    .text_size(px(sub_size))
                                                    .line_height(px(sub_lh))
                                                    .text_color(right_color)
                                                    .child(right_text),
                                            ),
                                    ),
                            ),
                    ),
            );
        }
        panel.when(
            !self.issues && self.menu == Some("translate") && self.session.document.is_some(),
            |p| p.child(self.translation_menu(cx)),
        )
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
