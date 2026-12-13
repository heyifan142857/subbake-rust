use super::*;
use gpui::{ScrollStrategy, uniform_list};
use subbake_app::inspection::QualitySeverity;

struct SegmentRow<'a> {
    start: Option<&'a str>,
    end: Option<&'a str>,
    left: &'a str,
    right: Option<&'a str>,
}

impl Workspace {
    pub(super) fn preview_panel(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let panel = column().flex_1().min_w_0().bg(t.bg);
        let Some(doc) = &self.session.document else {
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
                        .child("拖入字幕文件"),
                )
                .child(
                    div()
                        .text_color(t.muted)
                        .child("SRT   ·   VTT   ·   ASS / SSA   ·   TTML / DFXP   ·   TXT"),
                )
                .child(
                    primary(t, "choose", "选择文件", self.idle())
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
        let tabs = row()
            .px_5()
            .gap_3()
            .h(px(60.))
            .flex_none()
            .child(
                button(t, "compare", format!("字幕对照   {}", source.len()), true)
                    .when(!self.issues, |b| b.bg(t.tint).text_color(t.accent))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.issues = false;
                        cx.notify();
                    })),
            )
            .child(
                button(t, "issues", format!("质量检查   {count}"), true)
                    .when(self.issues, |b| b.bg(t.tint).text_color(t.accent))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.issues = true;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(
                button(
                    t,
                    "collapse",
                    if self.collapsed {
                        "展开设置"
                    } else {
                        "收起设置"
                    },
                    true,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.collapsed = !v.collapsed;
                    cx.notify();
                })),
            );
        let mut panel = panel.child(tabs);
        if self.issues {
            if count == 0 {
                return panel.child(div().p_6().text_color(t.accent).child("未发现字幕质量问题"));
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
                                    (issue, "原文")
                                } else {
                                    let report = doc.result.as_ref()?.outcome.quality.as_ref()?;
                                    (report.issues.get(index - issues.len())?, "译文")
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
                                                .child(if error { "错误" } else { "警告" }),
                                        )
                                        .child(format!("{origin} · {id}"))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .child(issue.message.clone()),
                                        )
                                        .child(div().text_color(t.accent).child("定位 →"))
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
                .bg(t.raised)
                .px_5()
                .gap_4()
                .h(px(36.))
                .text_color(t.muted)
                .child(div().w(px(110.)).child("时间码"))
                .child(div().flex_1().child("原文"))
                .child(div().flex_1().child("译文")),
        );
        if source.is_empty() {
            return panel.child(div().p_5().child("没有可显示的字幕条目"));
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
                                end,
                                left,
                                right,
                            } = view.segment(ix)?;
                            Some(
                                row()
                                    .id(("segment", ix))
                                    .w_full()
                                    .px_5()
                                    .gap_4()
                                    .h(px(82.))
                                    .border_b_1()
                                    .border_color(t.line)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.raised))
                                    .when(view.selected == Some(ix), |el| el.bg(t.tint))
                                    .child(
                                        column()
                                            .w(px(110.))
                                            .text_xs()
                                            .text_color(t.muted)
                                            .gap_1()
                                            .child(start.map_or_else(
                                                || format!("# {}", ix + 1),
                                                str::to_owned,
                                            ))
                                            .when_some(end, |el, time| el.child(time.to_owned())),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .line_clamp(3)
                                            .child(left.to_owned()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .line_clamp(3)
                                            .text_color(if right.is_some() {
                                                t.accent
                                            } else {
                                                t.muted
                                            })
                                            .child(right.unwrap_or("—").to_owned()),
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
            && let Some(SegmentRow { left, right, .. }) = self.segment(ix)
        {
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
                                .child(format!("第 {} 条", ix + 1))
                                .child(button(t, "close-detail", "收起", true).on_click(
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
        let pair = doc.result.as_ref().and_then(|r| r.comparison.as_ref());
        let left = pair
            .and_then(|p| {
                p.source
                    .get(index)
                    .filter(|s| s.id == original.id)
                    .or_else(|| p.source.iter().find(|s| s.id == original.id))
            })
            .unwrap_or(original);
        let right = pair.and_then(|p| {
            p.translated
                .get(index)
                .filter(|s| s.id == left.id)
                .or_else(|| p.translated.iter().find(|s| s.id == left.id))
        });
        Some(SegmentRow {
            start: left.start.as_deref(),
            end: left.end.as_deref(),
            left: &left.text,
            right: right.map(|s| s.text.as_str()),
        })
    }
}
