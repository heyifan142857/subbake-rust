use super::*;
use subbake_app::{
    configuration::{ProfileEdit, SettingsEdit},
    models::{ModelAction, ModelInstallState},
};
use subbake_runtime::state::MODES;
#[derive(Default)]
pub(super) struct Options {
    pub show: bool,
    pub models: Vec<ModelInstallState>,
}
impl Studio {
    fn theme(&self) -> &str {
        self.config
            .as_ref()
            .and_then(|c| c.file.tui.as_ref())
            .and_then(|t| t.get("theme"))
            .and_then(|v| v.as_str())
            .unwrap_or("auto")
    }
    pub(super) fn mono(&self) -> bool {
        std::env::var_os("NO_COLOR").is_some() || self.theme() == "mono"
    }
    pub(super) fn accent(&self) -> Style {
        if self.mono() {
            return Style::default().reversed();
        }
        let bg = if self.theme() == "amber"
            || self.theme() == "auto" && std::env::var("COLORTERM").is_ok_and(|v| v == "truecolor")
        {
            Color::Rgb(245, 153, 72)
        } else {
            Color::LightYellow
        };
        Style::default().fg(Color::Black).bg(bg)
    }
    pub(super) fn restore_options(&mut self) {
        if let (Some(c), Some(s)) = (&mut self.config, &self.queue.series) {
            let o = &s.settings;
            c.select_profile(o.profile.clone().or_else(|| c.file.default_profile.clone()));
            c.overrides.translation.source_language = o.source.clone();
            c.overrides.translation.target_language = o.target.clone();
            c.overrides.translation.mode = o.mode;
            c.overrides.output.bilingual = o.bilingual;
        }
    }
    pub(super) fn command(&mut self, v: &str) {
        use ModelAction::*;
        let (name, arg) = v.trim().split_once(' ').unwrap_or((v.trim(), ""));
        let arg = arg.trim();
        match name {
            "reference" => return self.align("Reference", arg),
            "align" => return self.align("Auto media", arg),
            "shift" => return self.align("Shift ms", arg),
            "forced" => return self.align("Qwen media", arg),
            "sync" if matches!(arg, "on" | "off") => {
                if let Some(s) = &mut self.queue.series {
                    s.settings.auto_sync = arg == "on";
                    self.status = format!("Queue sync {arg}");
                    self.persist()
                } else {
                    self.status = "Open a workspace first".into()
                }
                return;
            }
            "reload" => return self.start(Command::Load),
            "open" if !arg.is_empty() => return self.open(arg.into()),
            "models" => return self.start(Command::Models(List, String::new())),
            "install" | "verify" | "uninstall" if !arg.is_empty() => {
                let action = match name {
                    "install" => Install,
                    "verify" => Verify,
                    _ => Uninstall,
                };
                return self.start(Command::Models(action, arg.into()));
            }
            _ => {}
        }
        if self.busy() {
            self.status = "Finish active tasks first".into();
            return;
        }
        let Some(c) = &mut self.config else {
            self.status = "Fix configuration and use :reload".into();
            return;
        };
        let old = (c.profile.clone(), c.overrides.clone());
        match name {
            "profile" if c.file.profiles.contains_key(arg) => c.select_profile(Some(arg.into())),
            "new-profile" => {
                let fields = arg.split_whitespace().collect::<Vec<_>>();
                let [name, backend] = fields.as_slice() else {
                    self.status = "Expected name and backend".into();
                    return;
                };
                if c.file.profiles.contains_key(*name) || !c.file.backends.contains_key(*backend) {
                    self.status = "Choose a new profile name and existing backend".into();
                    return;
                }
                let edit = SettingsEdit::Profile(ProfileEdit {
                    name: name.to_string(),
                    translator: Some(backend.to_string()),
                    reviewer: None,
                    make_default: false,
                });
                let path = c.path.clone();
                return self.start(Command::Save(path, Box::new(edit)));
            }
            "target" if !arg.is_empty() => {
                c.overrides.translation.target_language = Some(arg.into())
            }
            "source" if !arg.is_empty() => {
                c.overrides.translation.source_language = Some(arg.into())
            }
            "mode" => {
                let Some((m, _)) = MODES.iter().find(|(_, s)| s.eq_ignore_ascii_case(arg)) else {
                    self.status = "Economy · Turbo · Cinema".into();
                    return;
                };
                c.overrides.translation.mode = Some(*m)
            }
            "bilingual" if matches!(arg, "on" | "off") => {
                c.overrides.output.bilingual = Some(arg == "on")
            }
            "dry-run" if self.queue.series.is_none() && matches!(arg, "on" | "off") => {
                c.overrides.translation.dry_run = Some(arg == "on")
            }
            _ => {
                self.status = "Invalid command or profile · F3 for options".into();
                return;
            }
        }
        if let Err(e) = c.settings() {
            (c.profile, c.overrides) = old;
            self.status = tasks::message(&e);
            return;
        }
        if let Some(s) = &mut self.queue.series {
            let o = &mut s.settings;
            o.version = Some(1);
            o.profile = c.profile.clone();
            o.source = c.overrides.translation.source_language.clone();
            o.target = c.overrides.translation.target_language.clone();
            o.mode = c.overrides.translation.mode;
            o.bilingual = c.overrides.output.bilingual;
            self.persist()
        }
        self.status = "Options updated".into()
    }
    pub(super) fn settings(&self, f: &mut Frame, a: Rect) {
        let mut info = String::new();
        if let Some(c) = &self.config {
            if let Ok(s) = c.settings() {
                info = format!(
                    "{}  /  {}  ·  {} → {}  ·  {:?}  ·  bilingual {}  ·  dry run {}\n",
                    s.backend.id,
                    s.backend.model,
                    s.translation.source_language,
                    s.translation.target_language,
                    s.translation.mode,
                    s.output.bilingual,
                    s.translation.dry_run
                )
            }
            let mut names = c.file.profiles.keys().cloned().collect::<Vec<_>>();
            names.sort();
            info.push_str(&format!(
                "Active: {}    Profiles: {}\nBackends: {}\n",
                c.profile.as_deref().unwrap_or("defaults"),
                names.join(", "),
                c.file
                    .backends
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        }
        info.push_str("\n:profile NAME   :new-profile NAME BACKEND   :reload\n:source LANG    :target LANG    :bilingual on|off\n:mode economy|turbo|cinema   :dry-run on|off (single file)\n\n:models    :verify NAME    :install NAME    :uninstall NAME\n");
        for m in &self.options.models {
            info.push_str(&format!(
                "\n{}   {}   {} MiB",
                m.name,
                if m.installed {
                    "installed"
                } else {
                    "available"
                },
                m.bytes / 1048576
            ))
        }
        f.render_widget(
            Paragraph::new(info)
                .wrap(Wrap { trim: false })
                .block(Block::bordered().title(" Settings · : Command · Esc Close ")),
            a,
        )
    }
}
