use super::*;
pub(super) const WIDTH: f32 = 336.;
use crate::state::{Configuration, MODES};

const LANGUAGES: &[&str] = &[
    "zh-Hans", "zh-Hant", "en", "ja", "ko", "fr", "de", "es", "pt", "ru", "it", "ar", "hi", "nl",
    "pl", "tr", "uk", "vi", "th", "id",
];

pub(super) fn language_name(tag: &str) -> &str {
    match tag {
        "Auto" => "Auto detect",
        "zh-Hans" => "Simplified Chinese",
        "zh-Hant" => "Traditional Chinese",
        "en" => "English",
        "ja" => "Japanese",
        "ko" => "Korean",
        "de" => "German",
        "es" => "Spanish",
        "fr" => "French",
        "ru" => "Russian",
        "it" => "Italian",
        "pt" => "Portuguese",
        _ => tag,
    }
}

impl Workspace {
    pub(super) fn choice(
        &self,
        cx: &Context<Self>,
        id: &'static str,
        current: &str,
        choices: Vec<String>,
        change: impl Fn(&mut Self, String, &mut Context<Self>) + 'static,
    ) -> Div {
        let t = self.theme;
        let open = self.menu == Some(id);
        let is_lang = matches!(id, "source" | "target");
        let display = move |value: &str| {
            if is_lang {
                language_name(value).to_owned()
            } else {
                value.to_owned()
            }
        };
        let change = std::rc::Rc::new(change);
        column()
            .flex_none()
            .gap_1()
            .child(
                row()
                    .id(id)
                    .h(px(36.))
                    .px_3()
                    .gap_2()
                    .bg(t.raised)
                    .rounded(px(t.radius))
                    .border_1()
                    .border_color(if open { t.accent } else { t.line })
                    .child(div().flex_1().min_w_0().truncate().child(display(current)))
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(if open { "▴" } else { "▾" }),
                    )
                    .when(self.idle() && !choices.is_empty(), |el| {
                        el.cursor_pointer()
                            .hover(move |s| s.border_color(t.accent))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.menu = (!open).then_some(id);
                                cx.notify();
                            }))
                    }),
            )
            .when(open, |el| {
                el.child(
                    column()
                        .id((id, usize::MAX))
                        .max_h(px(155.))
                        .overflow_y_scroll()
                        .bg(t.bg)
                        .rounded(px(t.radius))
                        .p_1()
                        .children(choices.into_iter().enumerate().map(|(ix, item)| {
                            let change = change.clone();
                            row()
                                .id((id, ix))
                                .flex_none()
                                .h(px(30.))
                                .px_2()
                                .rounded(px(t.radius * 0.6))
                                .cursor_pointer()
                                .when(item == current, |el| el.bg(t.tint).text_color(t.accent))
                                .hover(move |s| s.bg(t.raised))
                                .child(display(&item))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.menu = None;
                                    if v.idle() {
                                        change(v, item.clone(), cx);
                                    }
                                    cx.notify();
                                }))
                        })),
                )
            })
    }

    fn edit(&mut self, change: impl FnOnce(&mut Configuration)) {
        if self.idle()
            && let Some(config) = &mut self.session.config
        {
            change(config);
            self.store_options();
            self.session.reset_status();
            self.menu = None;
        }
    }

    pub(super) fn sidebar(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let panel = column()
            .w(px(WIDTH))
            .bg(t.panel)
            .flex_none()
            .border_l_1()
            .border_color(t.line);
        let Some(config) = &self.session.config else {
            return panel.p_5().gap_4().child("Could not load settings").child(
                button(t, "retry", "Reload settings", self.idle())
                    .on_click(cx.listener(|v, _, _, cx| v.run(Command::Load, cx))),
            );
        };
        let mut profiles: Vec<_> = config.file.profiles.keys().cloned().collect();
        profiles.sort();
        const DEFAULT: &str = "Default";
        if config.file.default_profile.is_none() && !profiles.is_empty() {
            profiles.insert(0, DEFAULT.to_owned());
        }
        let mut fields = column()
            .id("options-fields")
            .flex_1()
            .min_h_0()
            .px_5()
            .py_4()
            .gap_2()
            .overflow_y_scroll()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Translation options"),
            )
            .child(div().text_color(t.muted).child("Profile"))
            .child(self.choice(
                cx,
                "profile",
                config.profile.as_deref().unwrap_or(DEFAULT),
                profiles,
                |v, name, _| {
                    v.edit(|config| config.select_profile((name != DEFAULT).then_some(name)))
                },
            ));
        let settings = match config.settings() {
            Ok(s) => s,
            Err(e) => {
                return panel
                    .child(fields.child(div().text_color(t.danger).child(tasks::message(&e))));
            }
        };
        let opts = &settings.translation;
        let mock = settings.backend.id.eq_ignore_ascii_case("mock");
        let label = if mock {
            "Mock · Simulated translation".into()
        } else {
            format!("{} / {}", settings.backend.id, settings.backend.model)
        };
        fields = fields.child(
            div()
                .text_color(if mock { t.warning } else { t.accent })
                .flex_none()
                .truncate()
                .child(label),
        );
        for (id, name, current) in [
            ("source", "Source language", &opts.source_language),
            ("target", "Target language", &opts.target_language),
        ] {
            let mut langs: Vec<String> = LANGUAGES.iter().map(|s| s.to_string()).collect();
            if id == "source" {
                langs.insert(0, "Auto".into());
            }
            if !langs.contains(current) {
                langs.push(current.clone());
            }
            fields = fields
                .child(div().text_color(t.muted).child(name))
                .child(self.choice(cx, id, current, langs, move |v, value, _| {
                    v.edit(|config| {
                        let opts = &mut config.overrides.translation;
                        if id == "source" {
                            opts.source_language = Some(value)
                        } else {
                            opts.target_language = Some(value)
                        }
                    })
                }));
        }
        fields = fields
            .child(div().text_color(t.muted).child("Translation mode"))
            .child(row().gap_1().children(MODES.map(|(mode, label)| {
                button(t, mode.as_str(), label, self.idle())
                    .flex_1()
                    .when(mode == opts.mode, |b| {
                        b.bg(t.tint).text_color(t.accent).border_color(t.accent)
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.edit(|c| c.overrides.translation.mode = Some(mode));
                        cx.notify();
                    }))
            })));
        let bilingual = settings.output.bilingual;
        fields = fields.child(
            button(
                t,
                "bilingual",
                if bilingual {
                    "Bilingual output · On"
                } else {
                    "Bilingual output · Off"
                },
                self.idle(),
            )
            .when(bilingual, |b| b.text_color(t.accent).bg(t.tint))
            .on_click(cx.listener(move |v, _, _, cx| {
                v.edit(|c| c.overrides.output.bilingual = Some(!bilingual));
                cx.notify();
            })),
        );
        if let Some(doc) = &self.session.document
            && let Ok(path) = doc.suggested(&settings)
        {
            let target = doc.destination.as_ref().unwrap_or(&path);
            fields = fields
                .child(
                    row()
                        .justify_between()
                        .text_color(t.muted)
                        .child("Output file")
                        .child(
                            button(t, "destination", "Change", self.idle())
                                .on_click(cx.listener(|v, _, _, cx| v.pick(true, cx))),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted)
                        .child(target.display().to_string()),
                );
        }
        panel.child(fields)
    }

    pub(super) fn translate_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let ready = self.can_translate();
        let settings = self.session.config.as_ref().and_then(|c| c.settings().ok());
        let label = match settings.as_ref() {
            Some(s) if s.translation.dry_run => "Dry run",
            Some(s) if s.backend.id.eq_ignore_ascii_case("mock") => "Mock translate",
            _ => "Translate",
        };
        primary(self.theme, "translate", label, ready && settings.is_some())
            .h(px(28.))
            .px_5()
            .when(ready && settings.is_some(), |el| {
                el.on_click(cx.listener(|v, _, _, cx| v.translate(cx)))
            })
    }

    fn can_translate(&self) -> bool {
        self.idle()
            && self.editor.is_none()
            && self.session.pending.is_none()
            && self
                .session
                .document
                .as_ref()
                .is_some_and(|d| !d.input.document.segments.is_empty())
    }

    pub(super) fn translate(&mut self, cx: &mut Context<Self>) {
        if self.series.is_some() && self.session.document.is_some() {
            self.enqueue("Current", cx);
            return;
        }
        if !self.can_translate() {
            return;
        }
        if let (Some(doc), Some(config)) = (&self.session.document, &self.session.config) {
            match config.settings().and_then(|s| doc.request(s)) {
                Ok(request) => self.run(Command::Translate(Box::new(request)), cx),
                Err(e) => {
                    self.session.error = Some(tasks::message(&e));
                    cx.notify();
                }
            }
        }
    }
}
