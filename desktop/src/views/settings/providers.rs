use super::*;
use subbake_app::configuration::ProbeKind;
use subbake_app::configuration::{
    ApiFormat, BackendConfig, ProviderEdit, default_api_key_env, is_reference,
};

struct Preset {
    title: &'static str,
    id: &'static str,
    host: &'static str,
    format: ApiFormat,
    models: &'static [&'static str],
}
const PRESETS: &[Preset] = &[
    Preset {
        title: "DeepSeek",
        id: "deepseek",
        host: "https://api.deepseek.com",
        format: ApiFormat::OpenaiChat,
        models: &["deepseek-flash", "deepseek-v4-pro"],
    },
    Preset {
        title: "OpenAI",
        id: "openai",
        host: "https://api.openai.com/v1",
        format: ApiFormat::OpenaiChat,
        models: &["gpt-4.1-mini", "gpt-4.1"],
    },
    Preset {
        title: "Anthropic",
        id: "anthropic",
        host: "https://api.anthropic.com/v1",
        format: ApiFormat::AnthropicMessages,
        models: &["claude-sonnet-4-6", "claude-opus-4-6"],
    },
    Preset {
        title: "Google Gemini",
        id: "gemini",
        host: "https://generativelanguage.googleapis.com/v1beta",
        format: ApiFormat::GeminiGenerateContent,
        models: &["gemini-2.5-flash", "gemini-2.5-pro"],
    },
    Preset {
        title: "OpenRouter",
        id: "openrouter",
        host: "https://openrouter.ai/api/v1",
        format: ApiFormat::OpenaiChat,
        models: &[],
    },
    Preset {
        title: "Custom",
        id: "custom",
        host: "",
        format: ApiFormat::OpenaiChat,
        models: &[],
    },
    Preset {
        title: "Mock",
        id: "mock",
        host: "",
        format: ApiFormat::OpenaiChat,
        models: &["mock"],
    },
];

pub(super) struct ProviderForm {
    pub(super) name: Entity<Input>,
    id: Entity<Input>,
    model: Entity<Input>,
    host: Entity<Input>,
    key: Entity<Input>,
    variable: Entity<Input>,
    endpoint: Entity<Input>,
    header: Entity<Input>,
    prefix: Entity<Input>,
    timeout: Entity<Input>,
    protocol: String,
    preset: usize,
    advanced: bool,
    environment: bool,
    models: Vec<String>,
    first: bool,
    revealed: Option<String>,
}

fn text(input: &Entity<Input>, cx: &App) -> String {
    input.read(cx).text.trim().to_owned()
}
fn optional(input: &Entity<Input>, cx: &App) -> Option<String> {
    let value = text(input, cx);
    (!value.is_empty()).then_some(value)
}

impl ProviderForm {
    pub(super) fn new(file: &ConfigFile, selected: &str, preset: usize, cx: &mut App) -> Self {
        let saved = file.backends.get(selected);
        let preset = saved
            .map(|b| {
                PRESETS
                    .iter()
                    .position(|p| Some(p.id) == b.id.as_deref())
                    .unwrap_or(5)
            })
            .unwrap_or(preset);
        let p = &PRESETS[preset];
        let mut name = selected.to_owned();
        if selected == NEW {
            name = p.id.into();
            let mut index = 2;
            while file.backends.contains_key(&name) {
                name = format!("{}-{index}", p.id);
                index += 1;
            }
        }
        let b = saved.cloned().unwrap_or_default();
        let key = Input::new(
            b.api_key
                .as_ref()
                .filter(|s| !is_reference(s))
                .cloned()
                .unwrap_or_default(),
            cx,
        );
        key.update(cx, |v, _| {
            v.stored_secret = b.api_key.as_deref().is_some_and(is_reference);
            v.set_masked(true);
        });
        let variable = b
            .api_key_env
            .unwrap_or_else(|| default_api_key_env(p.id).unwrap_or_default().into());
        let environment = saved.is_some() && b.api_key.is_none() && variable_set(&variable);
        let protocol = b.api_format.unwrap_or(p.format).as_str().to_owned();
        let host = b.base_url.unwrap_or_else(|| {
            if saved.is_some() {
                String::new()
            } else {
                p.host.into()
            }
        });
        Self {
            name: Input::new(name, cx),
            id: Input::new(b.id.unwrap_or_else(|| p.id.into()), cx),
            host: Input::new(host, cx),
            model: Input::new(
                b.model
                    .unwrap_or_else(|| p.models.first().copied().unwrap_or_default().to_string()),
                cx,
            ),
            key,
            revealed: None,
            variable: Input::new(variable, cx),
            endpoint: Input::new(b.endpoint_url.unwrap_or_default(), cx),
            header: Input::new(b.auth_header.unwrap_or_default(), cx),
            prefix: Input::new(b.auth_prefix.unwrap_or_default(), cx),
            timeout: Input::new(b.timeout_seconds.unwrap_or(120.).to_string(), cx),
            protocol,
            preset,
            advanced: p.id == "custom",
            environment,
            models: p.models.iter().map(|s| s.to_string()).collect(),
            first: file.default_profile.is_none()
                && file.defaults.translator.is_none()
                && file.defaults.backend.id.is_none()
                && file.backends.is_empty(),
        }
    }

    fn draft(&self, file: &ConfigFile, selected: &str, cx: &App) -> Result<ProviderEdit, String> {
        let name = text(&self.name, cx);
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err("Use letters, numbers, - or _ for the saved name.".into());
        }
        if selected == NEW && file.backends.contains_key(&name) {
            return Err("Choose a unique name.".into());
        }
        let saved = file.backends.get(selected);
        let original = saved.and_then(|s| s.api_key.clone());
        let mut config = BackendConfig::new(text(&self.id, cx), text(&self.model, cx));
        let mut replace_key = false;
        if config.id != "mock" {
            config.api_format =
                Some(ApiFormat::parse(&self.protocol).map_err(|_| "Select an API format")?);
            config.base_url = optional(&self.host, cx);
            config.endpoint_url = optional(&self.endpoint, cx);
            config.timeout_seconds = text(&self.timeout, cx)
                .parse()
                .map_err(|_| "Enter a timeout in seconds")?;
            config.auth_header = optional(&self.header, cx);
            config.auth_prefix =
                (!self.prefix.read(cx).text.is_empty()).then(|| self.prefix.read(cx).text.clone());
            if self.environment {
                let var =
                    optional(&self.variable, cx).ok_or("Enter the environment variable name")?;
                config.api_key_env = Some(var);
            } else {
                let value = optional(&self.key, cx).filter(|s| Some(s) != self.revealed.as_ref());
                replace_key = value.is_some() && value != original;
                if replace_key && value.as_deref().is_some_and(is_reference) {
                    return Err("Enter a key, not a keyring reference".into());
                }
                config.api_key = value.or(original);
                if config.api_key.is_none() {
                    let var = text(&self.variable, cx);
                    return Err(if var.is_empty() {
                        "Paste your API key or choose an environment variable.".into()
                    } else {
                        if !variable_set(&var)
                            && var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                        {
                            format!("{var} is not set. Paste your API key above.")
                        } else {
                            "Paste a key or select Environment variable under Advanced.".into()
                        }
                    });
                }
                if !replace_key && let Some(b) = saved {
                    if b.endpoint_url != config.endpoint_url
                        || b.base_url != config.base_url
                        || b.api_format != config.api_format
                        || b.id.as_ref() != Some(&config.id)
                    {
                        return Err(
                            "Provider destination changed. Re-enter the API key before continuing."
                                .into(),
                        );
                    }
                    config.api_key_env = b.api_key_env.clone();
                }
            }
        }
        Ok(ProviderEdit {
            name,
            config,
            replace_key,
            use_for_translation: self.first,
        })
    }
}
fn variable_set(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && std::env::var(name).is_ok_and(|v| !v.trim().is_empty())
}

impl Editor {
    pub(in crate::views) fn reveal(&mut self, key: String, cx: &mut App) {
        if self.appearance || self.terminal || self.about {
            return;
        }
        if let Some(f) = &mut self.provider
            && !f.environment
            && f.key.read(cx).text.is_empty()
        {
            f.revealed = Some(key.clone());
            f.key.update(cx, |v, cx| {
                v.set_text(key);
                v.set_masked(false);
                cx.notify();
            });
        }
    }
    pub(in crate::views) fn set_models(&mut self, models: Vec<String>) {
        if let Some(p) = &mut self.provider
            && !models.is_empty()
        {
            p.models = models;
        }
    }
}
impl Workspace {
    fn provider_action(&mut self, probe: Option<ProbeKind>, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        let (Some(e), Some(c)) = (&self.editor, &self.session.config) else {
            return;
        };
        let Some(f) = &e.provider else { return };
        match f.draft(&c.file, &e.selected, cx) {
            Ok(d) => self.run(
                match probe {
                    None => Command::Save(
                        c.path.clone(),
                        Box::new(SettingsEdit::Provider(Box::new(d))),
                    ),
                    Some(kind) => Command::Test(Box::new(d.config), kind),
                },
                cx,
            ),
            Err(error) => {
                self.session.error = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn provider_panel(&self, e: &Editor, f: &ProviderForm, cx: &Context<Self>) -> Div {
        let Some(c) = &self.session.config else {
            return div();
        };
        let t = self.theme;
        let idle = self.idle();
        let adding = e.selected == NEW;
        let p = &PRESETS[f.preset];
        let mock = p.id == "mock";
        let caption = |label: &'static str| div().text_xs().text_color(t.muted).child(label);
        let field = |label: &'static str, input: &Entity<Input>| {
            column()
                .flex_none()
                .gap_1()
                .child(caption(label))
                .child(input.clone())
        };
        let mut list = column()
            .w(px(190.))
            .flex_none()
            .border_r_1()
            .border_color(t.line)
            .p_3()
            .gap_1()
            .child(
                div()
                    .p_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Providers"),
            );
        let mut entries = column()
            .id("providers-list")
            .overflow_y_scroll()
            .gap_1()
            .flex_1()
            .min_h_0();
        for (i, name) in e.entries.iter().enumerate() {
            let name = name.clone();
            let model = c.file.backends.get(&name).and_then(|b| b.model.clone());
            entries = entries.child(
                column()
                    .id(("provider", i))
                    .p_2()
                    .gap_1()
                    .flex_none()
                    .rounded(px(t.radius))
                    .when(name == e.selected, |d| d.bg(t.tint).text_color(t.accent))
                    .hover(move |d| d.bg(t.raised))
                    .cursor_pointer()
                    .child(div().truncate().child(if name == NEW {
                        "+ Add provider".into()
                    } else {
                        name.clone()
                    }))
                    .when_some(model, |d, m| {
                        d.child(div().truncate().text_xs().text_color(t.muted).child(m))
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.idle()
                            && let Some(e) = &mut v.editor
                        {
                            v.menu = None;
                            v.session.reset_status();
                            e.selected = name.clone();
                            e.refresh(&v.session, cx);
                            cx.notify();
                        }
                    })),
            );
        }
        list = list.child(entries);
        let stored = c
            .file
            .backends
            .get(&e.selected)
            .and_then(|b| b.api_key.as_deref());
        let keyring = stored.is_some_and(is_reference);
        let missing = !mock
            && if f.environment {
                !variable_set(&text(&f.variable, cx))
            } else {
                stored.is_none() && f.key.read(cx).text.is_empty()
            };
        let mut form = column()
            .id("provider-form")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_6()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if adding { "Add provider" } else { p.title }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if missing { t.warning } else { t.muted })
                            .child(if mock {
                                "Offline"
                            } else if missing {
                                "●  Key missing"
                            } else if f.environment {
                                "Environment"
                            } else if keyring {
                                "System keyring"
                            } else {
                                "API key"
                            }),
                    ),
            );
        if adding {
            form = form
                .child(self.choice(
                    cx,
                    "preset",
                    p.title,
                    PRESETS.iter().map(|p| p.title.into()).collect(),
                    |v, value, cx| {
                        if let (Some(e), Some(c), Some(index)) = (
                            &mut v.editor,
                            &v.session.config,
                            PRESETS.iter().position(|p| p.title == value),
                        ) {
                            e.provider = Some(ProviderForm::new(&c.file, NEW, index, cx));
                            v.session.reset_status();
                        }
                    },
                ))
                .child(field("Save as", &f.name));
        }
        if !mock {
            let visible = !f.key.read(cx).masked();
            if f.environment {
                form = form
                    .child(field("API key environment variable", &f.variable))
                    .child(caption(if variable_set(&text(&f.variable, cx)) {
                        "Available in this session"
                    } else {
                        "Not set · Restart after exporting the variable"
                    }));
            } else {
                let input = f.key.clone();
                let note = if keyring {
                    "Saved in the system keyring. Paste a new key to replace it."
                } else if stored.is_some() {
                    "Stored in TOML. Replacements use the system keyring."
                } else {
                    "Paste a key to save it in your system keyring. To use a variable, open Advanced."
                };
                let eye = tool(t, "reveal-key")
                    .child(icon(
                        if visible { "eye-off" } else { "eye" },
                        if visible { t.accent } else { t.muted },
                    ))
                    .tooltip(move |_, cx| {
                        cx.new(|_| {
                            dock::Hint(
                                t,
                                if visible {
                                    "Hide API key".into()
                                } else {
                                    "Show API key".into()
                                },
                            )
                        })
                        .into()
                    })
                    .on_click(cx.listener(move |v, _, window, cx| {
                        if keyring && input.read(cx).text.is_empty() {
                            if let (Some(e), Some(c)) = (&v.editor, &v.session.config)
                                && let Some(f) = &e.provider
                            {
                                match f.draft(&c.file, &e.selected, cx) {
                                    Ok(d) => v.run(Command::Reveal(Box::new(d.config)), cx),
                                    Err(err) => v.session.error = Some(err),
                                }
                            }
                        } else {
                            input.update(cx, |v, cx| {
                                v.set_masked(!v.masked());
                                v.focus(window, cx);
                                cx.notify();
                            });
                        }
                        cx.notify();
                    }));
                form = form.child(
                    column()
                        .flex_none()
                        .gap_1()
                        .child(caption("API key"))
                        .child(
                            row()
                                .gap_1()
                                .child(div().flex_1().min_w_0().child(f.key.clone()))
                                .child(eye),
                        )
                        .child(caption(note)),
                );
            }
            form = form.child(field("API host", &f.host));
            if !f.endpoint.read(cx).text.is_empty() {
                form = form.child(
                    div()
                        .text_xs()
                        .text_color(t.warning)
                        .child(format!("Generation endpoint · {}", text(&f.endpoint, cx))),
                );
            }
        }
        let mut model = row()
            .items_start()
            .flex_none()
            .gap_2()
            .child(div().flex_1().min_w_0().child(f.model.clone()));
        if !mock && !f.models.is_empty() {
            model = model.child(div().w(px(220.)).child(self.choice(
                cx,
                "model-list",
                "Choose a model…",
                f.models.clone(),
                |v, value, cx| {
                    if let Some(f) = v.editor.as_ref().and_then(|e| e.provider.as_ref()) {
                        f.model.update(cx, |i, cx| {
                            i.set_text(value);
                            cx.notify()
                        });
                    }
                },
            )));
        }
        form = form.child(
            column()
                .flex_none()
                .gap_1()
                .child(caption("Model ID"))
                .child(model),
        );
        if !mock {
            form = form
                .child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            button(t, "test-provider", "Test & fetch models", idle).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.provider_action(Some(ProbeKind::ListModels), cx)
                                }),
                            ),
                        )
                        .child(button(t, "test-model", "Test generation", idle).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.provider_action(Some(ProbeKind::Generate), cx)
                            }),
                        )),
                )
                .child(caption(
                    "Listing models uses no generation tokens. Test generation may incur charges.",
                ))
                .child(
                    tool(t, "advanced-provider")
                        .child(if f.advanced {
                            "▾  Advanced"
                        } else {
                            "▸  Advanced"
                        })
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(f) = v.editor.as_mut().and_then(|e| e.provider.as_mut()) {
                                f.advanced = !f.advanced;
                                v.menu = None;
                                cx.notify();
                            }
                        })),
                );
            if f.advanced {
                form = form
                    .child(caption("Authentication"))
                    .child(self.choice(
                        cx,
                        "credential-mode",
                        if f.environment {
                            "Environment variable"
                        } else {
                            "API key"
                        },
                        vec!["API key".into(), "Environment variable".into()],
                        |v, value, cx| {
                            if let Some(f) = v.editor.as_mut().and_then(|e| e.provider.as_mut()) {
                                f.environment = value == "Environment variable";
                                f.key.update(cx, |i, cx| {
                                    i.set_masked(true);
                                    cx.notify()
                                });
                                v.session.reset_status();
                            }
                        },
                    ))
                    .child(caption(
                        "Saving in variable mode removes the key from this configuration.",
                    ))
                    .child(field("Provider ID", &f.id))
                    .child(caption("API format"))
                    .child(
                        self.choice(
                            cx,
                            "protocol",
                            &f.protocol,
                            [
                                "openai_chat",
                                "openai_responses",
                                "anthropic_messages",
                                "gemini_generate_content",
                            ]
                            .into_iter()
                            .map(str::to_owned)
                            .collect(),
                            |v, value, _| {
                                if let Some(f) = v.editor.as_mut().and_then(|e| e.provider.as_mut())
                                {
                                    f.protocol = value;
                                }
                            },
                        ),
                    )
                    .child(field("Generation endpoint override", &f.endpoint))
                    .child(field("Authentication header", &f.header))
                    .child(field("Header prefix (include trailing space)", &f.prefix))
                    .child(field("Timeout in seconds", &f.timeout));
            }
        }
        let status = self
            .session
            .error
            .as_ref()
            .or(self.session.message.as_ref())
            .cloned()
            .unwrap_or_else(|| {
                if !idle {
                    "Working…".into()
                } else if f.first {
                    "Used for translation by default".into()
                } else {
                    String::new()
                }
            });
        row().flex_1().min_w_0().items_stretch().child(list).child(
            column()
                .flex_1()
                .min_w_0()
                .max_w(px(765.))
                .child(form)
                .child(
                    row()
                        .flex_none()
                        .gap_3()
                        .p_4()
                        .border_t_1()
                        .border_color(t.line)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .text_color(if self.session.error.is_some() {
                                    t.danger
                                } else {
                                    t.muted
                                })
                                .child(status),
                        )
                        .child(
                            primary(t, "save-provider", "Save provider", idle)
                                .on_click(cx.listener(|v, _, _, cx| v.provider_action(None, cx))),
                        ),
                ),
        )
    }
}
