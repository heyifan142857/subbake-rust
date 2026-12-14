use super::*;
use crate::components::input::Input;
use crate::state::MODES;
use subbake_app::configuration::{
    ApiFormat, BackendEdit, ConfigFile, Preferences, ProfileEdit, ResolvedSettings, SettingsEdit,
    SettingsOverrides, TranslationMode,
};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Backends,
    Profiles,
    Preferences,
    Test,
}

const TABS: [(Page, &str); 4] = [
    (Page::Backends, "Backends"),
    (Page::Profiles, "Profile"),
    (Page::Preferences, "Preferences"),
    (Page::Test, "Connection test"),
];
const KEY_VARIABLE: &str = "API key variable";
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
    reveal_inline: bool,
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
            reveal_inline: false,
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
        self.reveal_inline = false;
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
        if matches!(self.page, Page::Backends | Page::Profiles) {
            if selected == NEW {
                self.input("Name", "", cx);
            } else {
                self.fixed("Name", &selected);
            }
        }
        match self.page {
            Page::Backends => {
                let b = file.backends.get(&selected).cloned().unwrap_or_default();
                self.input("Backend ID", b.id.unwrap_or_default(), cx);
                self.input("Model", b.model.as_deref().unwrap_or_default(), cx);
                let protocols = vec![
                    "openai_chat",
                    "openai_responses",
                    "anthropic_messages",
                    "gemini_generate_content",
                    "mock",
                ];
                let current = b
                    .api_format
                    .map(|f| f.as_str())
                    .unwrap_or(if b.model.is_none() {
                        "openai_chat"
                    } else {
                        "mock"
                    });
                self.select(
                    "API format",
                    current,
                    protocols.into_iter().map(String::from).collect(),
                );
                self.input("Base URL", b.base_url.unwrap_or_default(), cx);
                self.input("Endpoint URL", b.endpoint_url.unwrap_or_default(), cx);
                let variable = Input::new(b.api_key_env.unwrap_or_default(), cx);
                variable.update(cx, |v, _| v.set_masked(true));
                self.fields.push((KEY_VARIABLE, Control::Input(variable)));
                if b.api_key.is_some() {
                    self.fixed("API key", "Read-only · Overrides the variable above");
                }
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
            Page::Preferences | Page::Test => match self.resolve(file) {
                Ok(settings) if self.page == Page::Test => {
                    self.fixed("Translator", &settings.backend.id);
                    self.fixed("Model", &settings.backend.model);
                    self.fixed(
                        "API format",
                        settings
                            .backend
                            .api_format
                            .map(|f| f.as_str())
                            .unwrap_or("mock"),
                    );
                }
                Ok(settings) => {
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
            self.selected = self.value("Name", cx);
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
            Page::Backends => SettingsEdit::Backend(BackendEdit {
                name,
                id: get("Backend ID"),
                model: get("Model"),
                api_format: if get("API format") == "mock" {
                    None
                } else {
                    Some(ApiFormat::parse(&get("API format")).map_err(|e| e.to_string())?)
                },
                base_url: optional("Base URL"),
                endpoint_url: optional("Endpoint URL"),
                api_key_env: optional(KEY_VARIABLE),
            }),
            Page::Profiles => SettingsEdit::Profile(ProfileEdit {
                name,
                translator: optional("Translator"),
                reviewer: optional("Reviewer"),
                make_default: get("Set as default") == "Yes",
            }),
            Page::Preferences => SettingsEdit::Preferences(Preferences {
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
            }),
            Page::Test => return Err("Connection tests do not save settings".into()),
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
        let command = if editor.page == Page::Test {
            editor
                .resolve(&config.file)
                .map(|s| Command::Test(Box::new(s)))
        } else {
            editor
                .change(cx)
                .map(|change| Command::Save(config.path.clone(), Box::new(change)))
        };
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
            .child(section("TRANSLATION"))
            .children(TABS.map(|(page, label)| {
                entry(
                    label,
                    label,
                    match page {
                        Page::Backends => "server",
                        Page::Profiles => "user",
                        Page::Test => "check",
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
        let Some(config) = &self.session.config else {
            return panel.child(nav).p_6().child(
                button(t, "reload", "Reload settings", idle).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.editor = None;
                        v.run(Command::Load, cx);
                    },
                )),
            );
        };
        let testing = editor.page == Page::Test;
        let hint = match editor.page {
            Page::Backends => {
                "Enter the environment variable name only. Restart after changing its value."
            }
            Page::Profiles => "Choose a saved backend. Inherit removes the override.",
            Page::Preferences => "Use a language name or code, such as Auto, zh-Hans, en or ja.",
            Page::Test => "Test the saved translator. A small request may incur charges.",
        };
        let mut form = column()
            .id("form")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .gap_4()
            .p_6()
            .child(
                div()
                    .text_color(t.muted)
                    .child(config.path.display().to_string()),
            )
            .child(self.choice(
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
            .child(div().text_color(t.muted).child(hint));
        let eye = |id, visible: bool, name: &'static str| {
            let action = if visible { "Hide" } else { "Show" };
            tool(t, id)
                .child(icon(
                    if visible { "eye-off" } else { "eye" },
                    if visible { t.accent } else { t.muted },
                ))
                .tooltip(move |_, cx| cx.new(|_| dock::Hint(t, format!("{action} {name}"))).into())
        };
        for (label, field) in &editor.fields {
            let label = *label;
            let control = match field {
                Control::Input(input) if label == KEY_VARIABLE => {
                    let field = input.clone();
                    row()
                        .gap_1()
                        .child(div().flex_1().min_w_0().child(input.clone()))
                        .child(
                            eye("show-variable", !input.read(cx).masked(), label).on_click(
                                cx.listener(move |_, _, window, cx| {
                                    field.update(cx, |v, cx| {
                                        v.set_masked(!v.masked());
                                        v.focus(window, cx);
                                        cx.notify();
                                    });
                                    cx.notify();
                                }),
                            ),
                        )
                }
                Control::Fixed(hint) if label == "API key" => {
                    let value = if editor.reveal_inline {
                        config
                            .file
                            .backends
                            .get(&editor.selected)
                            .and_then(|b| b.api_key.clone())
                            .unwrap_or_default()
                    } else {
                        "••••••••••••".into()
                    };
                    column()
                        .gap_1()
                        .child(
                            row()
                                .gap_1()
                                .child(
                                    div()
                                        .id("inline-key")
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_x_scroll()
                                        .whitespace_nowrap()
                                        .p_2()
                                        .child(value),
                                )
                                .child(eye("show-inline", editor.reveal_inline, label).on_click(
                                    cx.listener(|v, _, _, cx| {
                                        if let Some(e) = &mut v.editor {
                                            e.reveal_inline = !e.reveal_inline;
                                            cx.notify();
                                        }
                                    }),
                                )),
                        )
                        .child(div().text_xs().text_color(t.muted).child(hint.clone()))
                }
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
                            primary(
                                t,
                                "submit",
                                if testing {
                                    "Test connection"
                                } else {
                                    "Save settings"
                                },
                                idle,
                            )
                            .on_click(cx.listener(|v, _, _, cx| v.submit_settings(cx))),
                        ),
                ),
        )
    }
}
