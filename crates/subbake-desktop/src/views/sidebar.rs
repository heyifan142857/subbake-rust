use super::*;
use std::rc::Rc;

use crate::{
    components::{primary_foreground, switch, tool_base},
    state::{Configuration, MODES},
};
use gpui::{Anchor, ElementId, anchored, deferred, point};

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
            if matches!(
                id,
                "Translation model" | "Review model" | "Agent model" | "Translator" | "Reviewer"
            ) && let Some(model) = self
                .session
                .config
                .as_ref()
                .and_then(|c| c.file.backends.get(value))
                .and_then(|b| b.model.as_deref())
                && model != value
            {
                format!("{value}  ·  {model}")
            } else if is_lang {
                language_name(value).to_owned()
            } else {
                value.to_owned()
            }
        };
        let change = Rc::new(change);
        let measured_bounds = self.choice_bounds.clone();
        let record_bounds = measured_bounds.clone();
        let menu_id = (id, usize::MAX);
        let anim_id = ElementId::NamedInteger(format!("choice-dropdown-{id}").into(), 0);
        let target_bounds = measured_bounds
            .borrow()
            .get(id)
            .copied()
            .unwrap_or(gpui::Bounds {
                origin: Default::default(),
                size: gpui::Size {
                    width: px(260.),
                    height: px(36.),
                },
            });
        let target_width = target_bounds.size.width;
        column()
            .w_full()
            .flex_none()
            .relative()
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
                    .child(icon(if open { "chevron-up" } else { "down" }, t.muted).size(px(14.)))
                    .child(
                        gpui::canvas(
                            move |b, _, _| {
                                let mut map = record_bounds.borrow_mut();
                                if map.get(id).copied() != Some(b) {
                                    map.insert(id, b);
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .when(self.idle() && !choices.is_empty(), |el| {
                        el.cursor_pointer()
                            .hover(move |s| s.border_color(t.accent.opacity(0.7)))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.menu = (!open).then_some(id);
                                cx.notify();
                            }))
                    }),
            )
            .when(open, |el| {
                let menu = column()
                    .id(menu_id)
                    .w(target_width)
                    .max_h(px(232.))
                    .overflow_y_scroll()
                    .bg(t.popover)
                    .rounded(px(t.radius))
                    .border_1()
                    .border_color(t.line)
                    .p_1()
                    .shadow_lg()
                    .text_color(t.text)
                    .occlude()
                    .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                        if v.menu.is_some() {
                            v.menu = None;
                            cx.notify();
                        }
                    }))
                    .children(choices.into_iter().enumerate().map(|(ix, item)| {
                        let change = change.clone();
                        row()
                            .id((id, ix))
                            .flex_none()
                            .h(px(32.))
                            .px_2()
                            .gap_2()
                            .rounded(px(t.radius * 0.6))
                            .cursor_pointer()
                            .when(item == current, |el| el.bg(t.tint).text_color(t.accent))
                            .hover(move |s| s.bg(t.raised))
                            .child(div().flex_1().min_w_0().truncate().child(display(&item)))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.menu = None;
                                if v.idle() {
                                    change(v, item.clone(), cx);
                                }
                                cx.notify();
                            }))
                    }));
                let menu = if self.prefs.motion {
                    menu.with_animation(
                        anim_id,
                        Animation::new(Duration::from_millis(120)).with_easing(ease_out_quint()),
                        |d, delta| d.opacity(delta),
                    )
                    .into_any_element()
                } else {
                    menu.into_any_element()
                };
                el.child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopLeft)
                            .attach(target_bounds, Anchor::BottomLeft)
                            .offset(point(px(0.), px(4.)))
                            .child(menu),
                    )
                    .with_priority(1),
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
        let header = row()
            .h(px(46.))
            .flex_none()
            .px_4()
            .gap_2()
            .bg(if t.glass { t.inset } else { t.panel })
            .border_b_1()
            .border_color(t.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.tr("Translation options", "翻译选项")),
            )
            .child(
                tool(t, "close-options")
                    .size(px(28.))
                    .px_0()
                    .justify_center()
                    .child(icon("x", t.muted).size(px(16.)))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.focus.focus(w, cx);
                        v.toggle_options(cx)
                    })),
            );
        let panel = column()
            .w(px(self.right))
            .bg(t.panel)
            .flex_none()
            .border_l_1()
            .border_color(t.line)
            .child(header);
        let Some(config) = &self.session.config else {
            return panel.child(
                column()
                    .p_5()
                    .gap_4()
                    .child(self.tr("Could not load settings", "无法加载设置"))
                    .child(
                        button(
                            t,
                            "retry",
                            self.tr("Reload settings", "重新加载"),
                            self.idle(),
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.run(Command::Load, cx))),
                    ),
            );
        };
        let mut profiles: Vec<_> = config.file.profiles.keys().cloned().collect();
        profiles.sort();
        const DEFAULT: &str = "Default";
        if config.file.default_profile.is_none() && !profiles.is_empty() {
            profiles.insert(0, DEFAULT.to_owned());
        }
        let label = |name: &'static str| {
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.muted)
                .child(name)
        };
        let group = |name: &'static str, control: Div| {
            column()
                .flex_none()
                .gap(px(5.))
                .child(label(name))
                .child(control)
        };
        let settings = match config.settings() {
            Ok(s) => s,
            Err(e) => {
                return panel.child(
                    div()
                        .flex_1()
                        .p_5()
                        .text_color(t.danger)
                        .child(tasks::message(&e)),
                );
            }
        };
        let opts = &settings.translation;
        let mock = settings.backend.id.eq_ignore_ascii_case("mock");
        let backend_label = if mock {
            self.tr("Backend: Mock translation", "后端：Mock 翻译")
                .into()
        } else {
            format!(
                "Backend: {} / {}",
                settings.backend.id, settings.backend.model
            )
        };
        let profile_field = column()
            .flex_none()
            .gap(px(6.))
            .child(label(self.tr("Profile", "配置方案")))
            .child(self.choice(
                cx,
                "profile",
                config.profile.as_deref().unwrap_or(DEFAULT),
                profiles,
                |v, name, _| {
                    v.edit(|config| config.select_profile((name != DEFAULT).then_some(name)))
                },
            ))
            .child(
                div()
                    .flex_none()
                    .px_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(if mock { t.warning } else { t.muted })
                    .child(backend_label),
            );
        let mut fields = column()
            .id("options-fields")
            .flex_1()
            .min_h_0()
            .px_4()
            .py_4()
            .gap_4()
            .overflow_y_scroll()
            .child(profile_field);
        for (id, name, current) in [
            (
                "source",
                self.tr("Source language", "源语言"),
                &opts.source_language,
            ),
            (
                "target",
                self.tr("Target language", "目标语言"),
                &opts.target_language,
            ),
        ] {
            let mut langs: Vec<String> = LANGUAGES.iter().map(|s| s.to_string()).collect();
            if id == "source" {
                langs.insert(0, "Auto".into());
            }
            if !langs.contains(current) {
                langs.push(current.clone());
            }
            fields = fields.child(group(
                name,
                self.choice(cx, id, current, langs, move |v, value, _| {
                    v.edit(|config| {
                        let opts = &mut config.overrides.translation;
                        if id == "source" {
                            opts.source_language = Some(value)
                        } else {
                            opts.target_language = Some(value)
                        }
                    })
                }),
            ));
        }
        let modes = row()
            .flex_none()
            .p_1()
            .gap_1()
            .rounded(px(t.radius))
            .bg(t.raised)
            .border_1()
            .border_color(t.line)
            .overflow_hidden()
            .children(MODES.map(|(mode, label)| {
                let active = mode == opts.mode;
                tool_base(t, mode.as_str())
                    .h(px(28.))
                    .flex_1()
                    .justify_center()
                    .px_1()
                    .text_xs()
                    .rounded(px((t.radius - 2.).max(0.)))
                    .text_color(if active { t.accent } else { t.muted })
                    .child(label)
                    .when(active, |b| b.bg(t.tint))
                    .hover(move |s| s.bg(if active { t.tint } else { t.raised }))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.edit(|c| c.overrides.translation.mode = Some(mode));
                        cx.notify();
                    }))
            }));
        fields = fields.child(group(self.tr("Translation mode", "翻译模式"), modes));
        let mut toggles = Vec::new();
        if let Some(s) = &self.series {
            let enabled = s.settings.auto_sync;
            toggles.push(
                row()
                    .id("sync-season")
                    .flex_none()
                    .h(px(36.))
                    .cursor_pointer()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .child(self.tr("Auto sync queue", "自动同步队列")),
                    )
                    .child(
                        row()
                            .gap_2()
                            .child(div().text_xs().text_color(t.muted).child(if enabled {
                                self.tr("On", "开")
                            } else {
                                self.tr("Off", "关")
                            }))
                            .child(switch(t, "sync-season-switch", enabled, self.prefs.motion)),
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(s) = &mut v.series {
                            s.settings.auto_sync = !s.settings.auto_sync;
                            v.persist();
                            cx.notify()
                        }
                    })),
            );
        }
        let bilingual = settings.output.bilingual;
        toggles.push(
            row()
                .id("bilingual")
                .flex_none()
                .h(px(36.))
                .cursor_pointer()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .child(self.tr("Bilingual output", "双语输出")),
                )
                .child(
                    row()
                        .gap_2()
                        .child(div().text_xs().text_color(t.muted).child(if bilingual {
                            self.tr("On", "开")
                        } else {
                            self.tr("Off", "关")
                        }))
                        .child(switch(t, "bilingual-switch", bilingual, self.prefs.motion)),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.edit(|c| c.overrides.output.bilingual = Some(!bilingual));
                    cx.notify();
                })),
        );
        fields = fields.child(column().flex_none().gap_1().children(toggles));
        if let Some(doc) = &self.session.document
            && let Ok(path) = doc.suggested(&settings)
        {
            let target = doc.destination.as_ref().unwrap_or(&path).clone();
            let full_path = target.display().to_string();
            let tooltip_path = full_path.clone();
            fields = fields.child(
                column()
                    .flex_none()
                    .gap(px(6.))
                    .child(
                        row()
                            .justify_between()
                            .child(label(self.tr("Output file", "输出文件")))
                            .child(
                                button(t, "destination", self.tr("Change", "更改"), self.idle())
                                    .h(px(28.))
                                    .text_xs()
                                    .on_click(cx.listener(|v, _, _, cx| v.pick(true, cx))),
                            ),
                    )
                    .child(
                        row()
                            .id("output-path")
                            .w_full()
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_xs()
                                    .text_color(t.muted)
                                    .child(full_path),
                            )
                            .tooltip(move |_, cx| {
                                cx.new(|_| dock::Hint(t, tooltip_path.clone())).into()
                            }),
                    ),
            );
        }
        panel.child(fields)
    }

    pub(super) fn translate_button(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let running = self.active.as_ref().filter(|a| a.translation);
        let settings = self.session.config.as_ref().and_then(|c| c.settings().ok());
        let ready = self.can_translate() && settings.is_some();
        let mock = settings
            .as_ref()
            .is_some_and(|s| s.backend.id.eq_ignore_ascii_case("mock"));
        let dry = settings.as_ref().is_some_and(|s| s.translation.dry_run);
        let label = if running.is_some() {
            self.tr("Cancel", "取消")
        } else if dry {
            self.tr("Dry run", "试运行")
        } else if mock {
            self.tr("Mock translate", "Mock 翻译")
        } else {
            self.tr("Translate", "翻译")
        };
        let running_now = running.is_some();
        let accent_bg = t.accent.opacity(if self.menu == Some("translate") {
            0.88
        } else {
            1.
        });
        let fg = if running_now {
            t.danger
        } else {
            primary_foreground(t)
        };
        let shortcut = if running_now { "Esc" } else { "Ctrl+Enter" };
        let mut controls = row()
            .flex_none()
            .gap_0()
            .rounded(px(t.radius))
            .border_1()
            .border_color(if running_now {
                t.danger.opacity(0.4)
            } else {
                t.accent
            })
            .overflow_hidden();
        let main = tool_base(t, "translate")
            .h(px(30.))
            .rounded(px(0.))
            .px(px(10.))
            .gap_1()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .bg(if running_now {
                t.danger.opacity(0.14)
            } else {
                accent_bg
            })
            .text_color(fg)
            .hover(move |s| {
                s.bg(if running_now {
                    t.danger.opacity(0.22)
                } else {
                    t.accent.opacity(0.9)
                })
            })
            .child(icon(if running_now { "stop" } else { "play" }, fg).size(px(15.)))
            .when(width >= 820. || mock || dry || running_now, |d| {
                d.child(label)
            })
            .tooltip(move |_, cx| {
                cx.new(|_| dock::Hint(t, format!("{label} ({shortcut})")))
                    .into()
            })
            .when(running.map_or(ready, |a| !a.cancelling), |d| {
                d.on_click(cx.listener(|v, _, _, cx| {
                    v.menu = None;
                    if let Some(a) = v.active.as_mut().filter(|a| a.translation) {
                        a.cancel();
                        cx.notify()
                    } else if v.idle() {
                        v.translate(cx)
                    }
                }))
            })
            .when(!ready && !running_now, |d| d.opacity(0.5));
        controls = controls.child(main);
        if !running_now {
            let was_open = self.menu == Some("translate");
            controls = controls
                .child(div().w(px(1.)).h(px(18.)).bg(t.bg.opacity(0.25)))
                .child(
                    tool_base(t, "translation-menu")
                        .px(px(6.))
                        .h(px(30.))
                        .rounded(px(0.))
                        .bg(accent_bg)
                        .hover(move |s| s.bg(t.accent.opacity(0.9)))
                        .child(icon("down", fg).size(px(14.)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.menu = if was_open { None } else { Some("translate") };
                            cx.notify()
                        })),
                );
        }
        controls
    }
    pub(super) fn translation_menu(&self, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let t = self.theme;
        let mut panel = column()
            .id("translation-actions")
            .absolute()
            .top(px(44.))
            .right(px(16.))
            .w(px(218.))
            .occlude()
            .p_1()
            .rounded_md()
            .shadow_lg()
            .bg(t.popover)
            .border_1()
            .border_color(t.line)
            .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.menu = None;
                cx.notify()
            }));
        for (scope, label) in [
            ("Current", "Translate current file"),
            ("Selected", "Translate selected episodes"),
            ("Season", "Translate current season"),
            ("All", "Translate all unfinished"),
            ("Options", "Translation options"),
        ] {
            if self.series.is_none() && !matches!(scope, "Current" | "Options") {
                continue;
            }
            let enabled = scope == "Options"
                || self.can_translate() && (scope != "Selected" || !self.checked.is_empty());
            panel = panel.child(
                tool(t, label)
                    .w_full()
                    .h(px(32.))
                    .text_xs()
                    .child(label)
                    .when(!enabled, |d| d.opacity(0.45))
                    .when(enabled, |d| {
                        d.on_click(cx.listener(move |v, _, _, cx| {
                            v.menu = None;
                            match scope {
                                "Options" => v.toggle_options(cx),
                                "Current" => v.translate(cx),
                                _ => v.enqueue(scope, cx),
                            }
                            cx.notify()
                        }))
                    }),
            );
        }
        panel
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
