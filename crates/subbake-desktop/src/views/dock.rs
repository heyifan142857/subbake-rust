use super::settings::layout as set_layout;
use super::*;
use crate::components::switch;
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
            .bg(self.0.popover)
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
                button(t, "timeline", "Align", true)
                    .tooltip(move |_, cx| cx.new(|_| Hint(t, "F7".into())).into())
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
                                let text = path.display().to_string();
                                v.prefs.shell = Some(path);
                                v.terminal.shell_input.update(cx, |i, cx| {
                                    i.set_text(text);
                                    cx.notify();
                                });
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
        let p = &self.prefs;
        fn persist(v: &mut Workspace, cx: &mut Context<Workspace>) {
            v.prefs.normalize();
            if v.prefs.save().is_err() {
                v.session.error = Some("Could not save terminal preferences".into());
            }
            cx.notify();
        }

        let installed = cx.text_system().all_font_names();
        let mut font_choices = vec!["Default".to_owned()];
        for candidate in [
            "JetBrains Mono",
            "Fira Code",
            "Hack",
            "Source Code Pro",
            "Noto Sans Mono",
            "DejaVu Sans Mono",
            "Liberation Mono",
            "Ubuntu Mono",
            "Cascadia Mono",
            "Iosevka",
            "Space Mono",
        ] {
            if installed.iter().any(|name| name.as_str() == candidate) {
                font_choices.push(candidate.to_owned());
            }
        }
        if p.terminal_font_family != "auto"
            && !p.terminal_font_family.is_empty()
            && !font_choices.contains(&p.terminal_font_family)
        {
            font_choices.push(p.terminal_font_family.clone());
        }
        let current_font = if p.terminal_font_family == "auto" {
            "Default".to_owned()
        } else {
            p.terminal_font_family.clone()
        };
        let weight_labels = vec![
            "Light".to_owned(),
            "Regular".to_owned(),
            "Medium".to_owned(),
            "Bold".to_owned(),
        ];
        let current_weight = match p.terminal_font_weight {
            w if w <= 350 => "Light",
            w if w <= 450 => "Regular",
            w if w <= 575 => "Medium",
            _ => "Bold",
        };
        let cursor_labels = ["Bar", "Block", "Underline", "Hollow"]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let current_cursor = match p.terminal_cursor_shape.as_str() {
            "block" => "Block",
            "underline" => "Underline",
            "hollow" => "Hollow",
            _ => "Bar",
        };
        let text_group = set_layout::group(
            t,
            "Text",
            Some("Applies immediately to open and new terminals."),
            vec![
                set_layout::row_shell(
                    t,
                    "Font family",
                    Some("Default uses the monospace fallback order."),
                    div().w(px(240.)).child(self.choice(
                        cx,
                        "term-font",
                        &current_font,
                        font_choices,
                        move |v, label, cx| {
                            v.prefs.terminal_font_family = if label == "Default" {
                                "auto".into()
                            } else {
                                label
                            };
                            persist(v, cx);
                        },
                    )),
                ),
                set_layout::row_shell(
                    t,
                    "Font size",
                    None,
                    set_layout::stepper(
                        t,
                        "term-size",
                        format!("{} px", p.terminal_font_size),
                        true,
                        cx,
                        |v, delta, _, cx| {
                            v.prefs.terminal_font_size =
                                (v.prefs.terminal_font_size + delta as i64).clamp(8, 36);
                            persist(v, cx);
                        },
                    ),
                ),
                set_layout::row_shell(
                    t,
                    "Font weight",
                    None,
                    set_layout::segmented(
                        t,
                        "term-weight",
                        weight_labels,
                        current_weight,
                        true,
                        cx,
                        |v, label, cx| {
                            v.prefs.terminal_font_weight = match label.as_str() {
                                "Light" => 300,
                                "Medium" => 500,
                                "Bold" => 700,
                                _ => 400,
                            };
                            persist(v, cx);
                        },
                    ),
                ),
                set_layout::row_shell(
                    t,
                    "Line height",
                    None,
                    set_layout::stepper(
                        t,
                        "term-lh",
                        format!("{}%", p.terminal_line_height_percent),
                        true,
                        cx,
                        |v, delta, _, cx| {
                            v.prefs.terminal_line_height_percent =
                                (v.prefs.terminal_line_height_percent + delta as i64 * 2)
                                    .clamp(105, 200);
                            persist(v, cx);
                        },
                    ),
                ),
                set_layout::row_shell(
                    t,
                    "Ligatures",
                    Some("Disabled by default for terminal alignment."),
                    switch(t, "term-ligatures", p.terminal_font_ligatures, p.motion)
                        .cursor_pointer()
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.prefs.terminal_font_ligatures = !v.prefs.terminal_font_ligatures;
                            persist(v, cx);
                        })),
                ),
                set_layout::row_shell(
                    t,
                    "Cursor shape",
                    None,
                    set_layout::segmented(
                        t,
                        "term-cursor",
                        cursor_labels,
                        current_cursor,
                        true,
                        cx,
                        |v, label, cx| {
                            v.prefs.terminal_cursor_shape = label.to_ascii_lowercase();
                            persist(v, cx);
                        },
                    ),
                ),
            ],
        );

        let palette_current = if p.terminal_palette == "xterm" {
            "Classic"
        } else {
            "Bake"
        };
        let contrast_current = if p.terminal_minimum_contrast == 0 {
            "Off".to_owned()
        } else {
            p.terminal_minimum_contrast.to_string()
        };
        let colors_group = set_layout::group(
            t,
            "Colors and scrolling",
            Some(
                "Palette and contrast apply immediately. Explicit RGB and 256-color output stays unchanged.",
            ),
            vec![
                set_layout::row_shell(
                    t,
                    "ANSI palette",
                    None,
                    set_layout::segmented(
                        t,
                        "term-palette",
                        vec!["Bake".into(), "Classic".into()],
                        palette_current,
                        true,
                        cx,
                        |v, label, cx| {
                            v.prefs.terminal_palette = if label == "Classic" {
                                "xterm".into()
                            } else {
                                "bake".into()
                            };
                            persist(v, cx);
                        },
                    ),
                ),
                set_layout::row_shell(
                    t,
                    "Minimum contrast",
                    Some("APCA target contrast. Zed defaults to 45."),
                    set_layout::segmented(
                        t,
                        "term-contrast",
                        vec!["Off".into(), "45".into(), "60".into(), "75".into()],
                        &contrast_current,
                        true,
                        cx,
                        |v, label, cx| {
                            v.prefs.terminal_minimum_contrast = if label == "Off" {
                                0
                            } else {
                                label.parse().unwrap_or(45)
                            };
                            persist(v, cx);
                        },
                    ),
                ),
                set_layout::row_shell(
                    t,
                    "Scroll speed",
                    None,
                    set_layout::stepper(
                        t,
                        "term-scroll-mult",
                        format!("{}%", p.terminal_scroll_multiplier_percent),
                        true,
                        cx,
                        |v, delta, _, cx| {
                            v.prefs.terminal_scroll_multiplier_percent =
                                (v.prefs.terminal_scroll_multiplier_percent + delta as i64 * 25)
                                    .clamp(20, 500);
                            persist(v, cx);
                        },
                    ),
                ),
                set_layout::row_shell(
                    t,
                    "Alternate scroll",
                    Some("Scroll full-screen apps with arrow keys when mouse reporting is off."),
                    switch(t, "term-alt-scroll", p.terminal_alternate_scroll, p.motion)
                        .cursor_pointer()
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.prefs.terminal_alternate_scroll = !v.prefs.terminal_alternate_scroll;
                            persist(v, cx);
                        })),
                ),
            ],
        );

        let mut choices = vec![None];
        choices.extend(self.terminal.shells.iter().cloned().map(Some));
        if p.shell.is_some() && !choices.contains(&p.shell) {
            choices.push(p.shell.clone());
        }
        let shell_rows = choices
            .into_iter()
            .enumerate()
            .map(|(i, path)| {
                let selected = p.shell == path;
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
                    .h(px(36.))
                    .px_2()
                    .gap_2()
                    .rounded(px(t.radius))
                    .text_sm()
                    .text_color(if selected { t.accent } else { t.text })
                    .cursor_pointer()
                    .when(selected, |d| d.bg(t.tint))
                    .hover(|d| d.bg(t.raised))
                    .child(
                        icon("terminal", if selected { t.accent } else { t.muted }).size(px(15.)),
                    )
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
                    .when(selected, |d| d.child(icon("check", t.accent).size(px(15.))))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let input_text = path
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_default();
                        v.prefs.shell = path.clone();
                        v.terminal.shell_input.update(cx, |input, cx| {
                            input.set_text(input_text);
                            cx.notify();
                        });
                        if v.prefs.save().is_err() {
                            v.session.error = Some("Could not save shell preference".into());
                        }
                        cx.notify();
                    }))
            })
            .map(|r| div().w_full().child(r))
            .collect::<Vec<Div>>();
        let current_shell = p
            .shell
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| terminal::default_shell().display().to_string());
        let picker = button(t, "choose-shell", "Choose executable…", !self.picking)
            .on_click(cx.listener(|v, _, _, cx| v.choose_shell(cx)));
        let cwd_modes = [
            "project_or_file",
            "project",
            "current_file",
            "home",
            "custom",
        ];
        let cwd_labels = cwd_modes
            .iter()
            .map(|mode| cwd_mode_label(mode).to_owned())
            .collect::<Vec<_>>();
        let cwd_current = cwd_mode_label(&p.terminal_working_directory).to_owned();
        let input_box = |input: &gpui::Entity<crate::components::input::Input>| {
            div()
                .w(px(280.))
                .rounded(px(6.))
                .border_1()
                .border_color(t.line)
                .bg(t.raised)
                .child(input.clone())
        };
        let session_rows = vec![set_layout::row_shell(
            t,
            "Current shell",
            Some("Picker and detected shells apply immediately. Text fields below apply on save."),
            row()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .max_w(px(150.))
                        .truncate()
                        .text_xs()
                        .text_color(t.muted)
                        .child(current_shell),
                )
                .child(picker),
        )];
        let mut new_session_rows = session_rows;
        new_session_rows.extend(shell_rows);
        new_session_rows.extend([
            set_layout::row_shell(
                t,
                "Shell program or path",
                Some("Bare command like zsh, an executable path, or empty for system default."),
                input_box(&self.terminal.shell_input),
            ),
            set_layout::row_shell(
                t,
                "Shell arguments",
                Some("Passed directly as arguments, e.g. --login (no shell re-parsing)."),
                input_box(&self.terminal.args_input),
            ),
            set_layout::row_shell(
                t,
                "Working directory",
                Some("Starting directory for new terminals."),
                div().w(px(220.)).child(self.choice(
                    cx,
                    "term-cwd-mode",
                    &cwd_current,
                    cwd_labels,
                    |v, label, cx| {
                        v.prefs.terminal_working_directory = cwd_mode_value(&label).into();
                        persist(v, cx);
                    },
                )),
            ),
            set_layout::row_shell(
                t,
                "Custom working directory",
                Some("Used in Custom mode. Supports ~ and ~/ paths."),
                input_box(&self.terminal.cwd_input),
            ),
            set_layout::row_shell(
                t,
                "Environment variables",
                Some("One KEY=VALUE per line. Blank lines and # comments are ignored."),
                div()
                    .w(px(320.))
                    .p_2()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.line)
                    .bg(t.raised)
                    .child(self.terminal.env_input.clone()),
            ),
            set_layout::row_shell(
                t,
                "Detect Python virtual environment",
                Some("Uses .venv, venv, env, or .env in the starting directory."),
                switch(t, "term-venv", p.terminal_detect_venv, p.motion)
                    .cursor_pointer()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.prefs.terminal_detect_venv = !v.prefs.terminal_detect_venv;
                        persist(v, cx);
                    })),
            ),
            set_layout::row_shell(
                t,
                "Scrollback lines",
                Some("Applied to new terminals. 0 disables scrollback history."),
                set_layout::stepper(
                    t,
                    "term-scrollback",
                    format!("{} lines", p.terminal_scrollback_lines),
                    true,
                    cx,
                    |v, delta, _, cx| {
                        v.prefs.terminal_scrollback_lines = (v.prefs.terminal_scrollback_lines
                            + delta as i64 * 1000)
                            .clamp(0, 100_000);
                        persist(v, cx);
                    },
                ),
            ),
            row()
                .w_full()
                .min_w_0()
                .items_center()
                .justify_between()
                .gap_4()
                .py_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(if self.session.error.is_some() {
                            t.accent
                        } else {
                            t.muted
                        })
                        .child(
                            self.session
                                .error
                                .clone()
                                .or_else(|| self.session.message.clone())
                                .unwrap_or_else(|| {
                                    "Applies to new terminal tabs and splits after saving.".into()
                                }),
                        ),
                )
                .child(
                    primary(
                        t,
                        "save-terminal-session",
                        "Save session settings",
                        self.idle(),
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        if !v.idle() {
                            return;
                        }
                        let shell_text = v.terminal.shell_input.read(cx).text.trim().to_owned();
                        let args_text = v.terminal.args_input.read(cx).text.clone();
                        let cwd_text = v.terminal.cwd_input.read(cx).text.trim().to_owned();
                        let env_text = v.terminal.env_input.read(cx).text.clone();
                        let cwd_mode = v.prefs.terminal_working_directory.clone();
                        let resolved_shell = if shell_text.is_empty()
                            || shell_text.eq_ignore_ascii_case("default")
                        {
                            Some(None)
                        } else {
                            terminal::resolve_executable(&terminal::expand_home(&shell_text))
                                .map(Some)
                        };
                        let Some(resolved_shell) = resolved_shell else {
                            v.session.error = Some(
                                "Shell program was not found or is not an executable file".into(),
                            );
                            v.session.message = None;
                            cx.notify();
                            return;
                        };
                        if let Err(error) = terminal::split_shell_words(&args_text) {
                            v.session.error = Some(format!("Shell arguments: {error}"));
                            v.session.message = None;
                            cx.notify();
                            return;
                        }
                        if let Err(error) = terminal::parse_env_lines(&env_text) {
                            v.session.error = Some(format!("Environment variables: {error}"));
                            v.session.message = None;
                            cx.notify();
                            return;
                        }
                        if cwd_mode == "custom"
                            && !cwd_text.is_empty()
                            && !terminal::expand_home(&cwd_text).is_dir()
                        {
                            v.session.error = Some("Working directory does not exist".into());
                            v.session.message = None;
                            cx.notify();
                            return;
                        }
                        let mut next = v.prefs.clone();
                        next.shell = resolved_shell;
                        next.terminal_shell_args = args_text;
                        next.terminal_working_directory_path = cwd_text;
                        next.terminal_env = env_text;
                        next.normalize();
                        match next.save() {
                            Ok(()) => {
                                v.prefs = next;
                                v.session.error = None;
                                v.session.message =
                                    Some("Saved terminal settings for new sessions".into());
                            }
                            Err(_) => {
                                v.session.error = Some("Could not save terminal settings".into());
                            }
                        }
                        cx.notify();
                    })),
                ),
        ]);
        let sessions_group = set_layout::group(
            t,
            "New terminal sessions",
            Some(
                "Applies to new terminal tabs and splits; running shells keep their current process.",
            ),
            new_session_rows,
        );
        let shortcuts_group = set_layout::group(
            t,
            "Shortcuts",
            None,
            [
                "Ctrl Shift T  New terminal tab",
                "Ctrl Shift D  Split terminal",
                "Ctrl Shift W  End focused shell",
                "Ctrl Tab  Switch tab    Alt + Arrow  Focus pane",
                "Ctrl `  Toggle terminal    Ctrl Shift C  Copy screen    Ctrl Shift V  Paste",
            ]
            .into_iter()
            .map(|line| div().text_xs().text_color(t.muted).py_1().child(line))
            .collect(),
        );
        column().w_full().child(set_layout::page_groups(
            t,
            vec![text_group, colors_group, sessions_group, shortcuts_group],
        ))
    }
}

fn cwd_mode_label(mode: &str) -> &'static str {
    match mode {
        "project" => "Project",
        "current_file" => "Current file",
        "home" => "Home",
        "custom" => "Custom",
        _ => "Project or file",
    }
}

fn cwd_mode_value(label: &str) -> &'static str {
    match label {
        "Project" => "project",
        "Current file" => "current_file",
        "Home" => "home",
        "Custom" => "custom",
        _ => "project_or_file",
    }
}
