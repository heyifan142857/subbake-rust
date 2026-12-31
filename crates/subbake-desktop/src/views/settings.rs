use super::*;
use crate::components::input::Input;
use crate::state::MODES;
use subbake_app::configuration::{
    ConfigFile, Preferences, ProfileEdit, ResolvedSettings, SettingsEdit, SettingsOverrides,
    TranslationMode,
};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Backends,
    Profiles,
    Preferences,
    Agent,
}

const TABS: [(Page, &str); 4] = [
    (Page::Backends, "Providers"),
    (Page::Preferences, "Translation"),
    (Page::Agent, "Agent"),
    (Page::Profiles, "Profiles"),
];
pub(in crate::views) mod layout;
mod providers;
const NEW: &str = "+ Add new";
const DEFAULTS: &str = "Global defaults";
const INHERIT: &str = "Inherit";

enum Control {
    Input(Entity<Input>),
    Select(String, Vec<String>),
    Fixed(String),
}

pub(super) struct Editor {
    pub(super) appearance: bool,
    pub(super) appearance_page: u8,
    pub(super) about: bool,
    terminal: bool,
    page: Page,
    selected: String,
    entries: Vec<String>,
    provider: Option<providers::ProviderForm>,
    fields: Vec<(&'static str, Control)>,
}

fn sorted<'a>(names: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut items: Vec<_> = names.cloned().collect();
    items.sort();
    items
}

impl Editor {
    pub fn new(session: &Session, cx: &mut App) -> Self {
        let mut view = Self {
            terminal: false,
            appearance: false,
            appearance_page: 0,
            about: false,
            page: Page::Backends,
            selected: String::new(),
            entries: Vec::new(),
            provider: None,
            fields: Vec::new(),
        };
        view.refresh(session, cx);
        view
    }

    fn input(&mut self, label: &'static str, text: impl Into<String>, cx: &mut App) {
        self.fields
            .push((label, Control::Input(Input::new(text.into(), cx))));
    }

    fn select(&mut self, label: &'static str, current: &str, options: Vec<String>) {
        self.fields
            .push((label, Control::Select(current.to_owned(), options)));
    }

    fn fixed(&mut self, label: &'static str, value: &str) {
        self.fields.push((label, Control::Fixed(value.to_owned())));
    }

    pub fn refresh(&mut self, session: &Session, cx: &mut App) {
        self.provider = None;
        self.fields.clear();
        let Some(config) = &session.config else {
            return;
        };
        let file = &config.file;
        let mut names = if self.page == Page::Backends {
            sorted(file.backends.keys())
        } else {
            sorted(file.profiles.keys())
        };
        if matches!(self.page, Page::Backends | Page::Profiles) {
            names.push(NEW.into());
        } else {
            names.insert(0, DEFAULTS.into());
        }
        if !names.contains(&self.selected) {
            self.selected = config
                .profile
                .clone()
                .filter(|name| self.page != Page::Backends && names.contains(name))
                .unwrap_or_else(|| names[0].clone());
        }
        self.entries = names;
        let selected = self.selected.clone();
        if self.page == Page::Profiles {
            if selected == NEW {
                self.input("Name", "", cx);
            } else {
                self.fixed("Name", &selected);
            }
        }
        match self.page {
            Page::Backends => {
                self.provider = Some(providers::ProviderForm::new(file, &selected, 0, cx));
            }
            Page::Profiles => {
                let profile = file.profiles.get(&selected).cloned().unwrap_or_default();
                let mut list = sorted(file.backends.keys());
                list.insert(0, INHERIT.into());
                self.select(
                    "Translator",
                    profile.translator.as_deref().unwrap_or(INHERIT),
                    list.clone(),
                );
                self.select(
                    "Reviewer",
                    profile.reviewer.as_deref().unwrap_or(INHERIT),
                    list,
                );
                self.select(
                    "Set as default",
                    if file.default_profile.as_ref() == Some(&selected)
                        || (selected == NEW && file.default_profile.is_none())
                    {
                        "Yes"
                    } else {
                        "No"
                    },
                    vec!["Yes".into(), "No".into()],
                );
            }
            Page::Agent => {
                self.select(
                    "Thinking",
                    if file.defaults.agent.disable_thinking == Some(true) {
                        "Off"
                    } else {
                        "Auto"
                    },
                    vec!["Auto".into(), "Off".into()],
                );
                let mut names = sorted(file.backends.keys());
                names.insert(0, INHERIT.into());
                self.select(
                    "Agent model",
                    file.defaults.agent.backend.as_deref().unwrap_or(INHERIT),
                    names,
                );
            }
            Page::Preferences => match self.resolve(file) {
                Ok(settings) => {
                    let mut choices = sorted(file.backends.keys());
                    choices.insert(0, INHERIT.into());
                    let options = file.profiles.get(&selected).unwrap_or(&file.defaults);
                    self.select(
                        "Translation model",
                        options.translator.as_deref().unwrap_or(INHERIT),
                        choices.clone(),
                    );
                    self.select(
                        "Review model",
                        options.reviewer.as_deref().unwrap_or(INHERIT),
                        choices,
                    );
                    let opts = settings.translation;
                    self.input("Source language", opts.source_language, cx);
                    self.input("Target language", opts.target_language, cx);
                    self.select(
                        "Translation mode",
                        opts.mode.as_str(),
                        MODES.iter().map(|(m, _)| m.as_str().to_owned()).collect(),
                    );
                    self.input("Concurrency", opts.translation_concurrency.to_string(), cx);
                    for (label, value) in [("Use cache", opts.use_cache), ("Resume", opts.resume)] {
                        self.select(
                            label,
                            if value { "On" } else { "Off" },
                            vec!["On".into(), "Off".into()],
                        );
                    }
                }
                Err(error) => self.fixed("Configuration error", &error),
            },
        }
    }

    pub fn saved(&mut self, session: &Session, cx: &mut App) {
        if self.selected == NEW {
            self.selected = self
                .provider
                .as_ref()
                .map(|f| f.name.read(cx).text.trim().to_owned())
                .unwrap_or_else(|| self.value("Name", cx));
        }
        self.refresh(session, cx);
    }

    fn resolve(&self, file: &ConfigFile) -> Result<ResolvedSettings, String> {
        if self.selected == DEFAULTS {
            subbake_app::configuration::resolve_defaults(file).map_err(|e| tasks::message(&e))
        } else {
            file.resolve(Some(&self.selected), SettingsOverrides::default())
                .map(|(s, _)| s)
                .map_err(|e| e.to_string())
        }
    }

    fn value(&self, label: &str, cx: &App) -> String {
        match self
            .fields
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, control)| control)
        {
            Some(Control::Input(input)) => input.read(cx).text.trim().to_owned(),
            Some(Control::Fixed(value) | Control::Select(value, _)) => value.clone(),
            None => String::new(),
        }
    }

    fn change(&self, cx: &App) -> Result<SettingsEdit, String> {
        let get = |key| self.value(key, cx);
        let optional = |key| {
            let value = get(key);
            (!value.is_empty() && value != INHERIT).then_some(value)
        };
        let name = get("Name");
        if self.selected == NEW && (name.is_empty() || self.entries.contains(&name)) {
            return Err("Enter a unique name".into());
        }
        Ok(match self.page {
            Page::Backends => return Err("Choose a provider".into()),
            Page::Profiles => SettingsEdit::Profile(ProfileEdit {
                name,
                translator: optional("Translator"),
                reviewer: optional("Reviewer"),
                make_default: get("Set as default") == "Yes",
            }),
            Page::Preferences => SettingsEdit::Translation(
                Preferences {
                    profile: (self.selected != DEFAULTS).then(|| self.selected.clone()),
                    source: get("Source language"),
                    target: get("Target language"),
                    mode: TranslationMode::parse(&get("Translation mode"))
                        .map_err(|e| e.to_string())?,
                    concurrency: get("Concurrency")
                        .parse()
                        .map_err(|_| "Concurrency must be a positive integer")?,
                    cache: get("Use cache") == "On",
                    resume: get("Resume") == "On",
                },
                optional("Translation model"),
                optional("Review model"),
            ),
            Page::Agent => SettingsEdit::Agent(optional("Agent model"), get("Thinking") == "Off"),
        })
    }
}

impl Workspace {
    fn submit_settings(&mut self, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        let (Some(editor), Some(config)) = (&self.editor, &self.session.config) else {
            return;
        };
        let command = editor
            .change(cx)
            .map(|change| Command::Save(config.path.clone(), Box::new(change)));
        match command {
            Ok(command) => self.run(command, cx),
            Err(error) => {
                self.session.error = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn settings_panel(&self, editor: &Editor, cx: &Context<Self>) -> Div {
        use crate::views::settings::layout as sl;
        let t = self.theme;
        let idle = self.idle();
        let max_w = self.prefs.page_max_width();
        let panel = div().flex().flex_1().min_w_0().min_h_0();
        let section = |label: &'static str| {
            div()
                .mt_3()
                .mb_1()
                .px_2()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.muted)
                .child(label)
        };
        let entry = |id: &'static str,
                     label: &'static str,
                     symbol: &'static str,
                     active: bool,
                     enabled: bool|
         -> gpui::Stateful<Div> {
            row()
                .id(id)
                .h(px(32.))
                .flex_none()
                .px_2()
                .gap_2()
                .rounded(px(t.radius))
                .text_sm()
                .text_color(if active { t.accent } else { t.text })
                .when(active, |b| b.bg(t.tint))
                .when(!enabled, |b| b.opacity(0.45))
                .when(enabled, |b| {
                    b.cursor_pointer()
                        .hover(move |s| s.bg(if active { t.tint } else { t.raised }))
                })
                .child(icon(symbol, if active { t.accent } else { t.muted }).size(px(15.)))
                .child(div().flex_1().min_w_0().truncate().child(label))
        };
        let nav_list = column()
            .id("settings-nav-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .pb_4()
            .child(section("Interface"))
            .child(
                entry(
                    "appearance",
                    "Appearance",
                    "opts",
                    editor.appearance && editor.appearance_page == 0,
                    true,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(e) = &mut v.editor {
                        e.terminal = false;
                        e.appearance = true;
                        e.appearance_page = 0;
                        e.about = false;
                        v.local.page = false;
                        v.menu = None;
                        cx.notify();
                    }
                })),
            )
            .child(
                entry(
                    "typography",
                    "Typography",
                    "cc",
                    editor.appearance && editor.appearance_page == 1,
                    true,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(e) = &mut v.editor {
                        e.terminal = false;
                        e.appearance = true;
                        e.appearance_page = 1;
                        e.about = false;
                        v.local.page = false;
                        v.menu = None;
                        cx.notify();
                    }
                })),
            )
            .child(
                entry(
                    "interaction",
                    "Interaction",
                    "gear",
                    editor.appearance && editor.appearance_page == 2,
                    true,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(e) = &mut v.editor {
                        e.terminal = false;
                        e.appearance = true;
                        e.appearance_page = 2;
                        e.about = false;
                        v.local.page = false;
                        v.menu = None;
                        cx.notify();
                    }
                })),
            )
            .child(
                entry(
                    "custom-css",
                    "Custom CSS",
                    "file",
                    editor.appearance && editor.appearance_page == 3,
                    true,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(e) = &mut v.editor {
                        e.terminal = false;
                        e.appearance = true;
                        e.appearance_page = 3;
                        e.about = false;
                        v.local.page = false;
                        v.menu = None;
                        cx.notify();
                    }
                })),
            )
            .child(section("Models"))
            .children(TABS.map(|(page, label)| {
                let active = !editor.terminal
                    && !editor.appearance
                    && !editor.about
                    && !self.local.page
                    && page == editor.page;
                entry(
                    label,
                    label,
                    match page {
                        Page::Backends => "server",
                        Page::Profiles => "user",
                        Page::Agent => "star",
                        Page::Preferences => "cc",
                    },
                    active,
                    idle,
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    if v.idle()
                        && let Some(editor) = &mut v.editor
                    {
                        v.menu = None;
                        v.session.reset_status();
                        v.local.page = false;
                        editor.terminal = false;
                        editor.appearance = false;
                        editor.about = false;
                        editor.page = page;
                        editor.selected.clear();
                        editor.refresh(&v.session, cx);
                        cx.notify();
                    }
                }))
            }))
            .child(
                entry(
                    "local-models",
                    "Local Models",
                    "folder",
                    self.local.page,
                    idle,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if v.idle() {
                        if let Some(e) = &mut v.editor {
                            e.terminal = false;
                            e.appearance = false;
                            e.about = false;
                        }
                        v.local.page = true;
                        v.run(
                            Command::Models(subbake_app::models::ModelAction::List, String::new()),
                            cx,
                        );
                    }
                })),
            )
            .child(section("Application"))
            .child(
                entry(
                    "shell-settings",
                    "Terminal",
                    "terminal",
                    editor.terminal,
                    true,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(e) = &mut v.editor {
                        e.terminal = true;
                        e.about = false;
                        e.appearance = false;
                        v.local.page = false;
                        cx.notify();
                    }
                })),
            )
            .child(
                entry("about", "About", "info", editor.about, true).on_click(cx.listener(
                    |v, _, _, cx| {
                        if let Some(e) = &mut v.editor {
                            e.terminal = false;
                            e.appearance = false;
                            e.about = true;
                            v.local.page = false;
                            cx.notify();
                        }
                    },
                )),
            );
        let nav = column()
            .id("settings-nav")
            .w(px(216.))
            .flex_none()
            .min_h_0()
            .bg(t.panel)
            .border_r_1()
            .border_color(t.line)
            .child(
                div()
                    .flex()
                    .h(px(52.))
                    .flex_none()
                    .px_4()
                    .items_center()
                    .border_b_1()
                    .border_color(t.line)
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    ),
            )
            .child(nav_list);
        if editor.terminal {
            return panel.child(nav).child(sl::page_frame(
                t,
                "Terminal",
                "Terminal text and colors apply immediately; shell and environment settings apply to new tabs.",
                "shell-scroll",
                self.shell_settings(cx),
                max_w,
                None,
                None,
            ));
        }
        if editor.appearance {
            return panel.child(nav).child(match editor.appearance_page {
                1 => self.typography_panel(cx),
                2 => self.interaction_panel(cx),
                3 => self.css_panel(cx),
                _ => self.appearance_panel(cx),
            });
        }
        if editor.about {
            static LOGO: std::sync::LazyLock<std::sync::Arc<gpui::Image>> =
                std::sync::LazyLock::new(|| {
                    std::sync::Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::Svg,
                        include_bytes!("../../assets/subbake.svg").to_vec(),
                    ))
                });
            let about_body = column()
                .flex()
                .flex_col()
                .w_full()
                .pt_8()
                .items_center()
                .gap_3()
                .child(gpui::img(LOGO.clone()).size(px(96.)))
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("SubBake Studio"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(t.muted)
                        .child(concat!("Version ", env!("CARGO_PKG_VERSION"))),
                )
                .child(
                    div()
                        .mt_2()
                        .text_color(t.muted)
                        .child("Subtitle translation and local speech recognition"),
                )
                .child(div().text_xs().text_color(t.muted).child("GPL-3.0-only"))
                .child(
                    button(t, "repo", "Project on GitHub", true)
                        .h(px(32.))
                        .text_sm()
                        .on_click(|_, _, cx| cx.open_url(env!("CARGO_PKG_REPOSITORY"))),
                );
            return panel.child(nav).child(sl::page_frame(
                t,
                "About",
                "Native subtitle translation workbench.",
                "about-scroll",
                about_body,
                max_w,
                None,
                None,
            ));
        }
        if self.local.page {
            return panel.child(nav).child(
                column()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .bg(t.bg)
                    .child(self.local_models(cx)),
            );
        }
        if self.session.config.is_none() {
            let body = column()
                .flex()
                .flex_col()
                .gap_3()
                .child("Settings could not be loaded.")
                .child(
                    button(t, "reload", "Reload settings", idle).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.editor = None;
                            v.run(Command::Load, cx);
                        },
                    )),
                );
            return panel.child(nav).child(sl::page_frame(
                t,
                "Settings",
                "Workspace configuration.",
                "settings-error-scroll",
                body,
                max_w,
                None,
                None,
            ));
        }
        if let Some(provider) = &editor.provider {
            return panel.child(nav).child(
                column()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .bg(t.bg)
                    .child(self.provider_panel(editor, provider, cx)),
            );
        }
        let hint = match editor.page {
            Page::Backends => "Configure model providers.",
            Page::Profiles => "Save a combination of models for a workspace or the CLI.",
            Page::Preferences => {
                "Choose a saved model for each role. Profiles can override global defaults."
            }
            Page::Agent => {
                "Choose the assistant model. Inherit uses the translation model. Thinking controls DeepSeek Chat and Messages."
            }
        };
        let title = TABS
            .iter()
            .find(|(p, _)| *p == editor.page)
            .map_or("Settings", |(_, l)| *l);
        let mut rows = Vec::new();
        if editor.page != Page::Agent {
            let entry_title = if editor.page == Page::Backends {
                "Provider"
            } else {
                "Profile"
            };
            rows.push(sl::row_shell(
                t,
                entry_title,
                Some("Choose which configuration to edit."),
                div().w(px(280.)).child(self.choice(
                    cx,
                    "entry",
                    &editor.selected,
                    editor.entries.clone(),
                    |v, selected, cx| {
                        v.session.reset_status();
                        if let Some(editor) = &mut v.editor {
                            editor.selected = selected;
                            editor.refresh(&v.session, cx);
                        }
                    },
                )),
            ));
            rows.push(div().h(px(1.)).bg(t.line.opacity(0.6)).my_3());
        }
        for (label, field) in &editor.fields {
            let label = *label;
            let control: Div = match field {
                Control::Input(input) => div().w(px(280.)).child(input.clone()),
                Control::Fixed(text) => div()
                    .w(px(280.))
                    .min_w_0()
                    .text_sm()
                    .text_color(t.text)
                    .child(text.clone()),
                Control::Select(current, values) => div().w(px(280.)).child(self.choice(
                    cx,
                    label,
                    current,
                    values.clone(),
                    move |v, value, _| {
                        if let Some(editor) = &mut v.editor
                            && let Some((_, Control::Select(selected, _))) =
                                editor.fields.iter_mut().find(|(key, _)| *key == label)
                        {
                            *selected = value;
                        }
                    },
                )),
            };
            rows.push(sl::row_shell(t, label, None, control));
        }
        let status_text = if let Some(error) = self.session.error.as_ref() {
            (t.danger, error.clone())
        } else if let Some(message) = self.session.message.as_ref() {
            (t.accent, message.clone())
        } else if !idle {
            (t.muted, "Working...".to_owned())
        } else {
            (
                t.muted,
                "Changes are written to config.toml when saved.".to_owned(),
            )
        };
        let footer = row()
            .w_full()
            .items_center()
            .justify_between()
            .gap_4()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(status_text.0)
                    .child(status_text.1),
            )
            .child(
                primary(t, "submit", "Save settings", idle)
                    .h(px(32.))
                    .on_click(cx.listener(|v, _, _, cx| v.submit_settings(cx))),
            );
        panel.child(nav).child(sl::page_frame(
            t,
            title,
            hint,
            "form",
            sl::rows_container(rows),
            max_w,
            None,
            Some(footer),
        ))
    }
}
