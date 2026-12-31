use super::layout as sl;
use super::*;
use std::collections::HashSet;
use subbake_app::configuration::ProbeKind;
use subbake_app::configuration::{
    ApiFormat, BackendConfig, ProviderEdit, default_api_key_env, is_reference,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PresetGroup {
    Official,
    Aggregator,
    Local,
    Other,
}

impl PresetGroup {
    const ALL: [Self; 4] = [Self::Official, Self::Aggregator, Self::Local, Self::Other];

    fn label(self) -> &'static str {
        match self {
            Self::Official => "Official",
            Self::Aggregator => "Aggregator",
            Self::Local => "Local",
            Self::Other => "Other",
        }
    }

    fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.label() == label)
    }
}

struct Preset {
    group: PresetGroup,
    title: &'static str,
    id: &'static str,
    host: &'static str,
    format: ApiFormat,
    env: &'static str,
    no_auth: bool,
    models: &'static [&'static str],
    note: &'static str,
}

const PRESETS: &[Preset] = &[
    Preset {
        group: PresetGroup::Official,
        title: "DeepSeek",
        id: "deepseek",
        host: "https://api.deepseek.com",
        format: ApiFormat::OpenaiChat,
        env: "DEEPSEEK_API_KEY",
        no_auth: false,
        models: &["deepseek-flash", "deepseek-v4-pro"],
        note: "OpenAI-compatible base URL without a trailing path. SubBake appends /chat/completions.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "OpenAI",
        id: "openai",
        host: "https://api.openai.com/v1",
        format: ApiFormat::OpenaiChat,
        env: "OPENAI_API_KEY",
        no_auth: false,
        models: &["gpt-4.1-mini", "gpt-4.1", "gpt-5.4"],
        note: "Use Fetch models to discover additional models available to your key.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "Anthropic",
        id: "anthropic",
        host: "https://api.anthropic.com/v1",
        format: ApiFormat::AnthropicMessages,
        env: "ANTHROPIC_API_KEY",
        no_auth: false,
        models: &["claude-sonnet-4-6", "claude-opus-4-6", "claude-haiku-4-5"],
        note: "Anthropic Messages base URL. SubBake appends /messages.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "Google Gemini",
        id: "gemini",
        host: "https://generativelanguage.googleapis.com/v1beta",
        format: ApiFormat::GeminiGenerateContent,
        env: "GEMINI_API_KEY",
        no_auth: false,
        models: &[
            "gemini-2.5-flash",
            "gemini-2.5-pro",
            "gemini-3-flash-preview",
        ],
        note: "Gemini base URL including /v1beta. Enter a key and Fetch models if needed.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "Moonshot Kimi (China)",
        id: "moonshot-cn",
        host: "https://api.moonshot.cn/v1",
        format: ApiFormat::OpenaiChat,
        env: "MOONSHOT_API_KEY",
        no_auth: false,
        models: &["kimi-k3.1-pro", "kimi-k3.2-flash"],
        note: "China endpoint. Fetch models after entering a key to confirm available IDs.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "Moonshot Kimi (Global)",
        id: "moonshot",
        host: "https://api.moonshot.ai/v1",
        format: ApiFormat::OpenaiChat,
        env: "MOONSHOT_API_KEY",
        no_auth: false,
        models: &["kimi-k3.1-pro", "kimi-k3.2-flash"],
        note: "Global endpoint. Fetch models after entering a key to confirm available IDs.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "Qwen / DashScope (China)",
        id: "dashscope",
        host: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        format: ApiFormat::OpenaiChat,
        env: "DASHSCOPE_API_KEY",
        no_auth: false,
        models: &["qwen-plus", "qwen-max", "qwen-flash"],
        note: "DashScope OpenAI-compatible China endpoint.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "Qwen / DashScope (Intl)",
        id: "dashscope-intl",
        host: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        format: ApiFormat::OpenaiChat,
        env: "DASHSCOPE_API_KEY",
        no_auth: false,
        models: &["qwen-plus", "qwen-flash", "qwen3.5-plus"],
        note: "DashScope OpenAI-compatible international endpoint.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "Zhipu GLM (China)",
        id: "zhipu",
        host: "https://open.bigmodel.cn/api/paas/v4",
        format: ApiFormat::OpenaiChat,
        env: "ZHIPU_API_KEY",
        no_auth: false,
        models: &["glm-4.5-flash", "glm-4.7", "glm-5"],
        note: "Zhipu OpenAI-compatible China endpoint.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "Z.AI / GLM (Intl)",
        id: "zai",
        host: "https://api.z.ai/api/paas/v4",
        format: ApiFormat::OpenaiChat,
        env: "ZHIPU_API_KEY",
        no_auth: false,
        models: &["glm-4.5-flash", "glm-4.7-flash"],
        note: "Z.AI OpenAI-compatible international endpoint.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "Mistral AI",
        id: "mistral",
        host: "https://api.mistral.ai/v1",
        format: ApiFormat::OpenaiChat,
        env: "MISTRAL_API_KEY",
        no_auth: false,
        models: &[
            "mistral-small-latest",
            "mistral-medium-latest",
            "mistral-large-latest",
        ],
        note: "Use Fetch models to check which model aliases your account can call.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "xAI Grok",
        id: "xai",
        host: "https://api.x.ai/v1",
        format: ApiFormat::OpenaiChat,
        env: "XAI_API_KEY",
        no_auth: false,
        models: &["grok-4.5", "grok-4.7"],
        note: "Use Fetch models to confirm model IDs enabled for your account.",
    },
    Preset {
        group: PresetGroup::Official,
        title: "MiniMax",
        id: "minimax",
        host: "https://api.minimax.io/anthropic/v1",
        format: ApiFormat::AnthropicMessages,
        env: "MINIMAX_API_KEY",
        no_auth: false,
        models: &[],
        note: "Anthropic Messages endpoint. Use Fetch models to discover exact model IDs.",
    },
    Preset {
        group: PresetGroup::Aggregator,
        title: "OpenRouter",
        id: "openrouter",
        host: "https://openrouter.ai/api/v1",
        format: ApiFormat::OpenaiChat,
        env: "OPENROUTER_API_KEY",
        no_auth: false,
        models: &[],
        note: "Fetch models to browse the hundreds of models available through OpenRouter.",
    },
    Preset {
        group: PresetGroup::Aggregator,
        title: "SiliconFlow (China)",
        id: "siliconflow-cn",
        host: "https://api.siliconflow.cn/v1",
        format: ApiFormat::OpenaiChat,
        env: "SILICONFLOW_API_KEY",
        no_auth: false,
        models: &[],
        note: "Fetch models after adding your key; model IDs use vendor/model format.",
    },
    Preset {
        group: PresetGroup::Aggregator,
        title: "SiliconFlow (Intl)",
        id: "siliconflow",
        host: "https://api.siliconflow.com/v1",
        format: ApiFormat::OpenaiChat,
        env: "SILICONFLOW_API_KEY",
        no_auth: false,
        models: &[],
        note: "Fetch models after adding your key; model IDs use vendor/model format.",
    },
    Preset {
        group: PresetGroup::Aggregator,
        title: "Groq",
        id: "groq",
        host: "https://api.groq.com/openai/v1",
        format: ApiFormat::OpenaiChat,
        env: "GROQ_API_KEY",
        no_auth: false,
        models: &["openai/gpt-oss-120b", "openai/gpt-oss-20b"],
        note: "Fetch models for the current Groq model catalog.",
    },
    Preset {
        group: PresetGroup::Aggregator,
        title: "Together AI",
        id: "together",
        host: "https://api.together.xyz/v1",
        format: ApiFormat::OpenaiChat,
        env: "TOGETHER_API_KEY",
        no_auth: false,
        models: &[],
        note: "Fetch models after adding your key to pick a hosted model.",
    },
    Preset {
        group: PresetGroup::Aggregator,
        title: "Fireworks AI",
        id: "fireworks",
        host: "https://api.fireworks.ai/inference/v1",
        format: ApiFormat::OpenaiChat,
        env: "FIREWORKS_API_KEY",
        no_auth: false,
        models: &[],
        note: "Fetch models after adding your key to pick a deployed model.",
    },
    Preset {
        group: PresetGroup::Local,
        title: "Ollama (local)",
        id: "ollama",
        host: "http://127.0.0.1:11434/v1",
        format: ApiFormat::OpenaiChat,
        env: "",
        no_auth: true,
        models: &[],
        note: "Local Ollama. Fetch models after running ollama pull.",
    },
    Preset {
        group: PresetGroup::Local,
        title: "LM Studio (local)",
        id: "lmstudio",
        host: "http://127.0.0.1:1234/v1",
        format: ApiFormat::OpenaiChat,
        env: "",
        no_auth: true,
        models: &[],
        note: "Local LM Studio server. Load a model in LM Studio, then Fetch models.",
    },
    Preset {
        group: PresetGroup::Local,
        title: "llama.cpp / vLLM (local)",
        id: "llamacpp",
        host: "http://127.0.0.1:8080/v1",
        format: ApiFormat::OpenaiChat,
        env: "",
        no_auth: true,
        models: &[],
        note: "Local OpenAI-compatible server. Fetch models after starting llama.cpp or vLLM.",
    },
    Preset {
        group: PresetGroup::Other,
        title: "Mock",
        id: "mock",
        host: "",
        format: ApiFormat::OpenaiChat,
        env: "",
        no_auth: true,
        models: &["mock"],
        note: "Offline mock backend for testing SubBake without network calls.",
    },
    Preset {
        group: PresetGroup::Other,
        title: "Custom OpenAI-compatible",
        id: "custom-openai",
        host: "",
        format: ApiFormat::OpenaiChat,
        env: "",
        no_auth: false,
        models: &[],
        note: "Enter your gateway base URL, including /v1 when required. Choose No authentication for open gateways.",
    },
    Preset {
        group: PresetGroup::Other,
        title: "Custom Anthropic-compatible",
        id: "custom-anthropic",
        host: "",
        format: ApiFormat::AnthropicMessages,
        env: "",
        no_auth: false,
        models: &[],
        note: "Enter an Anthropic-compatible base URL including /v1. SubBake appends /messages.",
    },
];

fn custom_openai_index() -> usize {
    PRESETS
        .iter()
        .position(|p| p.id == "custom-openai")
        .unwrap_or(0)
}

fn custom_anthropic_index() -> usize {
    PRESETS
        .iter()
        .position(|p| p.id == "custom-anthropic")
        .unwrap_or_else(custom_openai_index)
}

fn mock_index() -> usize {
    PRESETS.iter().position(|p| p.id == "mock").unwrap_or(0)
}

fn infer_preset_index(host: Option<&str>, id: Option<&str>, format: Option<ApiFormat>) -> usize {
    if id == Some("mock") {
        return mock_index();
    }
    if let Some(host) = host.filter(|h| !h.trim().is_empty())
        && let Some((index, _)) = PRESETS
            .iter()
            .enumerate()
            .find(|(_, p)| !p.host.is_empty() && (p.host == host || host.starts_with(p.host)))
    {
        return index;
    }
    if format == Some(ApiFormat::AnthropicMessages) {
        custom_anthropic_index()
    } else {
        custom_openai_index()
    }
}

fn slug_part(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        let next = if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-') {
            ch
        } else {
            '-'
        };
        if next != '-' || !out.ends_with('-') {
            out.push(next);
        }
    }
    let trimmed = out.trim_matches('-');
    trimmed
        .chars()
        .take(max_chars)
        .collect::<String>()
        .trim_matches('-')
        .to_ascii_lowercase()
}

fn unique_new_name(file: &ConfigFile, base: &str, force_suffix: bool) -> String {
    let base = slug_part(base, 32).trim().to_owned();
    let base = if base.is_empty() {
        "provider".into()
    } else {
        base
    };
    if !force_suffix && !file.backends.contains_key(&base) {
        return base;
    }
    let mut index = 2;
    loop {
        let candidate = format!("{base}-{index}");
        if !file.backends.contains_key(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

fn batch_names(base: &str, models: &[String], existing: &HashSet<String>) -> Vec<String> {
    let mut base = slug_part(base, 24);
    if base.is_empty() {
        base = "model".into();
    }
    let mut used = existing.clone();
    let mut names = Vec::with_capacity(models.len());
    for model in models {
        let short = model
            .rsplit_once('/')
            .map(|(_, tail)| tail)
            .filter(|s| !s.is_empty())
            .unwrap_or(model.as_str());
        let mut slug = slug_part(short, 36);
        if slug.is_empty() {
            slug = "model".into();
        }
        let stem = format!("{base}-{slug}");
        let mut candidate = stem.clone();
        let mut index = 2;
        while used.contains(&candidate) {
            candidate = format!("{stem}-{index}");
            index += 1;
        }
        used.insert(candidate.clone());
        names.push(candidate);
    }
    names
}

fn is_noise_model(model: &str) -> bool {
    let lower = model.to_ascii_lowercase();
    [
        "embed",
        "rerank",
        "tts",
        "whisper",
        "moderation",
        "dall-e",
        "image",
    ]
    .iter()
    .any(|keyword| lower.contains(keyword))
}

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
    model_filter: Entity<Input>,
    filter_sub: gpui::Subscription,
    protocol: String,
    preset: usize,
    advanced: bool,
    environment: bool,
    no_auth: bool,
    models: Vec<String>,
    selected_models: Vec<String>,
    clone_key_from: Option<String>,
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
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

impl ProviderForm {
    pub(super) fn new(file: &ConfigFile, selected: &str, preset: usize, cx: &mut App) -> Self {
        let saved = file.backends.get(selected);
        let preset = saved.map_or(preset.min(PRESETS.len() - 1), |b| {
            infer_preset_index(b.base_url.as_deref(), b.id.as_deref(), b.api_format)
        });
        let p = &PRESETS[preset];
        let name = if selected == NEW {
            unique_new_name(file, p.id, false)
        } else {
            selected.to_owned()
        };
        let b = saved.cloned().unwrap_or_default();
        let no_auth = saved.map_or(p.no_auth, |b| b.no_auth.unwrap_or(false));
        let key_value = b
            .api_key
            .as_ref()
            .filter(|s| !is_reference(s))
            .cloned()
            .unwrap_or_default();
        let key = Input::new(key_value, cx);
        let stored_ref = b.api_key.as_deref().is_some_and(is_reference);
        key.update(cx, |v, _| {
            v.stored_secret = stored_ref;
            v.set_masked(true);
        });
        let variable = b.api_key_env.clone().unwrap_or_else(|| {
            if !p.env.is_empty() {
                p.env.into()
            } else {
                default_api_key_env(p.id).unwrap_or_default().into()
            }
        });
        let environment = !no_auth
            && saved.is_some()
            && b.api_key.is_none()
            && (b.api_key_env.is_some() || variable_set(&variable));
        let protocol = b.api_format.unwrap_or(p.format).as_str().to_owned();
        let host = b.base_url.unwrap_or_else(|| {
            if saved.is_some() {
                String::new()
            } else {
                p.host.into()
            }
        });
        let saved_model = b.model.clone().filter(|m| !m.is_empty());
        let mut models: Vec<String> = p.models.iter().map(|s| s.to_string()).collect();
        if let Some(m) = &saved_model
            && !models.contains(m)
        {
            models.insert(0, m.clone());
        }
        let endpoint_text = b.endpoint_url.clone().unwrap_or_default();
        let header_text = b.auth_header.clone().unwrap_or_default();
        let prefix_text = b.auth_prefix.clone().unwrap_or_default();
        let format_differs = b.api_format.is_some_and(|f| f != p.format);
        let advanced = if saved.is_some() {
            p.id.starts_with("custom-")
                || !endpoint_text.trim().is_empty()
                || !header_text.trim().is_empty()
                || !prefix_text.is_empty()
                || format_differs
        } else {
            p.id.starts_with("custom-")
        };
        let model_filter = Input::new(String::new(), cx);
        let filter_sub = cx.observe(&model_filter, |_, cx| cx.refresh_windows());
        let selected_models = saved_model.into_iter().collect();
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
            endpoint: Input::new(endpoint_text, cx),
            header: Input::new(header_text, cx),
            prefix: Input::new(prefix_text, cx),
            timeout: Input::new(b.timeout_seconds.unwrap_or(120.).to_string(), cx),
            model_filter,
            filter_sub,
            protocol,
            preset,
            advanced,
            environment,
            no_auth,
            models,
            selected_models,
            clone_key_from: None,
            first: file.default_profile.is_none()
                && file.defaults.translator.is_none()
                && file.defaults.backend.id.is_none()
                && file.backends.is_empty(),
        }
    }

    fn clone_for_new_model(&self, file: &ConfigFile, source_name: &str, cx: &mut App) -> Self {
        let base = slug_part(source_name, 32);
        let name = unique_new_name(file, if base.is_empty() { "provider" } else { &base }, true);
        let key_text = if self
            .revealed
            .as_ref()
            .is_some_and(|r| self.key.read(cx).text.as_str() == r.as_str())
        {
            String::new()
        } else {
            self.key.read(cx).text.clone()
        };
        let source_key_ref = file
            .backends
            .get(source_name)
            .and_then(|b| b.api_key.as_deref())
            .is_some_and(is_reference);
        let key = Input::new(key_text, cx);
        key.update(cx, |v, _| {
            v.stored_secret = source_key_ref;
            v.set_masked(true);
        });
        let model_filter = Input::new(String::new(), cx);
        let filter_sub = cx.observe(&model_filter, |_, cx| cx.refresh_windows());
        Self {
            name: Input::new(name, cx),
            id: Input::new(self.id.read(cx).text.clone(), cx),
            model: Input::new(self.model.read(cx).text.clone(), cx),
            host: Input::new(self.host.read(cx).text.clone(), cx),
            key,
            variable: Input::new(self.variable.read(cx).text.clone(), cx),
            endpoint: Input::new(self.endpoint.read(cx).text.clone(), cx),
            header: Input::new(self.header.read(cx).text.clone(), cx),
            prefix: Input::new(self.prefix.read(cx).text.clone(), cx),
            timeout: Input::new(self.timeout.read(cx).text.clone(), cx),
            model_filter,
            filter_sub,
            protocol: self.protocol.clone(),
            preset: self.preset,
            advanced: self.advanced,
            environment: self.environment,
            no_auth: self.no_auth,
            models: self.models.clone(),
            selected_models: self.selected_models.clone(),
            clone_key_from: Some(source_name.to_owned()),
            first: self.first,
            revealed: None,
        }
    }

    fn draft(&self, file: &ConfigFile, selected: &str, cx: &App) -> Result<ProviderEdit, String> {
        let edit = self.draft_for(file, selected, text(&self.model, cx), true, cx)?;
        if selected == NEW && file.backends.contains_key(&edit.name) {
            return Err("Choose a unique name.".into());
        }
        Ok(edit)
    }

    fn draft_for(
        &self,
        file: &ConfigFile,
        selected: &str,
        model: String,
        require_model: bool,
        cx: &App,
    ) -> Result<ProviderEdit, String> {
        let name = text(&self.name, cx);
        if !valid_name(&name) {
            return Err("Use letters, numbers, - or _ for the saved name.".into());
        }
        if require_model && model.trim().is_empty() {
            return Err("Enter a Model ID (or Fetch models and choose from the list).".into());
        }
        let source_name = self.clone_key_from.as_deref().unwrap_or(selected);
        let source = file.backends.get(source_name);
        let original = source.and_then(|s| s.api_key.clone());
        let mut config = BackendConfig::new(text(&self.id, cx), model);
        let mut replace_key = false;
        if config.id.trim().is_empty() {
            return Err("Enter a vendor identifier in Advanced.".into());
        }
        if config.id != "mock" {
            config.api_format =
                Some(ApiFormat::parse(&self.protocol).map_err(|_| "Select an API format")?);
            config.base_url = optional(&self.host, cx);
            config.endpoint_url = optional(&self.endpoint, cx);
            if config.base_url.is_none() && config.endpoint_url.is_none() {
                return Err("Enter an API Base URL or an endpoint override.".into());
            }
            let timeout: f64 = text(&self.timeout, cx)
                .parse()
                .map_err(|_| "Enter a timeout in seconds between 1 and 86400.")?;
            if !timeout.is_finite() || !(1.0..=86400.).contains(&timeout) {
                return Err("Timeout must be between 1 and 86400 seconds.".into());
            }
            config.timeout_seconds = timeout;
            config.auth_header = optional(&self.header, cx);
            config.auth_prefix =
                (!self.prefix.read(cx).text.is_empty()).then(|| self.prefix.read(cx).text.clone());
            if self.no_auth {
                config.no_auth = true;
                config.api_key = None;
                config.api_key_env = None;
            } else if self.environment {
                let var =
                    optional(&self.variable, cx).ok_or("Enter the environment variable name")?;
                if var.starts_with(|c: char| c.is_ascii_digit())
                    || !var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    return Err("Enter a valid environment variable name, not the API key.".into());
                }
                config.no_auth = false;
                config.api_key = None;
                config.api_key_env = Some(var);
            } else {
                let value = optional(&self.key, cx).filter(|s| Some(s) != self.revealed.as_ref());
                replace_key = value.is_some() && value != original;
                if replace_key && value.as_deref().is_some_and(is_reference) {
                    return Err("Enter a key, not a keyring reference.".into());
                }
                config.no_auth = false;
                config.api_key = value.or_else(|| original.clone());
                if config.api_key.is_none() {
                    let var = text(&self.variable, cx);
                    return Err(if var.is_empty() {
                        "Paste an API key, choose Environment variable, or choose No authentication.".into()
                    } else {
                        "Paste an API key or switch Credentials to Environment variable.".into()
                    });
                }
                if !replace_key && let Some(b) = source {
                    if b.endpoint_url != config.endpoint_url
                        || b.base_url != config.base_url
                        || b.api_format
                            .is_some_and(|format| Some(format) != config.api_format)
                    {
                        return Err(
                            "Provider destination changed. Re-enter the API key before continuing."
                                .into(),
                        );
                    }
                    config.api_key_env = b.api_key_env.clone();
                }
            }
            if require_model {
                config.validate().map_err(|e| e.to_string())?;
            }
        } else {
            config.no_auth = source.and_then(|b| b.no_auth).unwrap_or(false);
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
            && !f.no_auth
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
        let drafted = if probe == Some(ProbeKind::ListModels) {
            f.draft_for(&c.file, &e.selected, String::new(), false, cx)
        } else {
            f.draft(&c.file, &e.selected, cx)
        };
        match drafted {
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
        let _ = &f.filter_sub;
        let Some(c) = &self.session.config else {
            return div();
        };
        let t = self.theme;
        let idle = self.idle();
        let adding = e.selected == NEW;
        let p = &PRESETS[f.preset];
        let mock = p.id == "mock" || f.id.read(cx).text.trim() == "mock";
        let caption = |label: &str| div().text_xs().text_color(t.muted).child(label.to_owned());
        let field = |label: &str, input: &Entity<Input>, hint: Option<&str>| {
            let mut col = column()
                .w_full()
                .flex_none()
                .py_2()
                .gap_1()
                .child(caption(label))
                .child(input.clone());
            if let Some(hint) = hint {
                col = col.child(caption(hint));
            }
            col
        };

        let mut list = column()
            .w(px(200.))
            .h_full()
            .flex_none()
            .bg(t.bg)
            .border_r_1()
            .border_color(t.line)
            .py_3()
            .px_2()
            .gap_1()
            .child(
                row()
                    .justify_between()
                    .px_2()
                    .pb_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Backends"),
                    )
                    .child(
                        button(t, "add-provider", "+ Add", idle)
                            .h(px(28.))
                            .px_2()
                            .text_xs()
                            .on_click(cx.listener(|v, _, _, cx| {
                                if v.idle()
                                    && let Some(e) = &mut v.editor
                                {
                                    v.menu = None;
                                    v.session.reset_status();
                                    e.selected = NEW.into();
                                    e.refresh(&v.session, cx);
                                    cx.notify();
                                }
                            })),
                    ),
            );
        let mut entries = column()
            .id("providers-list")
            .overflow_y_scroll()
            .gap_1()
            .flex_1()
            .min_h_0();
        for (i, name) in e.entries.iter().enumerate() {
            if name == NEW {
                continue;
            }
            let name = name.clone();
            let backend = c.file.backends.get(&name);
            let model = backend.and_then(|b| b.model.clone());
            let key_missing = backend.is_some_and(|b| {
                !b.no_auth.unwrap_or(false)
                    && b.id.as_deref() != Some("mock")
                    && b.api_key.is_none()
                    && b.api_key_env.is_none()
            });
            entries = entries.child(
                column()
                    .id(("provider", i))
                    .px_2()
                    .py_2()
                    .gap_1()
                    .flex_none()
                    .rounded(px(t.radius))
                    .when(name == e.selected, |d| d.bg(t.tint).text_color(t.accent))
                    .when(name != e.selected, |d| d.hover(move |d| d.bg(t.raised)))
                    .cursor_pointer()
                    .child(div().truncate().text_sm().child(name.clone()))
                    .when_some(model, |d, m| {
                        d.child(div().truncate().text_xs().text_color(t.muted).child(m))
                    })
                    .when(key_missing, |d| {
                        d.child(div().text_xs().text_color(t.warning).child("Key missing"))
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

        let source_name = f.clone_key_from.as_deref().unwrap_or(&e.selected);
        let stored = c
            .file
            .backends
            .get(source_name)
            .and_then(|b| b.api_key.as_deref());
        let keyring = stored.is_some_and(is_reference);

        let title = if adding {
            "Add provider".to_owned()
        } else {
            let name = text(&f.name, cx);
            if name.is_empty() {
                e.selected.clone()
            } else {
                name
            }
        };
        let (status_label, status_color) = if mock {
            ("Offline", t.muted)
        } else if f.no_auth {
            ("No authentication", t.muted)
        } else if f.environment {
            if variable_set(&text(&f.variable, cx)) {
                ("Environment key", t.muted)
            } else {
                ("Key missing", t.warning)
            }
        } else if stored.is_none() && f.key.read(cx).text.is_empty() {
            ("Key missing", t.warning)
        } else if keyring {
            ("System keyring", t.muted)
        } else {
            ("API key", t.muted)
        };

        let mut connection_rows = Vec::new();
        if mock {
            connection_rows.push(
                column()
                    .py_2()
                    .child(div().text_sm().text_color(t.muted).child(p.note)),
            );
        } else {
            let mode = if f.no_auth {
                "No authentication"
            } else if f.environment {
                "Environment variable"
            } else {
                "API key"
            };
            connection_rows.push(sl::row_shell(
                t,
                "Credentials",
                Some("Choose API key, an environment variable, or an open endpoint without authentication."),
                div().w(px(240.)).child(self.choice(
                    cx,
                    "credential-mode",
                    mode,
                    vec![
                        "API key".into(),
                        "Environment variable".into(),
                        "No authentication".into(),
                    ],
                    |v, value, cx| {
                        if let Some(f) = v.editor.as_mut().and_then(|e| e.provider.as_mut()) {
                            f.no_auth = value == "No authentication";
                            f.environment = value == "Environment variable";
                            f.key.update(cx, |i, cx| {
                                i.set_masked(true);
                                cx.notify();
                            });
                            v.session.reset_status();
                            v.menu = None;
                            cx.notify();
                        }
                    },
                )),
            ));
            if f.no_auth {
                connection_rows.push(
                    div()
                        .py_2()
                        .text_xs()
                        .text_color(t.muted)
                        .child("No API key is required. You can still add a custom auth header in Advanced if your proxy needs one."),
                );
            } else if f.environment {
                connection_rows.push(field(
                    "API key environment variable",
                    &f.variable,
                    Some(if variable_set(&text(&f.variable, cx)) {
                        "Set in this session"
                    } else {
                        "Not set in this environment yet"
                    }),
                ));
                connection_rows.push(div().pb_2().text_xs().text_color(t.muted).child(
                    "Saving in variable mode removes the stored key from this configuration.",
                ));
            } else {
                let visible = !f.key.read(cx).masked();
                let note = if keyring {
                    "Saved in the system keyring. Paste a new key to replace it."
                } else if stored.is_some() {
                    "Stored in TOML. Replacements use the system keyring."
                } else {
                    "Paste a key to save it in your system keyring. Prefix is handled in Advanced if needed."
                };
                let input = f.key.clone();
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
                                    Err(err) => {
                                        v.session.error = Some(err);
                                        cx.notify();
                                    }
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
                connection_rows.push(
                    column()
                        .w_full()
                        .flex_none()
                        .py_2()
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
            connection_rows.push(field(
                "API Base URL",
                &f.host,
                Some("Include /v1 for OpenAI-compatible endpoints; SubBake appends /chat/completions."),
            ));
            let endpoint = text(&f.endpoint, cx);
            if !endpoint.is_empty() {
                connection_rows.push(
                    div()
                        .pb_2()
                        .text_xs()
                        .text_color(t.muted)
                        .child(format!("Endpoint override: {endpoint}")),
                );
            }
        }
        let connection_group = sl::group(
            t,
            "Connection",
            Some("Endpoint and authentication used by this backend entry."),
            connection_rows,
        );

        let model_input = text(&f.model, cx);
        let mut model_id_row = row()
            .flex_none()
            .justify_between()
            .gap_3()
            .py_1()
            .child(caption("Model ID"));
        if !mock {
            model_id_row = model_id_row.child(
                row()
                    .gap_2()
                    .child(
                        button(t, "test-provider", "Fetch models", idle).on_click(cx.listener(
                            |v, _, _, cx| v.provider_action(Some(ProbeKind::ListModels), cx),
                        )),
                    )
                    .child(button(t, "test-model", "Test generation", idle).on_click(
                        cx.listener(|v, _, _, cx| v.provider_action(Some(ProbeKind::Generate), cx)),
                    )),
            );
        }
        let add_model_enabled = idle && !model_input.is_empty();
        let model_rows = vec![
            model_id_row,
            row()
                .gap_2()
                .flex_none()
                .py_1()
                .child(div().flex_1().min_w_0().child(f.model.clone()))
                .child(
                    button(
                        t,
                        "add-model-to-selected",
                        "Add to list",
                        add_model_enabled,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        if !v.idle() {
                            return;
                        }
                        if let Some(f) = v.editor.as_mut().and_then(|e| e.provider.as_mut()) {
                            let model = text(&f.model, cx);
                            if model.is_empty() {
                                return;
                            }
                            if !f.selected_models.contains(&model) {
                                f.selected_models.push(model.clone());
                            }
                            if !f.models.contains(&model) {
                                f.models.push(model);
                            }
                            cx.notify();
                        }
                    })),
                ),
            div()
                .text_xs()
                .text_color(t.muted)
                .child("Fetching models uses no tokens. Test generation sends a small request and may incur charges."),
        ];

        let filter_text = f.model_filter.read(cx).text.to_ascii_lowercase();
        let tokens: Vec<&str> = filter_text.split_whitespace().collect();
        let matches: Vec<String> = f
            .models
            .iter()
            .filter(|m| {
                let lower = m.to_ascii_lowercase();
                let selected = f.selected_models.contains(m);
                (selected || !is_noise_model(m)) && tokens.iter().all(|token| lower.contains(token))
            })
            .cloned()
            .collect();
        let total_matches = matches.len();
        let mut candidate_list = column()
            .id("model-candidates")
            .max_h(px(240.))
            .overflow_y_scroll()
            .w_full();
        if matches.is_empty() {
            candidate_list = candidate_list.child(
                div()
                    .p_3()
                    .text_xs()
                    .text_color(t.muted)
                    .child(if f.models.is_empty() {
                        "No models listed yet. Use Fetch models or type a Model ID above and choose Add to list."
                    } else {
                        "No models match this filter. Type a Model ID above and choose Add to list."
                    }),
            );
        }
        for (idx, model) in matches.into_iter().take(50).enumerate() {
            let selected = f.selected_models.contains(&model);
            let model_for_click = model.clone();
            let mut check_box = div()
                .size(px(13.))
                .flex_none()
                .border_1()
                .border_color(if selected { t.accent } else { t.line })
                .rounded(px(2.))
                .flex()
                .items_center()
                .justify_center();
            if selected {
                check_box = check_box.child(icon("check", t.accent).size(px(11.)));
            }
            candidate_list = candidate_list.child(
                row()
                    .id(("candidate", idx))
                    .h(px(30.))
                    .px_2()
                    .gap_2()
                    .flex_none()
                    .cursor_pointer()
                    .when(selected, |r| r.bg(t.tint).text_color(t.text))
                    .hover(move |r| r.bg(t.raised))
                    .child(check_box)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .child(model_for_click.clone()),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(f) = v.editor.as_mut().and_then(|e| e.provider.as_mut()) {
                            if let Some(pos) =
                                f.selected_models.iter().position(|m| m == &model_for_click)
                            {
                                f.selected_models.remove(pos);
                            } else {
                                f.selected_models.push(model_for_click.clone());
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        let mut browser = column()
            .w_full()
            .flex_none()
            .my_2()
            .border_1()
            .border_color(t.line)
            .rounded(px(t.radius))
            .child(
                div()
                    .px_2()
                    .pt_2()
                    .pb_1()
                    .text_xs()
                    .text_color(t.muted)
                    .child("Filter models"),
            )
            .child(
                div()
                    .px_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(t.line)
                    .child(f.model_filter.clone()),
            )
            .child(candidate_list);
        if total_matches > 50 {
            browser = browser.child(div().px_2().py_1().text_xs().text_color(t.muted).child(
                format!("Showing 50 of {total_matches} matches. Type to narrow the list."),
            ));
        }

        let mut model_section_rows = model_rows;
        model_section_rows.push(browser);
        model_section_rows.push(
            row()
                .justify_between()
                .flex_none()
                .pt_1()
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted)
                        .child(format!("{} selected", f.selected_models.len())),
                )
                .child(
                    button(
                        t,
                        "save-selected-models",
                        "Save selected models",
                        !f.selected_models.is_empty() && idle && !mock,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        if !v.idle() {
                            return;
                        }
                        let built: Result<(std::path::PathBuf, Vec<ProviderEdit>), String> =
                            (|| {
                                let (Some(e), Some(c)) = (&v.editor, &v.session.config) else {
                                    return Err("Configuration is not loaded.".into());
                                };
                                let Some(f) = &e.provider else {
                                    return Err("Provider form is not open.".into());
                                };
                                let models = f.selected_models.clone();
                                let Some(first_model) = models.first().cloned() else {
                                    return Err("Select at least one model to save.".into());
                                };
                                let base = if e.selected == NEW {
                                    text(&f.name, cx)
                                } else {
                                    text(&f.id, cx)
                                };
                                let existing: HashSet<String> =
                                    c.file.backends.keys().cloned().collect();
                                let names = batch_names(&base, &models, &existing);
                                let connection =
                                    f.draft_for(&c.file, &e.selected, first_model, true, cx)?;
                                let mut edits = Vec::with_capacity(models.len());
                                for (index, (model, name)) in
                                    models.into_iter().zip(names).enumerate()
                                {
                                    let mut config = connection.config.clone();
                                    config.model = model;
                                    edits.push(ProviderEdit {
                                        name,
                                        config,
                                        replace_key: connection.replace_key,
                                        use_for_translation: index == 0 && f.first,
                                    });
                                }
                                Ok((c.path.clone(), edits))
                            })();
                        match built {
                            Ok((path, edits)) if !edits.is_empty() => {
                                if let Some(e) = &mut v.editor {
                                    e.selected = edits[0].name.clone();
                                }
                                v.run(
                                    Command::Save(path, Box::new(SettingsEdit::Providers(edits))),
                                    cx,
                                );
                            }
                            Ok(_) => {}
                            Err(error) => {
                                v.session.error = Some(error);
                                cx.notify();
                            }
                        }
                    })),
                ),
        );
        let model_group = sl::group(
            t,
            "Model",
            Some(
                "Each selected model is saved as a separate backend entry so you can assign it to Translator, Reviewer or Agent.",
            ),
            model_section_rows,
        );

        let mut advanced_rows = vec![
            row().flex_none().py_1().child(
                tool(t, "advanced-provider")
                    .px_2()
                    .gap_2()
                    .child(
                        icon(if f.advanced { "chevron-up" } else { "down" }, t.muted).size(px(14.)),
                    )
                    .child(if f.advanced {
                        "Hide fields"
                    } else {
                        "Show fields"
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(f) = v.editor.as_mut().and_then(|e| e.provider.as_mut()) {
                            f.advanced = !f.advanced;
                            v.menu = None;
                            cx.notify();
                        }
                    })),
            ),
        ];
        if f.advanced {
            advanced_rows.push(sl::row_shell(
                t,
                "API format",
                Some("OpenAI Chat/Responses base URLs include /v1; Anthropic Messages base URLs include /v1 before /messages."),
                div().w(px(250.)).child(self.choice(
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
                        if let Some(f) = v.editor.as_mut().and_then(|e| e.provider.as_mut()) {
                            f.protocol = value;
                        }
                    },
                )),
            ));
            advanced_rows.push(field(
                "Timeout (seconds)",
                &f.timeout,
                Some("Request timeout per attempt, between 1 and 86400 seconds."),
            ));
            advanced_rows.push(field(
                "Generation endpoint override",
                &f.endpoint,
                Some("Full request URL if your gateway does not follow standard path joining."),
            ));
            advanced_rows.push(field(
                "Auth header name",
                &f.header,
                Some(
                    "Optional custom header name sent instead of the protocol default auth header.",
                ),
            ));
            advanced_rows.push(field(
                "Header prefix",
                &f.prefix,
                Some("Prefix is used literally and needs a trailing space if required, e.g. 'Bearer '."),
            ));
            if !text(&f.header, cx).is_empty() && f.prefix.read(cx).text.is_empty() {
                advanced_rows.push(
                    div()
                        .pb_2()
                        .text_xs()
                        .text_color(t.warning)
                        .child("Header prefix is empty: the key value will be sent raw without a Bearer prefix."),
                );
            }
            advanced_rows.push(field(
                "Vendor identifier (advanced)",
                &f.id,
                Some("Used for default env var lookup and special model quirks; normally leave preset value."),
            ));
        }
        let advanced_group = sl::group(
            t,
            "Advanced",
            Some("Protocol, timeout, endpoint overrides and custom headers."),
            advanced_rows,
        );

        let selector_block = if adding {
            let group = p.group;
            let options: Vec<String> = PRESETS
                .iter()
                .filter(|item| item.group == group)
                .map(|item| item.title.to_owned())
                .collect();
            let group_choice = self.choice(
                cx,
                "preset-group",
                group.label(),
                PresetGroup::ALL
                    .iter()
                    .map(|g| g.label().to_owned())
                    .collect(),
                |v, value, cx| {
                    let Some(group) = PresetGroup::from_label(&value) else {
                        return;
                    };
                    let first = PRESETS
                        .iter()
                        .position(|item| item.group == group)
                        .unwrap_or(0);
                    if let (Some(e), Some(c)) = (&mut v.editor, &v.session.config) {
                        e.provider = Some(ProviderForm::new(&c.file, NEW, first, cx));
                        v.session.reset_status();
                        v.menu = None;
                        cx.notify();
                    }
                },
            );
            let preset_choice = self.choice(cx, "preset", p.title, options, |v, value, cx| {
                let group = v
                    .editor
                    .as_ref()
                    .and_then(|e| e.provider.as_ref())
                    .map(|f| PRESETS[f.preset].group)
                    .unwrap_or(PresetGroup::Official);
                if let Some((index, _)) = PRESETS
                    .iter()
                    .enumerate()
                    .find(|(_, item)| item.group == group && item.title == value)
                    && let (Some(e), Some(c)) = (&mut v.editor, &v.session.config)
                {
                    e.provider = Some(ProviderForm::new(&c.file, NEW, index, cx));
                    v.session.reset_status();
                    v.menu = None;
                    cx.notify();
                }
            });
            column()
                .w_full()
                .flex_none()
                .gap_2()
                .pb_3()
                .child(
                    row()
                        .gap_3()
                        .items_start()
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(caption("Category"))
                                .child(group_choice),
                        )
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(caption("Preset"))
                                .child(preset_choice),
                        ),
                )
                .when(!p.note.is_empty(), |col| {
                    col.child(div().text_xs().text_color(t.muted).child(p.note))
                })
        } else {
            column()
                .w_full()
                .flex_none()
                .gap_1()
                .pb_3()
                .child(caption("Name in configuration"))
                .child(
                    row()
                        .justify_between()
                        .gap_3()
                        .child(div().text_sm().child(text(&f.name, cx)))
                        .child(
                            button(t, "duplicate-provider", "Save as a new model…", idle).on_click(
                                cx.listener(|v, _, _, cx| {
                                    if !v.idle() {
                                        return;
                                    }
                                    if let (Some(e), Some(c)) = (&mut v.editor, &v.session.config)
                                        && let Some(f) = &e.provider
                                    {
                                        let cloned =
                                            f.clone_for_new_model(&c.file, &e.selected, cx);
                                        e.selected = NEW.into();
                                        e.provider = Some(cloned);
                                        v.menu = None;
                                        v.session.reset_status();
                                        cx.notify();
                                    }
                                }),
                            ),
                        ),
                )
        };
        let form_body = column()
            .w_full()
            .max_w(px(780.))
            .flex_none()
            .child(
                row()
                    .justify_between()
                    .flex_none()
                    .pb_4()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_xs().text_color(status_color).child(status_label)),
            )
            .child(selector_block)
            .child(sl::page_groups(
                t,
                vec![connection_group, model_group, advanced_group],
            ));

        let form = column()
            .id("provider-form")
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_6()
            .py_5()
            .child(form_body);

        let status = if let Some(error) = &self.session.error {
            (error.clone(), t.danger)
        } else if let Some(message) = &self.session.message {
            (message.clone(), t.accent)
        } else if !idle {
            ("Working…".into(), t.muted)
        } else if f.first {
            ("Will be set as default translator".into(), t.muted)
        } else {
            ("Saved to configuration file".into(), t.muted)
        };
        let save_bar = row()
            .flex_none()
            .gap_3()
            .px_6()
            .py_3()
            .border_t_1()
            .border_color(t.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .text_color(status.1)
                    .child(status.0),
            )
            .child(
                primary(
                    t,
                    "save-provider",
                    if adding {
                        "Save provider"
                    } else {
                        "Save changes"
                    },
                    idle,
                )
                .on_click(cx.listener(|v, _, _, cx| v.provider_action(None, cx))),
            );

        row()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .items_stretch()
            .bg(t.bg)
            .child(list)
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(form)
                    .child(save_bar),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_slugs_are_unique_and_cover_groups() {
        let mut ids = HashSet::new();
        for p in PRESETS {
            assert!(ids.insert(p.id), "duplicate preset slug {}", p.id);
            assert!(valid_name(p.id));
            if p.group == PresetGroup::Local {
                assert!(p.no_auth);
            }
        }
        assert_eq!(PRESETS.len(), 25);
        assert!(PRESETS.iter().all(|p| !p.title.is_empty()));
    }

    #[test]
    fn preset_inference_uses_host_then_protocol() {
        assert_eq!(
            infer_preset_index(Some("http://127.0.0.1:11434/v1"), Some("anything"), None),
            PRESETS
                .iter()
                .position(|p| p.id == "ollama")
                .unwrap_or(usize::MAX)
        );
        assert_eq!(
            infer_preset_index(
                None,
                Some("vendor-name"),
                Some(ApiFormat::AnthropicMessages)
            ),
            custom_anthropic_index()
        );
        assert_eq!(infer_preset_index(None, Some("mock"), None), mock_index());
    }

    #[test]
    fn batch_names_are_safe_and_unique_against_existing() {
        let existing = HashSet::from(["deepseek-claude-sonnet".to_owned()]);
        let models = vec![
            "anthropic/claude-sonnet".to_owned(),
            "claude-sonnet".to_owned(),
            "qwen/embedding:8B".to_owned(),
        ];
        let names = batch_names("deepseek", &models, &existing);
        assert_eq!(names[0], "deepseek-claude-sonnet-2");
        assert_eq!(names[1], "deepseek-claude-sonnet-3");
        assert!(names.iter().all(|n| valid_name(n)));
        assert_ne!(names[2], names[0]);
        assert!(names[2].len() <= 61);
    }

    #[test]
    fn noise_filter_keeps_non_chat_models_out() {
        assert!(is_noise_model("text-embedding-3-large"));
        assert!(is_noise_model("bge-reranker-v2-m3"));
        assert!(!is_noise_model("gpt-4.1-mini"));
    }
}
