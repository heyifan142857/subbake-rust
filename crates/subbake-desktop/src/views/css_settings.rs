use super::*;
use crate::views::settings::layout as sl;

impl Workspace {
    pub(super) fn reload_css(&mut self) {
        let (overrides, warnings) =
            crate::css_theme::load_combined(&self.prefs.css_path, &self.prefs.custom_css);
        self.css_overrides = overrides;
        self.css_warnings = warnings;
        self.css_file_mtime = crate::css_theme::file_mtime(&self.prefs.css_path);
        self.css_checked_at = Some(std::time::Instant::now());
    }

    pub(super) fn css_panel(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let p = &self.prefs;
        let path_row = row()
            .items_center()
            .gap_2()
            .w(px(380.))
            .child(div().flex_1().min_w_0().child(self.css_path_input.clone()))
            .child(
                button(t, "load-css-file", "Load", self.idle())
                    .h(px(32.))
                    .text_xs()
                    .on_click(cx.listener(|v, _, _, cx| {
                        let path = v.css_path_input.read(cx).text.trim().to_owned();
                        v.prefs.css_path = path;
                        v.session.error = None;
                        v.apply_pref_change(cx);
                        v.reload_css();
                        cx.notify();
                    })),
            );

        let actions = row()
            .flex_wrap()
            .gap_2()
            .child(
                button(t, "create-css-template", "Create template", self.idle())
                    .h(px(30.))
                    .text_xs()
                    .on_click(cx.listener(|v, _, _, cx| {
                        let target = if v.prefs.css_path.trim().is_empty() {
                            crate::css_theme::default_css_path()
                        } else {
                            Some(crate::css_theme::expand_path(&v.prefs.css_path))
                        };
                        let Some(target) = target else {
                            v.session.error =
                                Some("Cannot determine a config folder for theme.css".into());
                            cx.notify();
                            return;
                        };
                        let write_result = if target.exists() {
                            Ok(())
                        } else {
                            target
                                .parent()
                                .map(std::fs::create_dir_all)
                                .transpose()
                                .and_then(|_| {
                                    std::fs::write(&target, crate::css_theme::template_css())
                                })
                        };
                        match write_result {
                            Ok(()) => {
                                let path_string = target.display().to_string();
                                v.prefs.css_path = path_string.clone();
                                v.css_path_input.update(cx, |input, _| {
                                    input.set_text(path_string.clone());
                                });
                                v.apply_pref_change(cx);
                                v.reload_css();
                                v.session.message =
                                    Some(format!("Stylesheet ready: {path_string}"));
                            }
                            Err(e) => {
                                v.session.error =
                                    Some(format!("Could not write CSS template: {e}"));
                            }
                        }
                        cx.notify();
                    })),
            )
            .child(
                button(t, "reload-css", "Reload CSS", true)
                    .h(px(30.))
                    .text_xs()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.reload_css();
                        v.session.message = Some("Reloaded CSS overrides".into());
                        cx.notify();
                    })),
            )
            .child(
                button(t, "clear-css", "Clear CSS", true)
                    .h(px(30.))
                    .text_xs()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.prefs.css_path.clear();
                        v.prefs.custom_css.clear();
                        v.css_path_input
                            .update(cx, |i, _| i.set_text(String::new()));
                        v.css_editor.update(cx, |i, _| i.set_text(String::new()));
                        v.apply_pref_change(cx);
                        v.reload_css();
                        v.session.message = Some("CSS overrides cleared".into());
                        cx.notify();
                    })),
            );

        let apply_row = row()
            .w_full()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(t.muted)
                    .child(format!(
                        "{} CSS override(s) active",
                        self.css_overrides.active_count()
                    )),
            )
            .child(
                primary(t, "apply-css", "Apply CSS", self.idle())
                    .h(px(30.))
                    .text_xs()
                    .on_click(cx.listener(|v, _, _, cx| {
                        let text = v.css_editor.read(cx).text.clone();
                        match crate::css_theme::parse_css(&text) {
                            Ok(_) => {
                                v.prefs.custom_css = text;
                                v.session.error = None;
                                v.apply_pref_change(cx);
                                v.reload_css();
                            }
                            Err(e) => {
                                v.session.error =
                                    Some(format!("CSS syntax error (previous CSS kept): {e}"));
                            }
                        }
                        cx.notify();
                    })),
            );

        let editor_box = div().w_full().child(self.css_editor.clone());

        let mut status_rows = Vec::new();
        if !self.css_warnings.is_empty() {
            let shown = self.css_warnings.len().min(5);
            let mut col = column().flex().flex_col().w_full().gap_1().py_1();
            for w in self.css_warnings.iter().take(shown) {
                col = col.child(div().text_xs().text_color(t.warning).child(w.clone()));
            }
            if self.css_warnings.len() > shown {
                col = col.child(div().text_xs().text_color(t.warning).child(format!(
                    "and {} more warning(s)",
                    self.css_warnings.len() - shown
                )));
            }
            status_rows.push(col);
        }

        let syntax_help = div()
            .flex()
            .flex_col()
            .w_full()
            .gap_1()
            .font_family("monospace")
            .text_xs()
            .text_color(t.muted)
            .child(":root { --accent: #e6a15c; --bg: rgba(25, 21, 19, 0.86); --radius: 8px; }")
            .child(".primary { background: var(--accent); color: #281608; }")
            .child(".panel { background-color: rgba(33, 28, 25, 0.85); }")
            .child(":root { --font-family: \"Noto Sans\"; --subtitle-size: 17px; }");

        let mut groups = vec![
            sl::group(
                t,
                "Stylesheet file",
                Some(
                    "External .css file reloads automatically about once per second after you save it.",
                ),
                vec![
                    sl::row_shell(
                        t,
                        "CSS file path",
                        Some("Absolute or ~ path. Relative paths use the launch directory."),
                        path_row,
                    ),
                    div().child(actions),
                ],
            ),
            sl::group(
                t,
                "Inline CSS",
                Some(
                    "Applied on top of the stylesheet file. Invalid syntax is rejected and your last good CSS stays active.",
                ),
                vec![editor_box, apply_row],
            ),
        ];
        if !status_rows.is_empty() {
            groups.push(sl::group(
                t,
                "Parser warnings",
                Some("Unsupported rules or values are skipped without breaking the rest of the theme."),
                status_rows,
            ));
        }
        groups.push(sl::group(
            t,
            "Syntax quick reference",
            Some("A subset of CSS for theme tokens, radius, opacity and fonts (not arbitrary layout CSS)."),
            vec![syntax_help],
        ));

        sl::page_frame(
            t,
            "Custom CSS",
            "Customize colors, radius, surface alpha and fonts with CSS on top of any theme family.",
            "css-scroll",
            sl::page_groups(t, groups),
            p.page_max_width(),
            None,
            None,
        )
    }
}
