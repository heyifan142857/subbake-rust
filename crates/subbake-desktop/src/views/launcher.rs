use super::*;
use crate::components::input::Input;
#[derive(Clone)]
enum Action {
    Find(bool),
    File,
    Folder,
    Agent,
    Terminal,
    Settings,
    Quick,
    Commands,
    Files,
    Browser,
    Queue,
    Quality,
    Options,
    Recent(PathBuf),
    Source(String, subbake_app::workspace::EpisodeSource),
}
struct Item {
    name: String,
    key: &'static str,
    symbol: &'static str,
    action: Action,
}
impl Item {
    fn new(
        name: impl Into<String>,
        key: &'static str,
        symbol: &'static str,
        action: Action,
    ) -> Self {
        Self {
            name: name.into(),
            key,
            symbol,
            action,
        }
    }
}
pub(super) struct Palette {
    input: Entity<Input>,
    quick: bool,
    index: usize,
    _subscription: gpui::Subscription,
}
fn start_actions(zh: bool) -> [Item; 4] {
    [
        Item::new(
            crate::locale::pick(zh, "Open file", "打开文件"),
            "Ctrl O",
            "file",
            Action::File,
        ),
        Item::new(
            crate::locale::pick(zh, "Open folder", "打开文件夹"),
            "Ctrl Shift O",
            "folder",
            Action::Folder,
        ),
        Item::new(
            crate::locale::pick(zh, "Command palette", "命令面板"),
            "Ctrl Shift P",
            "opts",
            Action::Commands,
        ),
        Item::new(
            crate::locale::pick(zh, "Settings", "设置"),
            "Ctrl ,",
            "gear",
            Action::Settings,
        ),
    ]
}
impl Workspace {
    pub(super) fn save_appearance(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.theme = Theme::from_preferences_with(&self.prefs, self.prefs.is_dark(w));
        w.set_background_appearance(self.prefs.background());
        self.last_window_background = Some(self.prefs.background());
        self.applied_blur_key = None;
        if self.prefs.save().is_err() {
            self.session.error = Some("Could not save Studio preferences".into())
        }
        cx.notify()
    }
    pub(super) fn settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        self.app_menu = None;
        self.focus.focus(w, cx);
        self.menu = None;
        self.options = false;
        self.local.page = false;
        self.session.reset_status();
        self.editor = if self.editor.is_some() {
            None
        } else {
            let mut e = Editor::new(&self.session, cx);
            e.appearance = true;
            Some(e)
        };
        cx.notify()
    }
    fn invoke(&mut self, action: &Action, w: &mut Window, cx: &mut Context<Self>) {
        self.app_menu = None;
        self.palette = None;
        self.focus.focus(w, cx);
        match action {
            Action::Find(jump) => self.open_find(*jump, w, cx),
            Action::File => self.pick(false, cx),
            Action::Folder => self.dialog(false, true, cx),
            Action::Terminal => self.toggle_terminal(w, cx),
            Action::Agent => self.toggle_agent(cx),
            Action::Settings => self.settings(w, cx),
            Action::Quick => self.launch(true, w, cx),
            Action::Commands => self.launch(false, w, cx),
            Action::Files => self.show_files(cx),
            Action::Browser => self.toggle_browser(cx),
            Action::Queue => self.show_queue(cx),
            Action::Quality => self.inspect_season(cx),
            Action::Options => self.toggle_options(cx),
            Action::Recent(path) => {
                if self.idle() {
                    self.run(Command::Open(path.clone()), cx)
                }
            }
            Action::Source(id, source) => self.select_file(id, source, cx),
        }
        cx.notify()
    }
    fn items(&self, quick: bool, query: &str) -> Vec<Item> {
        let mut result = vec![];
        if self.editor.is_some() {
            result.push(Item::new(
                self.tr("Back to workspace", "返回工作区"),
                "Ctrl ,",
                "arrow",
                Action::Settings,
            ));
        } else if quick {
            if let Some(w) = &self.series {
                for e in &w.snapshot.episodes {
                    for source in &e.choices {
                        result.push(Item::new(
                            format!("{}   {}", e.id, source.label()),
                            "",
                            "file",
                            Action::Source(e.id.clone(), source.clone()),
                        ));
                    }
                }
            }
            if self.idle() {
                for path in &self.prefs.recent {
                    if self.series.as_ref().is_some_and(|w| w.root == *path) {
                        continue;
                    }
                    result.push(Item::new(
                        path.display().to_string(),
                        self.tr("Recent", "最近"),
                        "file",
                        Action::Recent(path.clone()),
                    ));
                }
                result.extend(start_actions(self.zh()).into_iter().take(2));
            }
        } else {
            if self.idle() {
                result.extend(
                    start_actions(self.zh())
                        .into_iter()
                        .filter(|e| !matches!(e.action, Action::Commands)),
                );
            }
            result.push(Item::new(
                self.tr("Quick open", "快速打开"),
                "Ctrl P",
                "file",
                Action::Quick,
            ));
            if self.session.document.is_some() && self.memory.is_none() && self.report.is_none() {
                result.push(Item::new(
                    self.tr("Find in subtitles", "在字幕中查找"),
                    "Ctrl F",
                    "search",
                    Action::Find(false),
                ));
                result.push(Item::new(
                    self.tr("Go to subtitle", "跳转到字幕"),
                    "Ctrl G",
                    "cc",
                    Action::Find(true),
                ));
            }
            result.push(Item::new(
                self.tr("Toggle terminal", "开关终端"),
                "Ctrl `",
                "terminal",
                Action::Terminal,
            ));
            result.push(Item::new(
                self.tr("Toggle Agent", "开关 Agent"),
                "Ctrl J",
                "star",
                Action::Agent,
            ));
            if self.series.is_some() {
                result.push(Item::new(
                    self.tr("Workspace files", "工作区文件"),
                    "",
                    "folder",
                    Action::Files,
                ));
                result.push(Item::new(
                    self.tr("Toggle sidebar", "开关侧栏"),
                    "Ctrl B",
                    "cc",
                    Action::Browser,
                ));
                result.push(Item::new(
                    self.tr("Translation queue", "翻译队列"),
                    "",
                    "hist",
                    Action::Queue,
                ));
                if self.idle() {
                    result.push(Item::new(
                        self.tr("Season QA", "整季质检"),
                        "",
                        "check",
                        Action::Quality,
                    ));
                }
            }
            if self.session.document.is_some() || self.series.is_some() {
                result.push(Item::new(
                    self.tr("Translation options", "翻译选项"),
                    "",
                    "opts",
                    Action::Options,
                ));
            }
        }
        let query = query.to_lowercase();
        result.retain(|e| {
            query
                .split_whitespace()
                .all(|q| e.name.to_lowercase().contains(q))
        });
        result
    }
    pub(super) fn launch(&mut self, quick: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        let input = Input::new(String::new(), cx);
        input.update(cx, |i, cx| i.focus(w, cx));
        let sub = cx.observe(&input, |v, _, cx| {
            if let Some(p) = &mut v.palette {
                p.index = 0;
                cx.notify()
            }
        });
        self.palette = Some(Palette {
            input,
            quick,
            index: 0,
            _subscription: sub,
        });
        self.menu = None;
        cx.notify()
    }
    pub(super) fn palette_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.palette else { return };
        if key == "escape" {
            self.palette = None;
            self.focus.focus(w, cx);
            cx.notify();
            return;
        }
        let items = self.items(p.quick, &p.input.read(cx).text);
        if items.is_empty() {
            return;
        }
        let i = p.index.min(items.len() - 1);
        if key == "enter" {
            self.invoke(&items[i].action, w, cx);
            return;
        }
        if let Some(p) = &mut self.palette {
            match key {
                "down" => p.index = (i + 1) % items.len(),
                "up" => p.index = (i + items.len() - 1) % items.len(),
                _ => return,
            }
            cx.notify()
        }
    }
    fn action_row(
        &self,
        item: Item,
        id: usize,
        active: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        row()
            .id(("action-row", id))
            .h(px(40.))
            .flex_none()
            .gap_3()
            .px_3()
            .rounded(px(t.radius))
            .cursor_pointer()
            .when(active, |b| b.bg(t.tint))
            .hover(|b| b.bg(t.raised))
            .child(icon(item.symbol, t.accent))
            .child(div().min_w_0().flex_1().truncate().child(item.name))
            .when(!item.key.is_empty(), |b| {
                b.child(
                    div()
                        .px_2()
                        .py_0p5()
                        .border_1()
                        .border_color(t.line)
                        .rounded(px(t.radius * 0.7))
                        .text_xs()
                        .text_color(t.muted)
                        .child(item.key),
                )
            })
            .on_click(cx.listener(move |v, _, w, cx| v.invoke(&item.action, w, cx)))
    }
    pub(super) fn palette_panel(&self, cx: &Context<Self>) -> Div {
        let Some(p) = &self.palette else { return div() };
        let t = self.theme;
        let items = self.items(p.quick, &p.input.read(cx).text);
        let i = p.index.min(items.len().saturating_sub(1));
        let offset = i.saturating_sub(7);
        let mut panel = column()
            .w(px(540.))
            .max_w_full()
            .min_w_0()
            .p_3()
            .gap_1()
            .rounded(px(t.radius * 1.4))
            .bg(t.popover)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .child(
                row()
                    .justify_between()
                    .gap_3()
                    .pb_2()
                    .text_color(t.muted)
                    .child(div().min_w_0().truncate().child(if p.quick {
                        "Quick open"
                    } else {
                        "Command palette"
                    }))
                    .child(div().flex_none().text_xs().child("↑↓  ·  Enter  ·  Esc")),
            )
            .child(p.input.clone());
        if items.is_empty() {
            panel = panel.child(
                div()
                    .p_3()
                    .text_color(t.muted)
                    .child(self.tr("No matches", "无匹配项")),
            )
        }
        for (j, item) in items.into_iter().enumerate().skip(offset).take(8) {
            panel = panel.child(self.action_row(item, j, i == j, cx));
        }
        let panel = panel
            .id("command-panel")
            .on_mouse_down_out(cx.listener(|v, _, w, cx| v.palette_key("escape", w, cx)));
        let panel = if self.prefs.motion {
            panel
                .with_animation(
                    "command-palette-enter",
                    Animation::new(Duration::from_millis(
                        (150.0 * self.prefs.pace_factor()).round() as u64,
                    ))
                    .with_easing(ease_out_quint()),
                    |d, delta| d.opacity(delta),
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .items_start()
            .px_4()
            .pt(px(46.))
            .bg(gpui::rgba(0x100c0a65))
            .child(panel)
    }
    pub(super) fn welcome(&self, cx: &Context<Self>) -> Div {
        static LOGO: std::sync::LazyLock<std::sync::Arc<gpui::Image>> =
            std::sync::LazyLock::new(|| {
                std::sync::Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Svg,
                    include_bytes!("../../assets/subbake.svg").to_vec(),
                ))
            });
        let t = self.theme;
        let mut content = column()
            .w_full()
            .max_w(px(620.))
            .p_4()
            .child(
                row()
                    .px_2()
                    .gap_3()
                    .child(gpui::img(LOGO.clone()).size(px(34.)).flex_none())
                    .child(
                        column()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("SubBake Studio"),
                            )
                            .child(div().text_sm().text_color(t.muted).child(
                                "Drop subtitles, media or a series folder anywhere to begin.",
                            )),
                    ),
            )
            .child(
                row()
                    .mt_5()
                    .px_2()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        primary(t, "welcome-open-file", "Open file", self.idle()).on_click(
                            cx.listener(|v, _, w, cx| {
                                if v.idle() {
                                    v.invoke(&Action::File, w, cx)
                                }
                            }),
                        ),
                    )
                    .child(
                        button(
                            t,
                            "welcome-open-folder",
                            self.tr("Open folder", "打开文件夹"),
                            self.idle(),
                        )
                        .on_click(cx.listener(|v, _, w, cx| {
                            if v.idle() {
                                v.invoke(&Action::Folder, w, cx)
                            }
                        })),
                    ),
            )
            .child(
                div()
                    .mt_6()
                    .mb_1()
                    .px_2()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.muted)
                    .child(self.tr("Recent", "最近打开")),
            );
        if self.prefs.recent.is_empty() {
            content = content.child(div().px_2().py_2().text_sm().text_color(t.muted).child(
                self.tr(
                    "Files and folders you open will appear here.",
                    "打开过的文件和文件夹会显示在这里。",
                ),
            ));
        }
        for (i, path) in self.prefs.recent.iter().take(4).enumerate() {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let parent = path.parent().unwrap_or(path).display().to_string();
            let path = path.clone();
            content = content.child(
                row()
                    .id(("recent", i))
                    .w_full()
                    .h(px(46.))
                    .px_2()
                    .items_center()
                    .rounded(px(t.radius))
                    .cursor_pointer()
                    .hover(|b| b.bg(t.raised))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().text_sm().truncate().child(name))
                            .child(div().text_xs().text_color(t.muted).truncate().child(parent)),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.invoke(&Action::Recent(path.clone()), w, cx)
                    })),
            );
        }
        content = content.child(
            row()
                .mt_5()
                .px_2()
                .gap_6()
                .text_xs()
                .text_color(t.muted)
                .child(if self.zh() {
                    "Ctrl+P  快速打开"
                } else {
                    "Ctrl+P  Quick open"
                })
                .child(if self.zh() {
                    "Ctrl+Shift+P  命令"
                } else {
                    "Ctrl+Shift+P  Commands"
                }),
        );
        column()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .bg(t.bg)
            .p_4()
            .child(content)
    }
}

#[derive(Clone, Copy)]
pub(super) struct MenuState {
    switcher: bool,
    index: usize,
}
impl Workspace {
    fn menu_items(&self, switcher: bool) -> Vec<Item> {
        let mut items = self.items(false, "");
        if switcher {
            let mut recent = Vec::new();
            if self.idle() && self.editor.is_none() {
                recent.push(Item::new(
                    self.tr("Open workspace…", "打开工作区…"),
                    "Ctrl Shift O",
                    "folder",
                    Action::Folder,
                ));
                recent.extend(
                    self.prefs
                        .recent
                        .iter()
                        .filter(|p| self.series.as_ref().is_none_or(|s| s.root != **p))
                        .take(8)
                        .map(|path| {
                            Item::new(
                                path.display().to_string(),
                                self.tr("Recent", "最近"),
                                "hist",
                                Action::Recent(path.clone()),
                            )
                        }),
                );
            }
            return recent;
        }
        items.sort_by_key(|i| matches!(i.action, Action::Settings));
        items.insert(
            0,
            Item::new(
                self.tr("Command palette", "命令面板"),
                "Ctrl Shift P",
                "opts",
                Action::Commands,
            ),
        );
        items
    }
    pub(super) fn open_menu(&mut self, switcher: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        self.menu = None;
        self.app_menu = Some(MenuState { switcher, index: 0 });
        cx.notify()
    }
    pub(super) fn menu_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut state) = self.app_menu else {
            return;
        };
        let items = self.menu_items(state.switcher);
        let n = items.len().max(1);
        match key {
            "escape" | "f10" => {
                self.app_menu = None;
                cx.notify();
                return;
            }
            "down" => state.index = (state.index + 1) % n,
            "up" => state.index = (state.index + n - 1) % n,
            "enter" => {
                if let Some(i) = items.get(state.index) {
                    self.invoke(&i.action, w, cx)
                }
                return;
            }
            _ => return,
        }
        self.app_menu = Some(state);
        cx.notify()
    }
    pub(super) fn menu_strip(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let root = self
            .series
            .as_ref()
            .map(|s| s.root.as_path())
            .or_else(|| self.session.document.as_ref()?.input.document.path.parent());
        let name = root
            .map(|p| {
                p.file_name()
                    .unwrap_or(p.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.tr("Open workspace", "打开工作区").into());
        let switch = self.idle() && self.editor.is_none();
        row()
            .gap_1()
            .child(
                tool(t, "hamburger")
                    .size(px(26.))
                    .px_0()
                    .justify_center()
                    .child(icon("menu", t.text))
                    .on_click(cx.listener(|v, _, w, cx| {
                        if v.app_menu.is_some_and(|m| !m.switcher) {
                            v.app_menu = None;
                            cx.notify()
                        } else {
                            v.open_menu(false, w, cx)
                        }
                    })),
            )
            .child(
                row()
                    .id("workspace-switch")
                    .px_2()
                    .h(px(26.))
                    .rounded(px(t.radius))
                    .gap_1()
                    .text_sm()
                    .child(div().truncate().max_w(px(200.)).child(name))
                    .when(switch, |b| {
                        b.cursor_pointer()
                            .hover(|d| d.bg(t.raised))
                            .child(icon("down", t.muted).size(px(12.)))
                            .on_click(cx.listener(|v, _, w, cx| {
                                if v.app_menu.is_some_and(|m| m.switcher) {
                                    v.app_menu = None;
                                    cx.notify()
                                } else {
                                    v.open_menu(true, w, cx)
                                }
                            }))
                    }),
            )
    }
    pub(super) fn menu_popup(
        &self,
        state: MenuState,
        _window: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.theme;
        let items = self.menu_items(state.switcher);
        let left = if state.switcher { 38. } else { 8. };
        let panel = column()
            .id("menu-popup")
            .absolute()
            .left(px(left))
            .top(px(4.))
            .w(px(if state.switcher { 400. } else { 290. }))
            .p_1()
            .rounded_md()
            .border_1()
            .border_color(t.line)
            .bg(t.popover)
            .shadow_lg()
            .text_color(t.text)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(items.is_empty(), |d| {
                d.child(
                    div()
                        .p_2()
                        .text_color(t.muted)
                        .child(self.tr("No actions available", "没有可用操作")),
                )
            })
            .children(items.into_iter().enumerate().map(|(i, item)| {
                row()
                    .id(("menu-option", i))
                    .h(px(30.))
                    .gap_2()
                    .px_2()
                    .rounded_sm()
                    .cursor_pointer()
                    .when(i == state.index, |d| d.bg(t.tint))
                    .child(icon(item.symbol, t.muted).size(px(15.)))
                    .child(div().flex_1().min_w_0().truncate().child(item.name))
                    .child(div().text_xs().text_color(t.muted).child(item.key))
                    .on_hover(cx.listener(move |v, hover: &bool, _, cx| {
                        if *hover
                            && let Some(menu) = &mut v.app_menu
                            && menu.index != i
                        {
                            menu.index = i;
                            cx.notify()
                        }
                    }))
                    .on_click(cx.listener(move |v, _, w, cx| v.invoke(&item.action, w, cx)))
            }));
        let panel = if self.prefs.motion {
            panel
                .with_animation(
                    "menu-popup-enter",
                    Animation::new(Duration::from_millis(
                        (140.0 * self.prefs.pace_factor()).round() as u64,
                    ))
                    .with_easing(ease_out_quint()),
                    |d, delta| d.opacity(delta).top(px(4. - 4. * delta)),
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        };
        div()
            .absolute()
            .top(px(BAR_HEIGHT))
            .bottom_0()
            .left_0()
            .right_0()
            .occlude()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|v, _, _, cx| {
                    v.app_menu = None;
                    cx.notify()
                }),
            )
            .child(panel)
    }
}
