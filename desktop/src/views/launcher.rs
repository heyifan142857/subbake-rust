use super::*;
use crate::components::input::Input;
#[derive(Clone)]
enum Action {
    File,
    Folder,
    Agent,
    Settings,
    Appearance,
    Quick,
    Commands,
    Browser,
    Queue,
    Quality,
    Options,
    Recent(PathBuf),
    Episode(String),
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
fn start_actions() -> [Item; 4] {
    [
        Item::new("Open file", "Ctrl O", "file", Action::File),
        Item::new("Open folder", "Ctrl Shift O", "folder", Action::Folder),
        Item::new("Command palette", "Ctrl Shift P", "opts", Action::Commands),
        Item::new("Settings", "Ctrl ,", "gear", Action::Settings),
    ]
}
impl Workspace {
    pub(super) fn save_appearance(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.theme = Theme::from_preferences(&self.prefs);
        cx.set_global(self.prefs.controls);
        w.set_background_appearance(self.prefs.background());
        if self.prefs.save().is_err() {
            self.session.error = Some("Could not save Studio preferences".into())
        }
        cx.notify()
    }
    pub(super) fn settings(&mut self, appearance: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        self.app_menu = None;
        self.focus.focus(w, cx);
        self.menu = None;
        self.options = false;
        self.local.page = false;
        self.session.reset_status();
        if appearance && let Some(e) = &mut self.editor {
            e.appearance = true;
            e.about = false;
            cx.notify();
            return;
        }
        self.editor = if self.editor.is_some() && !appearance {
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
            Action::File => self.pick(false, cx),
            Action::Folder => self.dialog(false, true, cx),
            Action::Agent => self.toggle_agent(cx),
            Action::Settings => self.settings(false, w, cx),
            Action::Appearance => self.settings(true, w, cx),
            Action::Quick => self.launch(true, w, cx),
            Action::Commands => self.launch(false, w, cx),
            Action::Browser => self.toggle_browser(cx),
            Action::Queue => {
                if let Some(s) = &mut self.series {
                    s.snapshot.collapsed = false;
                    self.queue_view = true;
                    self.persist()
                }
            }
            Action::Quality => self.inspect_season(cx),
            Action::Options => {
                self.options = !self.options;
                self.agent = false;
                self.menu = None;
            }
            Action::Recent(path) => {
                if self.idle() {
                    self.run(Command::Open(path.clone()), cx)
                }
            }
            Action::Episode(id) => {
                let top = self.top_row();
                if let Some(s) = &mut self.series {
                    if let Some(old) = s.snapshot.current.replace(id.clone()) {
                        s.snapshot.scroll.insert(old, top);
                    }
                    self.preview_episode(cx)
                }
            }
        }
        cx.notify()
    }
    fn items(&self, quick: bool, query: &str) -> Vec<Item> {
        let mut result = vec![];
        if self.editor.is_some() {
            result.push(Item::new(
                "Back to workspace",
                "Ctrl ,",
                "arrow",
                Action::Settings,
            ));
        } else if quick {
            if let Some(w) = &self.series {
                for e in &w.snapshot.episodes {
                    let name = e
                        .source
                        .as_ref()
                        .map(|s| s.label())
                        .unwrap_or_else(|| "Needs attention".into());
                    result.push(Item::new(
                        format!("{}   {name}", e.id),
                        "",
                        "cc",
                        Action::Episode(e.id.clone()),
                    ));
                }
            }
            if self.idle() {
                for path in &self.prefs.recent {
                    if self.series.as_ref().is_some_and(|w| w.root == *path) {
                        continue;
                    }
                    result.push(Item::new(
                        path.display().to_string(),
                        "Recent",
                        "file",
                        Action::Recent(path.clone()),
                    ));
                }
                result.extend(start_actions().into_iter().take(2));
            }
        } else {
            if self.idle() {
                result.extend(
                    start_actions()
                        .into_iter()
                        .filter(|e| !matches!(e.action, Action::Commands)),
                );
            }
            result.push(Item::new("Quick open", "Ctrl P", "file", Action::Quick));
            result.push(Item::new("Toggle Agent", "Ctrl J", "star", Action::Agent));
            if self.series.is_some() {
                result.push(Item::new(
                    "Toggle episodes",
                    "Ctrl B",
                    "cc",
                    Action::Browser,
                ));
                result.push(Item::new("Translation queue", "", "hist", Action::Queue));
                if self.idle() {
                    result.push(Item::new("Season QA", "", "check", Action::Quality));
                }
            }
            if self.session.document.is_some() || self.series.is_some() {
                result.push(Item::new(
                    "Translation options",
                    "",
                    "opts",
                    Action::Options,
                ));
            }
        }
        if !quick && self.idle() {
            result.push(Item::new("Appearance", "", "gear", Action::Appearance));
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
            .p_3()
            .gap_1()
            .rounded(px(t.radius * 1.4))
            .bg(t.panel)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .child(
                row()
                    .justify_between()
                    .pb_2()
                    .text_color(t.muted)
                    .child(if p.quick {
                        "Quick open"
                    } else {
                        "Command palette"
                    })
                    .child(
                        div()
                            .text_xs()
                            .child("↑ ↓  Navigate     Enter  Select     Esc  Close"),
                    ),
            )
            .child(p.input.clone());
        if items.is_empty() {
            panel = panel.child(div().p_3().text_color(t.muted).child("No matches"))
        }
        for (j, item) in items.into_iter().enumerate().skip(offset).take(8) {
            panel = panel.child(self.action_row(item, j, i == j, cx));
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(46.))
            .bg(gpui::rgba(0x100c0a65))
            .child(
                panel
                    .id("command-panel")
                    .on_mouse_down_out(cx.listener(|v, _, w, cx| v.palette_key("escape", w, cx))),
            )
    }
    pub(super) fn welcome(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let heading = |title: &'static str| {
            div()
                .px_3()
                .mb_2()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.muted)
                .child(title)
        };
        let mut left = column().flex_1().min_w_0().gap_1().child(heading("START"));
        for (i, item) in start_actions()
            .into_iter()
            .filter(|i| !matches!(i.action, Action::Settings))
            .enumerate()
        {
            left = left.child(self.action_row(item, i, false, cx))
        }
        let mut right = column().flex_1().min_w_0().gap_1().child(heading("RECENT"));
        if self.prefs.recent.is_empty() {
            right = right.child(
                column().p_3().gap_2().child("No recent projects").child(
                    div()
                        .text_color(t.muted)
                        .child("Files and folders you open will appear here."),
                ),
            );
        }
        for (i, path) in self.prefs.recent.iter().take(4).enumerate() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let parent = path.parent().unwrap_or(path).display().to_string();
            let path = path.clone();
            right = right.child(
                column()
                    .id(("recent", i))
                    .h(px(48.))
                    .justify_center()
                    .px_3()
                    .rounded(px(t.radius))
                    .cursor_pointer()
                    .hover(|b| b.bg(t.raised))
                    .child(div().truncate().child(name.into_owned()))
                    .child(div().text_xs().text_color(t.muted).truncate().child(parent))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.invoke(&Action::Recent(path.clone()), w, cx)
                    })),
            );
        }
        column()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .bg(t.bg)
            .child(
                column()
                    .w_full()
                    .max_w(px(720.))
                    .px_6()
                    .gap_3()
                    .child(
                        row()
                            .px_3()
                            .gap_2()
                            .text_3xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("SubBake")
                            .child(div().text_color(t.accent).child("Studio")),
                    )
                    .child(
                        div()
                            .px_3()
                            .text_color(t.muted)
                            .child("Drop subtitles, media or a series folder anywhere to begin."),
                    )
                    .child(
                        div()
                            .mt_5()
                            .flex()
                            .gap_6()
                            .child(left)
                            .child(div().w(px(1.)).bg(t.line))
                            .child(right),
                    ),
            )
    }
}

#[derive(Clone, Copy)]
pub(super) struct MenuState {
    group: usize,
    index: usize,
}
const GROUPS: [&str; 3] = ["File", "View", "Settings"];
const SWITCH: usize = GROUPS.len();
const TAB: f32 = 72.;
impl Workspace {
    fn menu_items(&self, group: usize) -> Vec<Item> {
        let mut items = self.items(false, "");
        if group == SWITCH {
            let mut recent = Vec::new();
            if self.idle() && self.editor.is_none() {
                recent.push(Item::new(
                    "Open workspace…",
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
                                "Recent",
                                "hist",
                                Action::Recent(path.clone()),
                            )
                        }),
                );
            }
            return recent;
        }
        items.retain(|i| match i.action {
            Action::File | Action::Folder | Action::Quick => group == 0,
            Action::Settings | Action::Appearance => group == 2,
            _ => group == 1,
        });
        if group == 1 {
            items.insert(
                0,
                Item::new("Command palette", "Ctrl Shift P", "opts", Action::Commands),
            )
        }
        items
    }
    pub(super) fn open_menu(&mut self, group: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        self.menu = None;
        self.app_menu = Some(MenuState { group, index: 0 });
        cx.notify()
    }
    pub(super) fn menu_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut state) = self.app_menu else {
            return;
        };
        let items = self.menu_items(state.group);
        let n = items.len().max(1);
        match key {
            "escape" | "f10" => {
                self.app_menu = None;
                cx.notify();
                return;
            }
            "left" | "right" if state.group != SWITCH => {
                let delta = if key == "left" { GROUPS.len() - 1 } else { 1 };
                self.open_menu((state.group + delta) % GROUPS.len(), w, cx);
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
        let active = self.app_menu.map(|s| s.group);
        if active.is_some_and(|g| g != SWITCH) {
            return row()
                .flex_none()
                .children(GROUPS.iter().enumerate().map(|(i, label)| {
                    tool(t, label)
                        .w(px(TAB))
                        .h(px(26.))
                        .justify_center()
                        .text_xs()
                        .child(*label)
                        .when(active == Some(i), |b| b.bg(t.tint).text_color(t.accent))
                        .on_hover(cx.listener(move |v, hover: &bool, w, cx| {
                            if *hover
                                && v.app_menu
                                    .is_some_and(|s| s.group != i && s.group != SWITCH)
                            {
                                v.open_menu(i, w, cx)
                            }
                        }))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if v.app_menu.is_some_and(|s| s.group == i) {
                                v.app_menu = None;
                                cx.notify()
                            } else {
                                v.open_menu(i, w, cx)
                            }
                        }))
                }));
        }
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
            .unwrap_or_else(|| "Open workspace".into());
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
                        v.open_menu(if v.editor.is_some() { 2 } else { 0 }, w, cx)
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
                                if v.app_menu.is_some() {
                                    v.app_menu = None;
                                    cx.notify()
                                } else {
                                    v.open_menu(SWITCH, w, cx)
                                }
                            }))
                    }),
            )
            .when(self.series.is_some() && self.editor.is_none(), |d| {
                d.child(
                    tool(t, "browser")
                        .h(px(26.))
                        .child(icon("cc", t.accent))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.app_menu = None;
                            v.toggle_browser(cx)
                        })),
                )
            })
    }
    pub(super) fn menu_popup(&self, state: MenuState, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let items = self.menu_items(state.group);
        let left = if state.group == SWITCH {
            38.
        } else {
            8. + state.group as f32 * TAB
        };
        let panel = column()
            .id("menu-popup")
            .absolute()
            .left(px(left))
            .top_0()
            .w(px(if state.group == SWITCH { 400. } else { 290. }))
            .p_1()
            .rounded_md()
            .border_1()
            .border_color(t.line)
            .bg(t.panel)
            .shadow_lg()
            .text_color(t.text)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(items.is_empty(), |d| {
                d.child(
                    div()
                        .p_2()
                        .text_color(t.muted)
                        .child("No actions available"),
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
