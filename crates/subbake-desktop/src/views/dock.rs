use super::*;
use crate::terminal;
mod sessions;
pub(super) use sessions::Terminal;

pub(super) struct Hint(pub Theme, pub String);
impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .text_xs()
            .text_color(self.0.text)
            .bg(self.0.raised)
            .border_1()
            .border_color(self.0.line)
            .shadow_md()
            .child(self.1.clone())
    }
}

fn toggle(
    t: Theme,
    id: &'static str,
    symbol: &'static str,
    active: bool,
    label: &'static str,
) -> gpui::Stateful<Div> {
    let color = if active { t.accent } else { t.muted };
    let hint = format!("{} {label}", if active { "Hide" } else { "Show" });
    tool(t, id)
        .size(px(26.))
        .px_0()
        .justify_center()
        .rounded(px(5.))
        .when(active, |d| d.bg(t.tint))
        .child(icon(symbol, color).size(px(17.)))
        .tooltip(move |_, cx| cx.new(|_| Hint(t, hint.clone())).into())
}

impl Workspace {
    pub(super) fn footer(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut bar = row()
            .w_full()
            .h(px(BAR_HEIGHT))
            .flex_none()
            .px_2()
            .gap_1()
            .border_t_1()
            .border_color(t.line)
            .bg(t.surface)
            .text_xs()
            .text_color(t.muted);
        if self.editor.is_none() {
            let open = self.series.as_ref().is_some_and(|s| !s.snapshot.collapsed);
            let mut browser = toggle(t, "browser", "tree", open, "project files  ·  Ctrl B");
            if self.series.is_none() {
                browser = browser.on_click(cx.listener(|v, _, _, cx| v.dialog(false, true, cx)));
            } else {
                browser = browser.on_click(cx.listener(|v, _, w, cx| {
                    v.focus.focus(w, cx);
                    v.toggle_browser(cx)
                }))
            }
            bar = bar
                .child(browser)
                .child(div().h(px(15.)).w(px(1.)).bg(t.line))
        }
        bar = bar.child(self.status(width, cx));
        if self.editor.is_some() {
            return bar;
        }
        bar.child(div().h(px(15.)).w(px(1.)).bg(t.line))
            .child(
                button(t, "timeline", "Align · F7", true)
                    .when(self.timing.visible, |el| el.bg(t.tint))
                    .on_click(cx.listener(|v, _, w, cx| v.toggle_timing(w, cx))),
            )
            .child(
                toggle(
                    t,
                    "terminal",
                    "terminal",
                    self.terminal.visible,
                    "terminal  ·  Ctrl `",
                )
                .on_click(cx.listener(|v, _, w, cx| v.toggle_terminal(w, cx))),
            )
            .child(div().h(px(15.)).w(px(1.)).bg(t.line))
            .child(
                toggle(t, "options", "opts", self.options, "translation options").on_click(
                    cx.listener(|v, _, w, cx| {
                        v.focus.focus(w, cx);
                        v.toggle_options(cx)
                    }),
                ),
            )
            .child(
                toggle(t, "agent", "star", self.agent, "Agent  ·  Ctrl J").on_click(cx.listener(
                    |v, _, w, cx| {
                        v.focus.focus(w, cx);
                        v.toggle_agent(cx)
                    },
                )),
            )
    }
    pub(super) fn toggle_options(&mut self, cx: &mut Context<Self>) {
        self.options = !self.options;
        self.agent = false;
        self.menu = None;
        self.app_menu = None;
        cx.notify()
    }
}
impl Workspace {
    fn choose_shell(&mut self, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose shell executable".into()),
        });
        self.picking = true;
        cx.spawn(async move |this, cx| {
            let picked = picker.await;
            let _ = this.update(cx, |v, cx| {
                use std::os::unix::fs::PermissionsExt;
                v.picking = false;
                match picked {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            if path.is_absolute()
                                && path.metadata().is_ok_and(|m| {
                                    m.is_file() && m.permissions().mode() & 0o111 != 0
                                })
                            {
                                v.prefs.shell = Some(path);
                                if v.prefs.save().is_err() {
                                    v.session.error = Some("Could not save shell preference".into())
                                }
                            } else {
                                v.session.error = Some("Select an executable shell file".into())
                            }
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => v.session.error = Some("Could not open shell picker".into()),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn shell_settings(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut choices = vec![None];
        choices.extend(self.terminal.shells.iter().cloned().map(Some));
        if self.prefs.shell.is_some() && !choices.contains(&self.prefs.shell) {
            choices.push(self.prefs.shell.clone());
        }
        let rows = choices.into_iter().enumerate().map(|(i, path)| {
            let selected = self.prefs.shell == path;
            let actual = path.clone().unwrap_or_else(terminal::default_shell);
            let label = if path.is_none() {
                "System default".to_string()
            } else {
                actual
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            };
            row()
                .id(("shell", i))
                .h(px(46.))
                .px_3()
                .gap_3()
                .bg(t.panel)
                .cursor_pointer()
                .hover(|d| d.bg(t.raised))
                .child(icon("terminal", if selected { t.accent } else { t.muted }))
                .child(label)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(t.muted)
                        .child(actual.display().to_string()),
                )
                .when(selected, |d| d.child(icon("check", t.accent)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.prefs.shell = path.clone();
                    if v.prefs.save().is_err() {
                        v.session.error = Some("Could not save shell preference".into())
                    }
                    cx.notify()
                }))
        });
        let shell_list = column()
            .bg(t.line)
            .gap_px()
            .border_1()
            .border_color(t.line)
            .rounded_lg()
            .overflow_hidden()
            .children(rows);
        let picker = button(t, "choose-shell", "Choose executable…", !self.picking)
            .on_click(cx.listener(|v, _, _, cx| v.choose_shell(cx)));
        let list=column().max_w(px(830.)).mx_auto().p_6().gap_3()
            .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child("Terminal"))
            .child(div().text_color(t.muted).child("Choose a shell for new sessions. Existing sessions keep running until you end them."))
            .child(div().mt_3().text_xs().text_color(t.muted).child("DEFAULT SHELL"))
            .child(shell_list)
            .child(row().child(picker))
            .child(div().text_xs().text_color(t.muted).child("Ctrl Shift T   New tab      ·      Ctrl Shift D   Split      ·      Ctrl Shift W   Close pane"))
            .child(div().text_xs().text_color(t.muted).child("Ctrl Tab   Switch tab      ·      Alt + Arrow   Focus pane"))
            .child(div().text_xs().text_color(t.muted).child("Ctrl `   Toggle terminal      ·      Ctrl Shift C   Copy screen      ·      Ctrl Shift V   Paste"));
        column().flex_1().min_w_0().child(
            div()
                .id("shell-scroll")
                .flex_1()
                .overflow_y_scroll()
                .child(list),
        )
    }
}
