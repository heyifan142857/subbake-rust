use super::*;
use crate::terminal::{self, Process};
use gpui::{Hsla, MouseButton};
use std::time::Duration;
use vt100::Color;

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

pub(super) struct Terminal {
    pub visible: bool,
    pub resizing: bool,
    pub height: f32,
    pub focus: FocusHandle,
    process: Option<Process>,
    generation: u64,
    shells: Vec<PathBuf>,
    font: String,
    cell_width: f32,
    pub slide: appearance::Reveal,
}
impl Terminal {
    pub fn new(cx: &mut App) -> Self {
        let names = cx.text_system().all_font_names();
        let font = [
            "JetBrains Mono",
            "Noto Sans Mono",
            "DejaVu Sans Mono",
            "Liberation Mono",
            "Ubuntu Mono",
        ]
        .into_iter()
        .find(|name| names.iter().any(|n| n == name))
        .unwrap_or("monospace")
        .to_owned();
        let id = cx.text_system().resolve_font(&gpui::font(font.clone()));
        let cell_width = cx
            .text_system()
            .advance(id, px(13.), 'M')
            .map_or(8., |size| f32::from(size.width))
            .max(4.);
        Self {
            font,
            cell_width,
            visible: false,
            resizing: false,
            height: 245.,
            focus: cx.focus_handle(),
            process: None,
            generation: 0,
            shells: terminal::shells(),
            slide: Default::default(),
        }
    }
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
    pub(super) fn toggle_terminal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.app_menu = None;
        if self.terminal.visible {
            self.terminal.visible = false;
            self.focus.focus(w, cx);
        } else {
            if self.terminal.process.as_ref().is_none_or(Process::exited)
                && let Err(e) = self.start_terminal(cx)
            {
                self.session.error = Some(format!("Terminal: {e}"));
                cx.notify();
                return;
            }
            self.terminal.visible = true;
            self.terminal.focus.focus(w, cx);
        }
        cx.notify()
    }
    fn start_terminal(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let root = self
            .series
            .as_ref()
            .map(|s| s.root.clone())
            .or_else(|| {
                self.session
                    .document
                    .as_ref()?
                    .input
                    .document
                    .path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or(std::env::current_dir()?);
        let shell = self
            .prefs
            .shell
            .clone()
            .unwrap_or_else(terminal::default_shell);
        let (process, rx) = Process::start(shell, root)?;
        self.terminal.process = Some(process);
        self.terminal.generation += 1;
        let id = self.terminal.generation;
        cx.spawn(async move |this, cx| {
            loop {
                let chunk = rx.recv().await.ok();
                let done = chunk.is_none();
                let keep = this.update(cx, |v, cx| {
                    if v.terminal.generation != id {
                        return false;
                    }
                    let Some(p) = &mut v.terminal.process else {
                        return false;
                    };
                    if let Some(bytes) = chunk {
                        p.parser.process(&bytes);
                        for _ in 0..31 {
                            let Ok(more) = rx.try_recv() else { break };
                            p.parser.process(&more);
                        }
                    } else {
                        p.finish()
                    }
                    if v.terminal.visible {
                        cx.notify()
                    }
                    true
                });
                if done || !matches!(keep, Ok(true)) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(12))
                    .await;
            }
        })
        .detach();
        Ok(())
    }
    pub(super) fn terminal_key(
        &mut self,
        k: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = &mut self.terminal.process else {
            return;
        };
        if p.exited() {
            if k.key == "enter" {
                self.terminal.visible = false;
                self.toggle_terminal(w, cx)
            }
            return;
        }
        let screen = p.parser.screen();
        let bytes = if k.modifiers.control && k.modifiers.shift && k.key.eq_ignore_ascii_case("v") {
            let Some(value) = cx.read_from_clipboard().and_then(|c| c.text()) else {
                return;
            };
            let value = value.replace('\x1b', "");
            if screen.bracketed_paste() {
                format!("\x1b[200~{value}\x1b[201~").into_bytes()
            } else {
                value.replace(['\r', '\n'], " ").into_bytes()
            }
        } else if k.modifiers.control && k.modifiers.shift && k.key.eq_ignore_ascii_case("c") {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(screen.contents()));
            return;
        } else {
            let Some(bytes) = terminal::encode(k, screen.application_cursor()) else {
                return;
            };
            bytes
        };
        if !p.write(bytes) {
            self.session.error = Some("Terminal input queue unavailable".into())
        }
        cx.notify()
    }
    pub(super) fn terminal_panel(
        &mut self,
        width: f32,
        height: f32,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.theme;
        let focused = self.terminal.focus.is_focused(w);
        let Some(p) = &mut self.terminal.process else {
            return div();
        };
        let rows = ((height - 44.) / 18.).floor().max(2.) as u16;
        let cell_width = self.terminal.cell_width;
        let cols = ((width - 24.) / cell_width).floor().max(10.) as u16;
        p.resize(rows, cols);
        let screen = p.parser.screen();
        let (cy, cx_col) = screen.cursor_position();
        let name = p
            .shell
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let directory = p.directory.display().to_string();
        let header = row()
            .w(px(width))
            .min_w_0()
            .overflow_hidden()
            .h(px(33.))
            .flex_none()
            .gap_2()
            .px_3()
            .text_xs()
            .border_b_1()
            .border_color(t.line)
            .child(icon("terminal", if focused { t.accent } else { t.muted }).size(px(15.)))
            .child(name)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(t.muted)
                    .id("terminal-directory")
                    .tooltip(move |_, cx| cx.new(|_| Hint(t, directory.clone())).into())
                    .child(
                        p.directory
                            .file_name()
                            .unwrap_or(p.directory.as_os_str())
                            .to_string_lossy()
                            .into_owned(),
                    ),
            )
            .when(p.exited(), |d| d.child("Exited · Enter to restart"))
            .child(
                tool(t, "copy-terminal")
                    .h(px(25.))
                    .child(icon("copy", t.muted).size(px(15.)))
                    .tooltip(move |_, cx| {
                        cx.new(|_| Hint(t, "Copy visible output  ·  Ctrl Shift C".into()))
                            .into()
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(p) = &v.terminal.process {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                p.parser.screen().contents(),
                            ))
                        }
                    })),
            )
            .child(
                tool(t, "stop-terminal")
                    .h(px(25.))
                    .child(icon("trash", t.muted).size(px(15.)))
                    .tooltip(move |_, cx| cx.new(|_| Hint(t, "End terminal session".into())).into())
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.terminal.process = None;
                        v.toggle_terminal(w, cx)
                    })),
            )
            .child(
                tool(t, "hide-terminal")
                    .h(px(25.))
                    .child(icon("down", t.muted))
                    .on_click(cx.listener(|v, _, w, cx| v.toggle_terminal(w, cx))),
            );
        let mut body = column()
            .relative()
            .overflow_hidden()
            .flex_1()
            .min_h_0()
            .mx_3()
            .mt_1()
            .font_family(self.terminal.font.clone())
            .text_size(px(13.))
            .line_height(px(18.))
            .cursor(gpui::CursorStyle::IBeam);
        for y in 0..rows {
            let mut line = row().flex_none().h(px(18.)).whitespace_nowrap();
            let mut x = 0;
            while x < cols {
                let Some(first) = screen.cell(y, x) else {
                    break;
                };
                let style = (
                    first.fgcolor(),
                    first.bgcolor(),
                    first.inverse(),
                    first.bold(),
                );
                let start = x;
                let mut text = String::new();
                while x < cols {
                    let Some(cell) = screen.cell(y, x) else { break };
                    if (cell.fgcolor(), cell.bgcolor(), cell.inverse(), cell.bold()) != style {
                        break;
                    }
                    if !cell.is_wide_continuation() {
                        if cell.contents().is_empty() {
                            text.push(' ')
                        } else {
                            text.push_str(cell.contents())
                        }
                    }
                    x += 1
                }
                let mut fg = ansi(style.0, t.text);
                let mut bg = ansi(style.1, t.bg);
                if style.2 {
                    std::mem::swap(&mut fg, &mut bg)
                }
                line = line.child(
                    div()
                        .flex_none()
                        .w(px(f32::from(x - start) * cell_width))
                        .h_full()
                        .text_color(fg)
                        .bg(bg)
                        .when(style.3, |d| d.font_weight(FontWeight::BOLD))
                        .child(text),
                );
            }
            body = body.child(line);
        }
        if focused && !screen.hide_cursor() && screen.scrollback() == 0 && !p.exited() {
            body = body.child(
                div()
                    .absolute()
                    .left(px(f32::from(cx_col) * cell_width))
                    .top(px(f32::from(cy) * 18.))
                    .w(px(2.))
                    .h(px(17.))
                    .bg(t.accent),
            )
        }
        column()
            .h(px(height))
            .w(px(width))
            .flex_none()
            .relative()
            .bg(t.bg)
            .border_t_1()
            .border_color(t.line)
            .child(header)
            .child(
                body.id("terminal-body")
                    .track_focus(&self.terminal.focus)
                    .on_mouse_down_out(cx.listener(|v, _, w, cx| {
                        if v.terminal.focus.is_focused(w) {
                            v.focus.focus(w, cx);
                            cx.notify()
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, w, cx| {
                            v.terminal.focus.focus(w, cx);
                            cx.notify()
                        }),
                    )
                    .on_scroll(cx.listener(|v, e: &gpui::ScrollEvent, _, cx| {
                        if let Some(p) = &mut v.terminal.process {
                            let screen = p.parser.screen_mut();
                            let delta = f32::from(e.delta.pixel_delta(px(42.)).y);
                            screen.set_scrollback(
                                screen
                                    .scrollback()
                                    .saturating_add_signed((delta / 12.).round() as isize),
                            );
                            cx.notify()
                        }
                    })),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .w_full()
                    .h(px(5.))
                    .cursor(gpui::CursorStyle::ResizeUpDown)
                    .hover(|d| d.bg(t.accent))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, _, _| v.terminal.resizing = true),
                    ),
            )
    }
}

fn ansi(color: Color, default: Hsla) -> Hsla {
    let rgb = match color {
        Color::Default => return default,
        Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
        Color::Idx(i @ 0..=15) => [
            0x302b28, 0xd95f59, 0x80af72, 0xd39850, 0x689bd0, 0xb88cce, 0x5fb6b8, 0xcfcbc5,
            0x827971, 0xfa887b, 0x9acb85, 0xffc46e, 0x91bbec, 0xd6aafa, 0x73d9d4, 0xfaf4ef,
        ][i as usize],
        Color::Idx(i @ 16..=231) => {
            let n = i - 16;
            let c = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            u32::from_be_bytes([0, c(n / 36), c(n / 6 % 6), c(n % 6)])
        }
        Color::Idx(i) => u32::from(8 + (i - 232) * 10) * 0x010101,
    };
    gpui::rgb(rgb).into()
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
