use super::*;
use crate::terminal::Process;
use gpui::MouseButton;
use std::time::Duration;

mod screen;

struct Pane {
    id: usize,
    process: Process,
    weight: f32,
}
struct TerminalTab {
    id: usize,
    panes: Vec<Pane>,
    active: usize,
    stacked: bool,
}
#[derive(Clone, Copy)]
struct SplitDrag {
    index: usize,
    origin: f32,
    span: f32,
    first: f32,
    combined: f32,
}
#[derive(Clone, Copy)]
enum Launch {
    Tab,
    Split,
    Restart,
}

pub(in crate::views) struct Terminal {
    pub visible: bool,
    pub resizing: bool,
    pub height: f32,
    pub focus: FocusHandle,
    tabs: Vec<TerminalTab>,
    active: usize,
    split_drag: Option<SplitDrag>,
    generation: usize,
    pub(super) shells: Vec<PathBuf>,
    font: String,
    cell_width: f32,
    pub slide: appearance::Reveal,
}
impl Terminal {
    fn header(&self, width: f32, t: Theme, cx: &Context<Workspace>) -> Div {
        let active = self.active;
        let tab = &self.tabs[active];
        let selected = &tab.panes[tab.active].process;
        let stacked = tab.stacked;
        let split = tab.panes.len() > 1;
        let header = row()
            .w_full()
            .h(px(33.))
            .flex_none()
            .px_1()
            .gap_1()
            .text_xs()
            .bg(t.surface)
            .border_b_1()
            .border_color(t.line)
            .overflow_hidden();
        let mut tabs = row().min_w_0().flex_1().gap_1().overflow_hidden();
        let cap = (((width - 192.) / 100.).floor() as usize).max(1);
        let start = active
            .saturating_sub(cap / 2)
            .min(self.tabs.len().saturating_sub(cap));
        for (i, item) in self.tabs.iter().enumerate().skip(start).take(cap) {
            let current = i == active;
            let p = &item.panes[item.active].process;
            let name = p.shell.file_name().unwrap_or_default().to_string_lossy();
            let label = format!("{}  {}", i + 1, name);
            let hint = format!("{}  ·  {}", label, p.directory.display());
            let color = if current { t.accent } else { t.muted };
            tabs = tabs.child(
                row()
                    .id(("shell-tab", item.id))
                    .h(px(26.))
                    .rounded_md()
                    .min_w_0()
                    .px_2()
                    .gap_1()
                    .cursor_pointer()
                    .when(current, |d| d.bg(t.tint))
                    .hover(move |d| d.bg(t.raised))
                    .child(icon("terminal", color).size(px(14.)).flex_none())
                    .child(div().truncate().text_color(color).child(label))
                    .when(item.panes.len() > 1, |d| {
                        d.child(
                            div()
                                .text_color(t.muted)
                                .child(format!("×{}", item.panes.len())),
                        )
                    })
                    .tooltip(move |_, cx| cx.new(|_| Hint(t, hint.clone())).into())
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.terminal.active = i;
                        v.terminal.split_drag = None;
                        v.terminal.focus.focus(w, cx);
                        cx.notify();
                    })),
            );
        }
        if self.tabs.len() > cap {
            tabs = tabs.child(
                tool(t, "cycle-term")
                    .h(px(24.))
                    .px_1()
                    .child(icon("expand", t.muted))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.terminal.active = (v.terminal.active + 1) % v.terminal.tabs.len();
                        v.terminal.split_drag = None;
                        v.terminal.focus.focus(w, cx);
                        cx.notify();
                    })),
            );
        }
        let directory = selected.directory.display().to_string();
        let subtitle = if selected.exited() {
            "Exited · Enter to restart".to_owned()
        } else {
            selected
                .directory
                .file_name()
                .unwrap_or(selected.directory.as_os_str())
                .to_string_lossy()
                .into_owned()
        };
        let action = |id, symbol: &'static str, hint: &'static str| {
            tool(t, id)
                .size(px(25.))
                .px_0()
                .justify_center()
                .child(icon(symbol, t.muted).size(px(15.)))
                .tooltip(move |_, cx| cx.new(|_| Hint(t, hint.into())).into())
        };
        header
            .child(tabs)
            .when(width > 540., |d| {
                d.child(
                    div()
                        .id("terminal-directory")
                        .max_w(px(155.))
                        .truncate()
                        .text_color(t.muted)
                        .tooltip(move |_, cx| cx.new(|_| Hint(t, directory.clone())).into())
                        .child(subtitle),
                )
            })
            .child(
                action("new-terminal", "plus", "New terminal  ·  Ctrl Shift T")
                    .on_click(cx.listener(|v, _, w, cx| v.launch_shell(Launch::Tab, w, cx))),
            )
            .child(
                action(
                    "split-terminal",
                    if stacked { "split-down" } else { "split-right" },
                    "Split terminal  ·  Ctrl Shift D",
                )
                .on_click(cx.listener(|v, _, w, cx| v.launch_shell(Launch::Split, w, cx))),
            )
            .when(split, |d| {
                d.child(
                    action(
                        "rotate-terminal",
                        if stacked { "split-right" } else { "split-down" },
                        "Switch split direction",
                    )
                    .on_click(cx.listener(|v, _, w, cx| {
                        let term = &mut v.terminal;
                        let tab = &mut term.tabs[term.active];
                        tab.stacked = !tab.stacked;
                        term.split_drag = None;
                        term.focus.focus(w, cx);
                        cx.notify();
                    })),
                )
            })
            .when(width > 400., |d| {
                d.child(
                    action(
                        "copy-terminal",
                        "copy",
                        "Copy visible output  ·  Ctrl Shift C",
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(p) = v.terminal.process() {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                p.parser.screen().contents(),
                            ));
                        }
                    })),
                )
            })
            .child(
                action(
                    "stop-terminal",
                    "trash",
                    "End focused shell  ·  Ctrl Shift W",
                )
                .on_click(cx.listener(|v, _, w, cx| v.close_pane(w, cx))),
            )
            .child(
                action("hide-terminal", "down", "Hide terminal")
                    .on_click(cx.listener(|v, _, w, cx| v.toggle_terminal(w, cx))),
            )
    }

    fn process(&mut self) -> Option<&mut Process> {
        let tab = self.tabs.get_mut(self.active)?;
        Some(&mut tab.panes.get_mut(tab.active)?.process)
    }
    pub(in crate::views) fn stop_split_drag(&mut self) {
        self.split_drag = None;
    }
    pub(in crate::views) fn resize_split(&mut self, e: &gpui::MouseMoveEvent) -> bool {
        let Some(d) = self.split_drag else {
            return false;
        };
        if e.pressed_button != Some(MouseButton::Left) {
            self.split_drag = None;
            return false;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return false;
        };
        let pos = if tab.stacked {
            e.position.y
        } else {
            e.position.x
        };
        let first = (d.first + (f32::from(pos) - d.origin) / d.span).clamp(0., d.combined);
        tab.panes[d.index].weight = first;
        tab.panes[d.index + 1].weight = d.combined - first;
        true
    }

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
            tabs: Vec::new(),
            active: 0,
            split_drag: None,
            generation: 0,
            shells: terminal::shells(),
            slide: Default::default(),
        }
    }
}
impl Workspace {
    pub(in crate::views) fn toggle_terminal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.timing.visible = false;
        self.timing.stop();
        self.app_menu = None;
        if self.terminal.visible {
            self.terminal.visible = false;
            self.focus.focus(w, cx);
        } else {
            if self.terminal.tabs.is_empty()
                && let Err(e) = self.start_terminal(Launch::Tab, cx)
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
    fn launch_shell(&mut self, mode: Launch, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.start_terminal(mode, cx) {
            self.session.error = Some(format!("Terminal: {e}"));
        }
        self.terminal.focus.focus(w, cx);
        cx.notify();
    }
    fn close_pane(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let term = &mut self.terminal;
        term.split_drag = None;
        let Some(tab) = term.tabs.get_mut(term.active) else {
            return;
        };
        let pane = tab.panes.remove(tab.active);
        if tab.panes.is_empty() {
            term.tabs.remove(term.active);
            term.active = term.active.min(term.tabs.len().saturating_sub(1));
        } else {
            tab.active = tab.active.min(tab.panes.len() - 1);
            tab.panes[tab.active].weight += pane.weight;
        }
        if term.tabs.is_empty() {
            term.visible = false;
            self.focus.focus(w, cx);
        } else {
            term.focus.focus(w, cx);
        }
        cx.notify();
    }
    fn start_terminal(&mut self, mode: Launch, cx: &mut Context<Self>) -> anyhow::Result<()> {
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
        let term = &mut self.terminal;
        term.split_drag = None;
        term.generation += 1;
        let id = term.generation;
        let mut pane = Pane {
            id,
            process,
            weight: 1.,
        };
        if let Some(tab) = term.tabs.get_mut(term.active)
            && !matches!(mode, Launch::Tab)
        {
            let current = &mut tab.panes[tab.active];
            if matches!(mode, Launch::Restart) {
                pane.weight = current.weight;
                *current = pane;
            } else {
                current.weight *= 0.5;
                pane.weight = current.weight;
                tab.active += 1;
                tab.panes.insert(tab.active, pane);
            }
        } else {
            term.active = term.tabs.len();
            term.tabs.push(TerminalTab {
                id,
                panes: vec![pane],
                active: 0,
                stacked: false,
            });
        }
        cx.spawn(async move |this, cx| {
            loop {
                let chunk = rx.recv().await.ok();
                let done = chunk.is_none();
                let keep = this.update(cx, |v, cx| {
                    let Some((index, pane)) =
                        v.terminal
                            .tabs
                            .iter_mut()
                            .enumerate()
                            .find_map(|(index, tab)| {
                                tab.panes
                                    .iter_mut()
                                    .find(|p| p.id == id)
                                    .map(|p| (index, p))
                            })
                    else {
                        return false;
                    };
                    let p = &mut pane.process;
                    if let Some(bytes) = chunk {
                        p.parser.process(&bytes);
                        for _ in 0..31 {
                            let Ok(more) = rx.try_recv() else { break };
                            p.parser.process(&more);
                        }
                    } else {
                        p.finish()
                    }
                    if v.terminal.visible && v.terminal.active == index {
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
    pub(in crate::views) fn terminal_key(
        &mut self,
        k: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let term = &mut self.terminal;
        if term.tabs.is_empty() {
            return;
        }
        let key = k.key.to_ascii_lowercase();
        if k.modifiers.control && k.modifiers.shift {
            match key.as_str() {
                "t" => return self.launch_shell(Launch::Tab, w, cx),
                "d" => return self.launch_shell(Launch::Split, w, cx),
                "w" => return self.close_pane(w, cx),
                _ => {}
            }
        }
        if k.modifiers.control && key == "tab" {
            let n = term.tabs.len();
            term.active = (term.active + if k.modifiers.shift { n - 1 } else { 1 }) % n;
            term.split_drag = None;
            cx.notify();
            return;
        }
        if k.modifiers.alt && matches!(key.as_str(), "left" | "right" | "up" | "down") {
            let tab = &mut term.tabs[term.active];
            let n = tab.panes.len();
            tab.active = (tab.active
                + if matches!(key.as_str(), "left" | "up") {
                    n - 1
                } else {
                    1
                })
                % n;
            cx.notify();
            return;
        }
        let Some(p) = self.terminal.process() else {
            return;
        };
        if p.exited() {
            if k.key == "enter" {
                self.launch_shell(Launch::Restart, w, cx)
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
    pub(in crate::views) fn terminal_panel(
        &mut self,
        width: f32,
        height: f32,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.theme;
        let focused = self.terminal.focus.is_focused(w);
        let term = &mut self.terminal;
        if term.tabs.is_empty() {
            return div();
        }
        let active = term.active;
        let header = term.header(width, t, cx);
        let stacked = term.tabs[active].stacked;
        let h = (height - 34.).max(0.);
        let tab = &mut term.tabs[active];
        let span = ((if stacked { h } else { width }) - 5. * (tab.panes.len() - 1) as f32).max(0.);
        let panes = if stacked { column() } else { row() };
        let mut panes = panes
            .id("terminal-focus")
            .track_focus(&term.focus)
            .on_mouse_down_out(cx.listener(|v, _, w, cx| {
                if v.terminal.focus.is_focused(w) {
                    v.focus.focus(w, cx);
                    cx.notify();
                }
            }));
        for i in 0..tab.panes.len() {
            if i > 0 {
                let first = tab.panes[i - 1].weight;
                let combined = first + tab.panes[i].weight;
                let separator = div()
                    .id(("shell-divider", i))
                    .flex_none()
                    .bg(t.bg)
                    .child(div().size_full().bg(t.line))
                    .when(stacked, |d| {
                        d.w_full()
                            .h(px(5.))
                            .py(px(2.))
                            .cursor(gpui::CursorStyle::ResizeUpDown)
                    })
                    .when(!stacked, |d| {
                        d.h_full()
                            .w(px(5.))
                            .px(px(2.))
                            .cursor(gpui::CursorStyle::ResizeColumn)
                    })
                    .hover(move |d| d.bg(t.accent))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &gpui::MouseDownEvent, _, _| {
                            if span > 0. {
                                v.terminal.split_drag = Some(SplitDrag {
                                    index: i - 1,
                                    origin: f32::from(if stacked {
                                        e.position.y
                                    } else {
                                        e.position.x
                                    }),
                                    span,
                                    first,
                                    combined,
                                });
                            }
                        }),
                    );
                panes = panes.child(separator);
            }
            let pane = &mut tab.panes[i];
            let (pw, ph) = if stacked {
                (width, span * pane.weight)
            } else {
                (span * pane.weight, h)
            };
            let has_focus = focused && i == tab.active;
            let body = Self::shell_screen(
                &mut pane.process,
                (pw, ph),
                term.cell_width,
                &term.font,
                t,
                has_focus,
            );
            panes = panes.child(
                column()
                    .id(("shell-pane", pane.id))
                    .flex_none()
                    .w(px(pw))
                    .h(px(ph))
                    .overflow_hidden()
                    .border_t_1()
                    .border_color(if has_focus { t.accent } else { t.line })
                    .child(body)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, _, w, cx| {
                            let term = &mut v.terminal;
                            term.tabs[term.active].active = i;
                            term.focus.focus(w, cx);
                            cx.notify();
                        }),
                    )
                    .on_scroll(cx.listener(move |v, e: &gpui::ScrollEvent, _, cx| {
                        let term = &mut v.terminal;
                        let screen = term.tabs[term.active].panes[i].process.parser.screen_mut();
                        let delta = f32::from(e.delta.pixel_delta(px(42.)).y);
                        screen.set_scrollback(
                            screen
                                .scrollback()
                                .saturating_add_signed((delta / 12.).round() as isize),
                        );
                        cx.notify();
                    })),
            );
        }
        column()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .relative()
            .flex_none()
            .bg(t.bg)
            .border_t_1()
            .border_color(t.line)
            .child(header)
            .child(panes.w_full().h(px(h)).flex_none().overflow_hidden())
            .child(
                div()
                    .absolute()
                    .top_0()
                    .w_full()
                    .h(px(5.))
                    .cursor(gpui::CursorStyle::ResizeUpDown)
                    .hover(move |d| d.bg(t.accent))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, _, _| v.terminal.resizing = true),
                    ),
            )
    }
}
