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
        let t = self.theme;
        let idle = self.idle();
        let panel = div().flex().flex_1().min_h_0().bg(t.bg);
        let entry = |id: &'static str, label: &'static str, symbol: &'static str, enabled: bool| {
            tool(t, id)
                .h(px(33.))
                .gap_2()
                .text_color(t.muted)
                .when(!enabled, |d| d.opacity(0.5))
                .child(icon(symbol, t.muted).size(px(16.)))
                .child(label)
        };
        let section = |label: &'static str| {
            div()
                .mt_4()
                .mb_1()
                .px_2()
                .text_xs()
                .text_color(t.muted)
                .child(label)
        };
        let nav = column()
            .id("settings-nav")
            .overflow_y_scroll()
            .w(px(208.))
            .flex_none()
            .bg(t.panel)
            .px_3()
            .py_4()
            .gap_1()
            .border_r_1()
            .border_color(t.line)
            .child(
                div()
                    .p_2()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Settings"),
            )
            .child(
                entry("appearance", "Appearance", "opts", true)
                    .justify_start()
                    .when(editor.appearance, |b| b.bg(t.tint).text_color(t.accent))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(e) = &mut v.editor {
                            e.terminal = false;
                            e.appearance = true;
                            e.about = false;
                            v.local.page = false;
                            v.menu = None;
                            cx.notify();
                        }
                    })),
            )
            .child(section("AI"))
            .children(TABS.map(|(page, label)| {
                entry(
                    label,
                    label,
                    match page {
                        Page::Backends => "server",
                        Page::Profiles => "user",
                        Page::Agent => "star",
                        Page::Preferences => "cc",
                    },
                    idle,
                )
                .justify_start()
                .when(
                    !editor.terminal
                        && !editor.appearance
                        && !editor.about
                        && !self.local.page
                        && page == editor.page,
                    |b| b.bg(t.tint).text_color(t.accent),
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
                entry("local-models", "Local Models", "folder", idle)
                    .justify_start()
                    .when(self.local.page, |b| b.bg(t.tint).text_color(t.accent))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if v.idle() {
                            if let Some(e) = &mut v.editor {
                                e.terminal = false;
                                e.appearance = false;
                                e.about = false;
                            }
                            v.local.page = true;
                            v.run(
                                Command::Models(
                                    subbake_app::models::ModelAction::List,
                                    String::new(),
                                ),
                                cx,
                            );
                        }
                    })),
            )
            .child(section("APPLICATION"))
            .child(
                entry("shell-settings", "Terminal", "terminal", true)
                    .when(editor.terminal, |b| b.bg(t.tint).text_color(t.accent))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(e) = &mut v.editor {
                            e.terminal = true;
                            e.about = false;
                            e.appearance = false;
                            v.local.page = false;
                            v.menu = None;
                            cx.notify()
                        }
                    })),
            )
            .child(
                entry("about", "About", "info", true)
                    .justify_start()
                    .when(editor.about, |b| b.bg(t.tint).text_color(t.accent))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(e) = &mut v.editor {
                            e.terminal = false;
                            e.appearance = false;
                            e.about = true;
                            v.local.page = false;
                            v.menu = None;
                            cx.notify()
                        }
                    })),
            );
        if editor.terminal {
            return panel.child(nav).child(self.shell_settings(cx));
        }
        if editor.appearance {
            return panel.child(nav).child(self.appearance_panel(cx));
        }
        if editor.about {
            static LOGO: std::sync::LazyLock<std::sync::Arc<gpui::Image>> =
                std::sync::LazyLock::new(|| {
                    std::sync::Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::Svg,
                        include_bytes!("../../assets/subbake.svg").to_vec(),
                    ))
                });
            return panel.child(nav).child(
                column()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap_3()
                    .child(gpui::img(LOGO.clone()).size(px(116.)))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("SubBake Studio"),
                    )
                    .child(div().text_color(t.muted).child(concat!(
                        "Version ",
                        env!("CARGO_PKG_VERSION"),
                        "  ·  Linux"
                    )))
                    .child(
                        div()
                            .mt_4()
                            .child("Subtitle translation and local speech recognition"),
                    )
                    .child(div().text_color(t.muted).child("GPL-3.0-only"))
                    .child(
                        button(t, "repo", "Project on GitHub ↗", true)
                            .on_click(|_, _, cx| cx.open_url(env!("CARGO_PKG_REPOSITORY"))),
                    ),
            );
        }
        if self.local.page {
            return panel.child(nav).child(self.local_models(cx));
        }
        if self.session.config.is_none() {
            return panel.child(nav).p_6().child(
                button(t, "reload", "Reload settings", idle).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.editor = None;
                        v.run(Command::Load, cx);
                    },
                )),
            );
        };
        if let Some(provider) = &editor.provider {
            return panel
                .child(nav)
                .child(self.provider_panel(editor, provider, cx));
        }
        let hint = match editor.page {
            Page::Backends => "",
            Page::Profiles => "Save a combination of models for a workspace or the CLI.",
            Page::Preferences => {
                "Choose a saved model for each role. Profiles can override global defaults."
            }
            Page::Agent => {
                "Choose the assistant’s model. Inherit uses the translation model. Thinking controls DeepSeek Chat and Messages."
            }
        };
        let mut form = column()
            .id("form")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .gap_4()
            .p_6()
            .child(
                div().text_lg().font_weight(FontWeight::SEMIBOLD).child(
                    TABS.iter()
                        .find(|(p, _)| *p == editor.page)
                        .map_or("", |(_, l)| *l),
                ),
            )
            .child(div().text_color(t.muted).child(hint))
            .when(editor.page != Page::Agent, |d| {
                d.child(self.choice(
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
                ))
            });
        for (label, field) in &editor.fields {
            let label = *label;
            let control = match field {
                Control::Input(input) => div().child(input.clone()),
                Control::Fixed(text) => div().py_2().child(text.clone()),
                Control::Select(current, values) => {
                    self.choice(cx, label, current, values.clone(), move |v, value, _| {
                        if let Some(editor) = &mut v.editor
                            && let Some((_, Control::Select(selected, _))) =
                                editor.fields.iter_mut().find(|(key, _)| *key == label)
                        {
                            *selected = value;
                        }
                    })
                }
            };
            form = form.child(
                div()
                    .flex()
                    .flex_none()
                    .gap_3()
                    .child(div().w(px(138.)).pt_2().text_color(t.muted).child(label))
                    .child(div().flex_1().min_w_0().child(control)),
            );
        }
        panel.child(nav).child(
            column()
                .flex_1()
                .min_w_0()
                .max_w(px(810.))
                .child(form)
                .child(
                    row()
                        .p_4()
                        .justify_end()
                        .border_t_1()
                        .border_color(t.line)
                        .child(
                            primary(t, "submit", "Save settings", idle)
                                .on_click(cx.listener(|v, _, _, cx| v.submit_settings(cx))),
                        ),
                ),
        )
    }
}
