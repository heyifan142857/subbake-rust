use super::*;
use crate::components::input::Input;
use gpui::{HighlightStyle, ScrollStrategy, StyledText};
use regex::{Regex, RegexBuilder};

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Scope {
    #[default]
    Both,
    Original,
    Translation,
}

impl Scope {
    fn label(self) -> &'static str {
        match self {
            Self::Both => "Both",
            Self::Original => "Original",
            Self::Translation => "Translation",
        }
    }
    fn next(self) -> Self {
        match self {
            Self::Both => Self::Original,
            Self::Original => Self::Translation,
            Self::Translation => Self::Both,
        }
    }
    fn includes(self, side: Self) -> bool {
        self == Self::Both || self == side
    }
}

pub(super) struct Find {
    input: Entity<Input>,
    _subscription: gpui::Subscription,
    jump: bool,
    scope: Scope,
    sensitive: bool,
    query: String,
    pattern: Option<Regex>,
    hits: Vec<usize>,
}

fn literal(query: &str, sensitive: bool) -> Option<Regex> {
    if query.is_empty() {
        return None;
    }
    RegexBuilder::new(&regex::escape(query))
        .case_insensitive(!sensitive)
        .build()
        .ok()
}

fn cue_number(query: &str, len: usize) -> Option<usize> {
    query
        .trim()
        .trim_start_matches('#')
        .parse::<usize>()
        .ok()?
        .checked_sub(1)
        .filter(|n| *n < len)
}

fn next_row(hits: &[usize], current: Option<usize>, reverse: bool) -> Option<usize> {
    if hits.is_empty() {
        return None;
    }
    let i = if reverse {
        let end = current.map_or(hits.len(), |ix| hits.partition_point(|n| *n < ix));
        end.checked_sub(1).unwrap_or(hits.len() - 1)
    } else {
        current.map_or(0, |ix| hits.partition_point(|n| *n <= ix)) % hits.len()
    };
    Some(hits[i])
}

fn matches(pattern: &Regex, text: &str) -> bool {
    if text.contains('\n') {
        pattern.is_match(&text.replace('\n', " "))
    } else {
        pattern.is_match(text)
    }
}

impl Workspace {
    pub(super) fn open_find(&mut self, jump: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.document.is_none()
            || self.session.pending.is_some()
            || self.memory.is_some()
            || self.report.is_some()
            || self.editor.is_some()
        {
            return;
        }
        self.menu = None;
        self.issues = false;
        if self.find.as_ref().is_none_or(|f| f.jump != jump) {
            let input = Input::new(String::new(), cx);
            let subscription = cx.observe(&input, |v, input, cx| {
                if let Some(f) = &v.find
                    && input == f.input
                    && input.read(cx).text != f.query
                {
                    v.refresh_find(true, cx);
                }
            });
            self.find = Some(Find {
                input,
                _subscription: subscription,
                jump,
                scope: Scope::Both,
                sensitive: false,
                query: String::new(),
                pattern: None,
                hits: vec![],
            });
        }
        if let Some(f) = &self.find {
            f.input.update(cx, |input, cx| input.focus_all(window, cx));
        }
        cx.notify();
    }

    pub(super) fn refresh_find(&mut self, select: bool, cx: &mut Context<Self>) {
        let (Some(f), Some(doc)) = (&mut self.find, &self.session.document) else {
            return;
        };
        f.query.clone_from(&f.input.read(cx).text);
        f.hits.clear();
        let segments = &doc.input.document.segments;
        if f.jump {
            f.hits.extend(cue_number(&f.query, segments.len()));
        } else {
            f.pattern = literal(&f.query, f.sensitive);
            if let Some(re) = &f.pattern {
                let comparison = doc.result.as_ref().and_then(|r| r.comparison.as_ref());
                let translations = comparison
                    .map(|p| &p.translated)
                    .or_else(|| doc.saved.as_ref().map(|s| &s.document.segments));
                // Match by ID once per scan, including sparse or reordered results.
                let translated: std::collections::HashSet<_> = translations
                    .into_iter()
                    .flatten()
                    .filter(|s| f.scope.includes(Scope::Translation) && matches(re, &s.text))
                    .map(|s| &s.id)
                    .collect();
                let originals: std::collections::HashMap<_, _> = comparison
                    .into_iter()
                    .flat_map(|p| &p.source)
                    .map(|s| (&s.id, &s.text))
                    .collect();
                f.hits
                    .extend(segments.iter().enumerate().filter_map(|(i, s)| {
                        let text = originals.get(&s.id).copied().unwrap_or(&s.text);
                        (translated.contains(&s.id)
                            || (f.scope.includes(Scope::Original) && matches(re, text)))
                        .then_some(i)
                    }));
            }
        }
        if select && !f.query.is_empty() {
            self.selected = f.hits.first().copied();
            if let Some(ix) = self.selected {
                self.scroll.scroll_to_item(ix, ScrollStrategy::Center);
            }
        }
        cx.notify();
    }

    fn step_find(&mut self, reverse: bool, cx: &mut Context<Self>) {
        if let Some(f) = &self.find
            && let Some(ix) = next_row(&f.hits, self.selected, reverse)
        {
            self.selected = Some(ix);
            self.scroll.scroll_to_item(ix, ScrollStrategy::Center);
            cx.notify();
        }
    }

    pub(super) fn close_find(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn find_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &event.keystroke;
        if self.editor.is_some()
            || self.memory.is_some()
            || self.report.is_some()
            || self.session.pending.is_some()
            || self.session.document.is_none()
        {
            return false;
        }
        if key.modifiers.control && matches!(key.key.as_str(), "f" | "g") {
            self.open_find(key.key == "g", w, cx);
            return true;
        }
        let Some(f) = &self.find else { return false };
        if !f.input.read(cx).focused(w) && key.key != "f3" {
            return false;
        }
        match key.key.as_str() {
            "escape" => self.close_find(w, cx),
            "enter" if f.jump => {
                if !f.hits.is_empty() {
                    self.step_find(false, cx);
                    self.close_find(w, cx);
                }
            }
            "enter" | "f3" => self.step_find(key.modifiers.shift, cx),
            _ => return false,
        }
        true
    }

    pub(super) fn find_bar(&self, f: &Find, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let total = f.hits.len();
        let current = self
            .selected
            .and_then(|ix| f.hits.binary_search(&ix).ok())
            .map_or(0, |i| i + 1);
        let status = if f.jump {
            let len = self
                .session
                .document
                .as_ref()
                .map_or(0, |d| d.input.document.segments.len());
            format!("1 – {len}")
        } else if f.query.is_empty() {
            String::new()
        } else if total == 0 {
            "No matches".into()
        } else {
            format!("{current} / {total}")
        };
        let control = |id, label: &'static str| {
            tool(t, id)
                .h(px(28.))
                .px_1()
                .tooltip(move |_, cx| cx.new(|_| dock::Hint(t, label.into())).into())
        };
        row()
            .flex_none()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(t.line)
            .bg(t.panel)
            .when(width > 540. || f.jump, |d| {
                d.child(div().px_2().text_color(t.muted).child(if f.jump {
                    "Go to #"
                } else {
                    "Find"
                }))
            })
            .child(div().flex_1().min_w_0().child(f.input.clone()))
            .child(
                div()
                    .px_1()
                    .text_xs()
                    .text_color(if total == 0 && !f.query.is_empty() {
                        t.warning
                    } else {
                        t.muted
                    })
                    .child(status),
            )
            .when(!f.jump, |d| {
                d.child(
                    control(
                        "find-scope",
                        "Search both columns, original, or translation",
                    )
                    .text_xs()
                    .text_color(t.accent)
                    .child(f.scope.label())
                    .on_click(cx.listener(|v, _, w, cx| {
                        if let Some(f) = &mut v.find {
                            f.scope = f.scope.next();
                            f.input.update(cx, |i, cx| i.focus(w, cx));
                        }
                        v.refresh_find(true, cx);
                    })),
                )
                .child(
                    control("find-case", "Match case")
                        .when(f.sensitive, |b| b.bg(t.tint).text_color(t.accent))
                        .child("Aa")
                        .on_click(cx.listener(|v, _, w, cx| {
                            if let Some(f) = &mut v.find {
                                f.sensitive = !f.sensitive;
                                f.input.update(cx, |i, cx| i.focus(w, cx));
                            }
                            v.refresh_find(true, cx);
                        })),
                )
                .children([true, false].map(|reverse| {
                    control(
                        if reverse { "find-prev" } else { "find-next" },
                        if reverse {
                            "Previous · Shift Enter"
                        } else {
                            "Next · Enter"
                        },
                    )
                    .child(icon(if reverse { "chevron-up" } else { "down" }, t.muted))
                    .when(total == 0, |d| d.opacity(0.4))
                    .on_click(cx.listener(move |v, _, _, cx| v.step_find(reverse, cx)))
                }))
            })
            .child(
                control("find-close", "Close · Esc")
                    .child(icon("x", t.muted))
                    .on_click(cx.listener(|v, _, w, cx| v.close_find(w, cx))),
            )
    }

    pub(super) fn highlighted(&self, text: &str, side: Scope) -> StyledText {
        let text = text.replace('\n', " ");
        let Some(pattern) = self
            .find
            .as_ref()
            .filter(|f| f.scope.includes(side))
            .and_then(|f| f.pattern.as_ref())
        else {
            return StyledText::new(text);
        };
        let style = HighlightStyle {
            background_color: Some(self.theme.accent),
            color: Some(self.theme.bg),
            ..Default::default()
        };
        let ranges = pattern
            .find_iter(&text)
            .map(|m| (m.range(), style))
            .collect::<Vec<_>>();
        StyledText::new(text).with_highlights(ranges)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_literals_and_multiline_cues() {
        let pattern = literal("Été [1]. 你好", false).expect("valid literal");
        assert!(matches(&pattern, "été [1].\n你好！"));
        assert!(!matches(&pattern, "été 1. 你好"));
        assert!(!matches(
            &literal("Été", true).expect("valid literal"),
            "été"
        ));
        assert!(literal("", false).is_none());
    }
    #[test]
    fn navigation_wraps_and_validates_one_based_indices() {
        assert_eq!(next_row(&[1, 4, 9], Some(9), false), Some(1));
        assert_eq!(next_row(&[1, 4, 9], Some(1), true), Some(9));
        assert_eq!(next_row(&[1, 4, 9], Some(6), true), Some(4));
        assert_eq!(next_row(&[], None, false), None);
        assert_eq!(cue_number("#10000", 10000), Some(9999));
        for q in ["0", "-1", "10001", "x"] {
            assert_eq!(cue_number(q, 10000), None);
        }
    }
}
