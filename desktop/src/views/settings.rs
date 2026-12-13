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
    (Page::Backends, "模型后端"),
    (Page::Profiles, "Profile"),
    (Page::Preferences, "翻译偏好"),
    (Page::Test, "连接测试"),
];
const NEW: &str = "＋ 新增";
const DEFAULTS: &str = "全局默认";
const INHERIT: &str = "继承配置";

enum Control {
    Input(Entity<Input>),
    Select(String, Vec<String>),
    Fixed(String),
}

pub(super) struct Editor {
    page: Page,
    selected: String,
    entries: Vec<String>,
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
            page: Page::Backends,
            selected: String::new(),
            entries: Vec::new(),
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
                self.input("名称", "", cx);
            } else {
                self.fixed("名称", &selected);
            }
        }
        match self.page {
            Page::Backends => {
                let b = file.backends.get(&selected).cloned().unwrap_or_default();
                self.input("后端 ID", b.id.unwrap_or_default(), cx);
                self.input("模型", b.model.as_deref().unwrap_or_default(), cx);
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
                    "API 格式",
                    current,
                    protocols.into_iter().map(String::from).collect(),
                );
                self.input("Base URL", b.base_url.unwrap_or_default(), cx);
                self.input("Endpoint URL", b.endpoint_url.unwrap_or_default(), cx);
                self.input("密钥环境变量", b.api_key_env.unwrap_or_default(), cx);
                if b.api_key.is_some() {
                    self.fixed("认证", "已配置的密钥保持隐藏，优先于环境变量");
                }
            }
            Page::Profiles => {
                let profile = file.profiles.get(&selected).cloned().unwrap_or_default();
                let mut list = sorted(file.backends.keys());
                list.insert(0, INHERIT.into());
                self.select(
                    "翻译后端",
                    profile.translator.as_deref().unwrap_or(INHERIT),
                    list.clone(),
                );
                self.select(
                    "审校后端",
                    profile.reviewer.as_deref().unwrap_or(INHERIT),
                    list,
                );
                self.select(
                    "设为默认",
                    if file.default_profile.as_ref() == Some(&selected)
                        || (selected == NEW && file.default_profile.is_none())
                    {
                        "是"
                    } else {
                        "否"
                    },
                    vec!["是".into(), "否".into()],
                );
            }
            Page::Preferences | Page::Test => match self.resolve(file) {
                Ok(settings) if self.page == Page::Test => {
                    self.fixed("翻译后端", &settings.backend.id);
                    self.fixed("模型", &settings.backend.model);
                    self.fixed(
                        "API 格式",
                        settings
                            .backend
                            .api_format
                            .map(|f| f.as_str())
                            .unwrap_or("mock"),
                    );
                }
                Ok(settings) => {
                    let opts = settings.translation;
                    self.input("源语言", opts.source_language, cx);
                    self.input("目标语言", opts.target_language, cx);
                    self.select(
                        "翻译模式",
                        opts.mode.as_str(),
                        MODES.iter().map(|(m, _)| m.as_str().to_owned()).collect(),
                    );
                    self.input("并发请求数", opts.translation_concurrency.to_string(), cx);
                    for (label, value) in [("使用缓存", opts.use_cache), ("断点续跑", opts.resume)]
                    {
                        self.select(
                            label,
                            if value { "开" } else { "关" },
                            vec!["开".into(), "关".into()],
                        );
                    }
                }
                Err(error) => self.fixed("配置错误", &error),
            },
        }
    }

    pub fn saved(&mut self, session: &Session, cx: &mut App) {
        if self.selected == NEW {
            self.selected = self.value("名称", cx);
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
        let name = get("名称");
        if self.selected == NEW && (name.is_empty() || self.entries.contains(&name)) {
            return Err("名称不能为空或重复".into());
        }
        Ok(match self.page {
            Page::Backends => SettingsEdit::Backend(BackendEdit {
                name,
                id: get("后端 ID"),
                model: get("模型"),
                api_format: if get("API 格式") == "mock" {
                    None
                } else {
                    Some(ApiFormat::parse(&get("API 格式")).map_err(|e| e.to_string())?)
                },
                base_url: optional("Base URL"),
                endpoint_url: optional("Endpoint URL"),
                api_key_env: optional("密钥环境变量"),
            }),
            Page::Profiles => SettingsEdit::Profile(ProfileEdit {
                name,
                translator: optional("翻译后端"),
                reviewer: optional("审校后端"),
                make_default: get("设为默认") == "是",
            }),
            Page::Preferences => SettingsEdit::Preferences(Preferences {
                profile: (self.selected != DEFAULTS).then(|| self.selected.clone()),
                source: get("源语言"),
                target: get("目标语言"),
                mode: TranslationMode::parse(&get("翻译模式")).map_err(|e| e.to_string())?,
                concurrency: get("并发请求数")
                    .parse()
                    .map_err(|_| "并发请求数应为正整数")?,
                cache: get("使用缓存") == "开",
                resume: get("断点续跑") == "开",
            }),
            Page::Test => return Err("连接测试不会写入配置".into()),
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
        let Some(config) = &self.session.config else {
            return panel
                .p_6()
                .child(
                    button(t, "reload", "重新读取配置", idle).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.editor = None;
                            v.run(Command::Load, cx);
                        },
                    )),
                );
        };
        let nav = column()
            .w(px(205.))
            .flex_none()
            .bg(t.panel)
            .p_4()
            .gap_2()
            .border_r_1()
            .border_color(t.line)
            .child(
                div()
                    .p_2()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("设置"),
            )
            .children(TABS.map(|(page, label)| {
                button(t, label, label, idle)
                    .justify_start()
                    .when(page == editor.page, |b| b.bg(t.tint).text_color(t.accent))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.idle()
                            && let Some(editor) = &mut v.editor
                        {
                            v.menu = None;
                            v.session.reset_status();
                            editor.page = page;
                            editor.selected.clear();
                            editor.refresh(&v.session, cx);
                            cx.notify();
                        }
                    }))
            }));
        let testing = editor.page == Page::Test;
        let hint = match editor.page {
            Page::Backends => "只填写密钥的环境变量名。修改环境变量后请重启应用。",
            Page::Profiles => "选择已保存的后端。继承配置会移除对应的后端引用。",
            Page::Preferences => "语言可填写名称或语言代码，例如 Auto、zh-Hans、en、ja。",
            Page::Test => "测试已保存的翻译后端。真实服务会收到一次最小请求，可能产生费用。",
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
                            primary(
                                t,
                                "submit",
                                if testing {
                                    "测试连接"
                                } else {
                                    "保存设置"
                                },
                                idle,
                            )
                            .on_click(cx.listener(|v, _, _, cx| v.submit_settings(cx))),
                        ),
                ),
        )
    }
}
