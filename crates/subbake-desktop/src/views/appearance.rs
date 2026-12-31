use super::*;
use crate::components::switch;
use crate::preferences::{Corners, Material, Preferences};
use std::{
    cell::Cell,
    f32::consts::TAU,
    rc::Rc,
    time::{Duration, Instant},
};

const ENTER_DURATION: f32 = 0.21;
const EXIT_DURATION: f32 = 0.14;
const SLIDE_EPSILON: f32 = 0.002;
const MAX_STEP: Duration = Duration::from_millis(64);

fn slide_spring(duration: f32) -> gpui::SpringConfig {
    let omega = TAU / duration;
    gpui::SpringConfig::new(omega * omega, 2. * omega, 1.)
}

pub(super) struct Reveal {
    state: gpui::SpringState,
    last: Option<Instant>,
}
impl Default for Reveal {
    fn default() -> Self {
        Self {
            state: gpui::SpringState {
                position: 0.,
                velocity: 0.,
            },
            last: None,
        }
    }
}
impl Reveal {
    pub fn visible(&self) -> bool {
        self.state.position > 0.
    }
    fn step(
        &mut self,
        open: bool,
        animate: bool,
        reduce_motion: bool,
        pace: f32,
        now: Instant,
    ) -> bool {
        let target = if open { 1. } else { 0. };
        let pace = if pace.is_finite() {
            pace.clamp(0.4, 2.5)
        } else {
            1.
        };
        let base = if open { ENTER_DURATION } else { EXIT_DURATION };
        let spring = slide_spring(base * pace);
        if !animate || reduce_motion || spring.is_settled(self.state, target, SLIDE_EPSILON) {
            self.state = gpui::SpringState {
                position: target,
                velocity: 0.,
            };
            self.last = None;
            return false;
        }
        let dt = self
            .last
            .map_or(Duration::from_secs_f32(1. / 60.), |last| {
                now.saturating_duration_since(last).min(MAX_STEP)
            })
            .max(Duration::from_micros(1));
        self.last = Some(now);
        self.state = spring.step(self.state, target, dt.as_secs_f32());
        if spring.is_settled(self.state, target, SLIDE_EPSILON) {
            self.state = gpui::SpringState {
                position: target,
                velocity: 0.,
            };
            self.last = None;
            false
        } else {
            true
        }
    }
    pub(super) fn update(
        &mut self,
        open: bool,
        animate: bool,
        reduce_motion: bool,
        pace: f32,
        w: &mut Window,
    ) -> f32 {
        if self.step(open, animate, reduce_motion, pace, Instant::now()) {
            w.request_animation_frame();
        }
        self.state.position.clamp(0., 1.)
    }
}

fn sample(t: Theme) -> Div {
    let line = |width, color| div().w(px(width)).h(px(4.)).rounded_full().bg(color);
    column()
        .rounded(px(t.radius))
        .overflow_hidden()
        .bg(t.bg)
        .border_1()
        .border_color(t.line)
        .child(
            row()
                .bg(t.raised)
                .h(px(15.))
                .px_2()
                .gap_1()
                .child(line(16., t.accent))
                .child(div().flex_1())
                .child(line(5., t.muted))
                .child(line(5., t.muted)),
        )
        .child(
            row()
                .p_2()
                .gap_3()
                .child(
                    column()
                        .gap_1()
                        .child(line(26., t.muted))
                        .child(line(18., t.accent))
                        .child(line(24., t.line)),
                )
                .child(
                    column()
                        .gap_1()
                        .child(line(56., t.text))
                        .child(line(42., t.muted))
                        .child(line(50., t.muted)),
                )
                .child(
                    column()
                        .gap_1()
                        .child(line(45., t.accent))
                        .child(line(50., t.line))
                        .child(line(38., t.line)),
                ),
        )
}

fn percent(x: f32, left: f32, width: f32) -> u8 {
    ((x - left) * 100. / width.max(1.)).round().clamp(0., 100.) as u8
}

fn font_pool(cx: &Context<Workspace>, current: &str, first_label: &str) -> Vec<String> {
    let installed: Vec<String> = cx
        .text_system()
        .all_font_names()
        .into_iter()
        .filter(|name| !name.starts_with('.') && !name.trim().is_empty())
        .collect();
    let mut choices = vec![first_label.to_owned()];
    let curated = [
        "Inter",
        "Noto Sans",
        "Noto Sans CJK SC",
        "Noto Sans CJK JP",
        "Source Han Sans SC",
        "Source Han Sans",
        "Cantarell",
        "Roboto",
        "Ubuntu",
        "Fira Sans",
        "IBM Plex Sans",
        "Liberation Sans",
        "DejaVu Sans",
        "FreeSans",
        "JetBrains Mono",
        "Fira Code",
        "Noto Sans Mono",
        "Source Code Pro",
        "Hack",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Ubuntu Mono",
        "LXGW WenKai",
        "WenQuanYi Micro Hei",
        "PingFang SC",
        "Microsoft YaHei",
        "Segoe UI",
        "System UI",
    ];
    for name in curated {
        if installed.iter().any(|n| n == name) && !choices.iter().any(|c| c == name) {
            choices.push(name.to_owned());
        }
    }
    for name in &installed {
        if choices.len() >= 80 {
            break;
        }
        if !choices.iter().any(|c| c == name) {
            choices.push(name.clone());
        }
    }
    if current != "auto" && !current.is_empty() && !choices.iter().any(|c| c == current) {
        choices.insert(1, current.to_owned());
    }
    choices
}

fn mono_pool(cx: &Context<Workspace>, current: &str, first_label: &str) -> Vec<String> {
    let mut choices = vec![first_label.to_owned()];
    let curated = [
        "JetBrains Mono",
        "Fira Code",
        "Hack",
        "Source Code Pro",
        "Noto Sans Mono",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Ubuntu Mono",
        "Cascadia Code",
        "Cascadia Mono",
        "Iosevka",
        "Space Mono",
        "Roboto Mono",
        "IBM Plex Mono",
        "Sarasa Mono SC",
    ];
    let installed = cx.text_system().all_font_names();
    for name in curated {
        if installed.iter().any(|n| n == name) {
            choices.push(name.to_owned());
        }
    }
    for name in &installed {
        let lower = name.to_lowercase();
        if choices.len() >= 60 {
            break;
        }
        if (lower.contains("mono") || lower.contains("code")) && !choices.iter().any(|c| c == name)
        {
            choices.push(name.clone());
        }
    }
    if current != "auto" && !current.is_empty() && !choices.iter().any(|c| c == current) {
        choices.insert(1, current.to_owned());
    }
    choices
}

fn unlabelled_choice_label(label: &str, auto_label: &str) -> String {
    if label == auto_label {
        "auto".into()
    } else {
        label.to_owned()
    }
}

impl Workspace {
    pub(super) fn apply_pref_change(&mut self, cx: &mut Context<Self>) {
        self.prefs.normalize();
        if self.prefs.save().is_err() {
            self.session.error = Some("Could not save Studio preferences".into());
        }
        cx.notify();
    }

    fn preview_opacity(&mut self, value: u8, w: &mut Window, cx: &mut Context<Self>) {
        if self.prefs.material == Material::Solid && value < 100 {
            self.prefs.material = Material::Transparent;
            w.set_background_appearance(self.prefs.background());
        }
        self.prefs.opacity = value;
        self.theme = Theme::from_preferences_with(&self.prefs, self.theme.dark);
        cx.notify();
    }
    pub(super) fn slide(&mut self, x: f32, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((left, width)) = self.opacity_drag {
            self.preview_opacity(percent(x, left, width), w, cx);
        }
    }
    pub(super) fn end_slide(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.opacity_drag.take().is_some() {
            self.save_appearance(w, cx)
        }
    }
    fn slider(&self, cx: &Context<Self>, enabled: bool) -> Div {
        let t = self.theme;
        let value = self.prefs.opacity;
        let ratio = f32::from(value) / 100.;
        let bounds = Rc::new(Cell::new((0., 0.)));
        let measured = bounds.clone();
        let step = |id, symbol, delta| {
            button(t, id, symbol, enabled)
                .size(px(28.))
                .px_0()
                .on_click(cx.listener(move |v, _, w, cx| {
                    if v.prefs.material == Material::Solid {
                        v.prefs.material = Material::Transparent;
                    }
                    v.preview_opacity(value.saturating_add_signed(delta).min(100), w, cx);
                    v.save_appearance(w, cx)
                }))
        };
        row()
            .flex_none()
            .gap_2()
            .when(!enabled, |r| r.opacity(0.5))
            .child(step("lower", "−", -1))
            .child(
                row()
                    .relative()
                    .w(px(200.))
                    .h(px(28.))
                    .cursor_pointer()
                    .when(!enabled, |r| r.opacity(0.6))
                    .child(
                        gpui::canvas(
                            move |b, _, _| measured.set((b.origin.x.into(), b.size.width.into())),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(
                        div().w_full().h(px(4.)).bg(t.line).rounded_full().child(
                            div()
                                .w(relative(ratio))
                                .h_full()
                                .rounded_full()
                                .bg(if enabled { t.accent } else { t.muted }),
                        ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(relative(ratio))
                            .ml(px(-7.))
                            .size(px(14.))
                            .rounded_full()
                            .bg(t.accent)
                            .border_2()
                            .border_color(t.panel),
                    )
                    .when(enabled, |r| {
                        r.on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |v, e: &gpui::MouseDownEvent, w, cx| {
                                v.opacity_drag = Some(bounds.get());
                                v.slide(e.position.x.into(), w, cx);
                                cx.stop_propagation();
                            }),
                        )
                    }),
            )
            .child(step("higher", "+", 1))
            .child(
                div()
                    .w(px(42.))
                    .flex_none()
                    .text_right()
                    .text_sm()
                    .text_color(t.text)
                    .child(format!("{value}%")),
            )
    }

    fn reset_button(&self, cx: &Context<Self>) -> gpui::AnyElement {
        button(
            self.theme,
            "reset-appearance",
            self.tr("Reset to defaults", "恢复默认"),
            self.idle(),
        )
        .h(px(30.))
        .text_xs()
        .on_click(cx.listener(|v, _, w, cx| {
            v.prefs.reset_appearance();
            v.save_appearance(w, cx);
        }))
        .into_any_element()
    }

    pub(super) fn appearance_panel(&self, cx: &Context<Self>) -> Div {
        use crate::views::settings::layout as sl;
        let t = self.theme;
        let p = &self.prefs;
        let variant_label = if p.system_theme {
            "System"
        } else if p.dark {
            "Dark"
        } else {
            "Light"
        };
        let variant_control = sl::segmented(
            t,
            "theme-variant",
            vec!["Dark".into(), "Light".into(), "System".into()],
            variant_label,
            true,
            cx,
            |v, value, cx| {
                v.prefs.system_theme = value == "System";
                if value == "Dark" {
                    v.prefs.dark = true;
                } else if value == "Light" {
                    v.prefs.dark = false;
                }
                v.apply_pref_change(cx);
            },
        );
        let preview_dark = if p.system_theme { t.dark } else { p.dark };
        let family_card = |ix: usize| {
            let fam = &crate::themes::BUILTIN_FAMILIES[ix];
            let active = p.theme == fam.id;
            let fp = Preferences {
                theme: fam.id.to_owned(),
                ui_radius: p.ui_radius,
                ..Preferences::default()
            };
            let ft = Theme::from_preferences_with(&fp, preview_dark);
            column()
                .id(("theme-family", ix))
                .flex_1()
                .min_w_0()
                .p_2()
                .gap_2()
                .rounded(px(t.radius))
                .cursor_pointer()
                .border_1()
                .border_color(if active { t.accent } else { t.line })
                .bg(if active {
                    t.tint
                } else if t.glass {
                    t.inset
                } else {
                    t.panel
                })
                .hover(move |d| d.border_color(t.accent))
                .child(sample(ft))
                .child(
                    row()
                        .justify_between()
                        .px_1()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(fam.name)
                        .when(active, |d| d.child(icon("check", t.accent))),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.prefs.theme = crate::themes::BUILTIN_FAMILIES[ix].id.to_owned();
                    v.apply_pref_change(cx);
                }))
        };
        let family_row_1 = row()
            .items_stretch()
            .gap_3()
            .child(family_card(0))
            .child(family_card(1));
        let family_row_2 = row()
            .items_stretch()
            .gap_3()
            .child(family_card(2))
            .child(family_card(3));
        let material_labels = vec![
            "Solid".to_owned(),
            "Frosted".to_owned(),
            "Transparent".to_owned(),
        ];
        let current_material = match p.material {
            Material::Solid => "Solid",
            Material::Frosted => "Frosted",
            Material::Transparent => "Transparent",
        };
        let material_control = sl::segmented(
            t,
            "material",
            material_labels,
            current_material,
            self.idle(),
            cx,
            |v, value, cx| {
                v.prefs.material = match value.as_str() {
                    "Frosted" => Material::Frosted,
                    "Transparent" => Material::Transparent,
                    _ => Material::Solid,
                };
                if v.prefs.material != Material::Solid && v.prefs.opacity == 100 {
                    v.prefs.opacity = 86;
                }
                v.apply_pref_change(cx);
            },
        );
        let mut material_rows = vec![sl::row_shell(
            t,
            self.tr("Window material", "窗口材质"),
            Some(match p.material {
                Material::Solid => self.tr(
                    "Solid bake surfaces. Most legible and uses least GPU work.",
                    "纯色背景。最清晰可读，GPU 开销最小。",
                ),
                Material::Frosted => self.tr(
                    "Blur desktop behind the window. Blur strength itself comes from your compositor.",
                    "模糊窗口背后的桌面，模糊强度由桌面合成器决定。",
                ),
                Material::Transparent => self.tr(
                    "Plain alpha transparency without window blur.",
                    "纯透明背景，不带窗口模糊。",
                ),
            }),
            material_control,
        )];
        let opacity_hint = match p.material {
            Material::Solid => self.tr(
                "Solid surfaces are opaque. Dragging switches to Transparent.",
                "纯色背景不透明，拖动滑块会切换到透明材质。",
            ),
            Material::Frosted => self.tr(
                "Window background and panel opacity (0%–100%). Text and popovers stay opaque.",
                "窗口背景和面板不透明度（0%–100%）。文字与弹窗保持不透明。",
            ),
            Material::Transparent => self.tr(
                "Plain alpha transparency for background and panels (0%–100%).",
                "背景和面板的透明度（0%–100%）。",
            ),
        };
        material_rows.push(sl::row_shell(
            t,
            self.tr("Surface opacity", "背景不透明度"),
            Some(opacity_hint),
            self.slider(cx, self.idle()),
        ));
        if p.blur_fallback() {
            material_rows.push(
                div()
                    .py_2()
                    .text_xs()
                    .text_color(t.warning)
                    .child("This compositor does not report a window blur protocol. Frosted uses plain transparency without blur."),
            );
        } else if p.material == Material::Frosted {
            material_rows.push(
                div()
                    .py_2()
                    .text_xs()
                    .text_color(t.muted)
                    .child("Menus and popovers stay opaque on Linux because stock GPUI does not blur element layers."),
            );
        }

        let corners = row().gap_1().children(
            [Corners::Square, Corners::Soft, Corners::Round]
                .into_iter()
                .enumerate()
                .map(|(i, c)| {
                    let selected = p.corners;
                    let active = selected == c;
                    let color = if active { t.accent } else { t.muted };
                    row()
                        .id(("window", i))
                        .h(px(32.))
                        .w(px(94.))
                        .justify_center()
                        .gap_2()
                        .cursor_pointer()
                        .rounded(px(t.radius))
                        .text_xs()
                        .text_color(color)
                        .when(active, |d| d.bg(t.tint))
                        .hover(move |d| d.bg(if active { t.tint } else { t.raised }))
                        .child(
                            div()
                                .w(px(24.))
                                .h(px(16.))
                                .border_color(color)
                                .border_l_2()
                                .border_t_2()
                                .rounded_tl(px(c.radius())),
                        )
                        .child(["Square", "Soft", "Round"][i])
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.prefs.corners = c;
                            v.save_appearance(w, cx)
                        }))
                }),
        );
        let ui_radius_label = match p.ui_radius {
            0 => "Square",
            10 => "Rounded",
            _ => "Subtle",
        };
        let ui_radius_control = sl::segmented(
            t,
            "ui-radius",
            vec!["Square".into(), "Subtle".into(), "Rounded".into()],
            ui_radius_label,
            self.idle(),
            cx,
            |v, value, cx| {
                v.prefs.ui_radius = match value.as_str() {
                    "Square" => 0,
                    "Rounded" => 10,
                    _ => 6,
                };
                v.apply_pref_change(cx);
            },
        );
        let groups = vec![
            sl::group(
                t,
                self.tr("Theme family and variant", "主题与明暗模式"),
                Some(if self.zh() {
                    "选择配色主题，以及深色、浅色或跟随系统模式。"
                } else {
                    crate::themes::family(&p.theme).description
                }),
                vec![
                    sl::row_shell(
                        t,
                        self.tr("Appearance mode", "明暗模式"),
                        Some(self.tr(
                            "Pick Dark, Light or follow the operating system appearance.",
                            "选择深色、浅色，或跟随系统外观设置。",
                        )),
                        variant_control,
                    ),
                    div().h(px(6.)),
                    family_row_1,
                    div().h(px(8.)),
                    family_row_2,
                ],
            ),
            sl::group(
                t,
                self.tr("Material and window", "材质与窗口"),
                None,
                material_rows,
            ),
            sl::group(
                t,
                self.tr("Corners", "圆角"),
                None,
                vec![
                    sl::row_shell(
                        t,
                        self.tr("Window corners", "窗口圆角"),
                        Some(self.tr(
                            "Outer window corners; maximized windows stay square.",
                            "窗口外边缘圆角；最大化时保持直角。",
                        )),
                        corners,
                    ),
                    sl::row_shell(
                        t,
                        self.tr("Control corners", "控件圆角"),
                        Some(self.tr(
                            "Radius for buttons, fields and menus. Default is Subtle (6 px).",
                            "按钮、输入框和菜单的圆角半径。默认为适中（6 px）。",
                        )),
                        ui_radius_control,
                    ),
                ],
            ),
        ];
        sl::page_frame(
            t,
            self.tr("Appearance", "外观"),
            self.tr(
                "Theme, material and corner shape. Changes apply immediately.",
                "主题、材质与圆角样式。更改立即生效。",
            ),
            "appearance-scroll",
            sl::page_groups(t, groups),
            p.page_max_width(),
            Some(self.reset_button(cx)),
            None,
        )
    }

    pub(super) fn typography_panel(&self, cx: &Context<Self>) -> Div {
        use crate::views::settings::layout as sl;
        let t = self.theme;
        let p = &self.prefs;
        let ui_font_choices = font_pool(cx, &p.ui_font, "System default");
        let ui_current = if p.ui_font == "auto" {
            "System default".to_owned()
        } else {
            p.ui_font.clone()
        };
        let sub_font_choices = font_pool(cx, &p.subtitle_font, "Follow interface");
        let sub_current = if p.subtitle_font == "auto" {
            "Follow interface".to_owned()
        } else {
            p.subtitle_font.clone()
        };
        let mono_choices = mono_pool(cx, &p.mono_font, "Monospace default");
        let mono_current = if p.mono_font == "auto" {
            "Monospace default".to_owned()
        } else {
            p.mono_font.clone()
        };

        let preview_family = p
            .subtitle_font_family()
            .or_else(|| p.ui_font_family())
            .map(str::to_owned);
        let size = f32::from(p.subtitle_size);
        let lh = (size * 1.3).round();
        let subtitle_text = |s: &str| {
            let mut d = div()
                .text_size(px(size))
                .line_height(px(lh))
                .text_color(t.text)
                .child(s.to_owned());
            if let Some(fam) = &preview_family {
                d = d.font_family(fam.clone());
            }
            d
        };
        let preview = div()
            .flex()
            .flex_col()
            .w_full()
            .p_4()
            .gap_3()
            .rounded(px(t.radius))
            .border_1()
            .border_color(t.line)
            .bg(if t.glass { t.inset } else { t.panel })
            .child(
                row()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .text_color(t.text)
                            .child("Auto detect → Simplified Chinese"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.muted)
                            .child(format!("{size:.0} px")),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .gap_4()
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(div().text_xs().text_color(t.muted).child("Original"))
                            .child(subtitle_text("Please keep <i>formatting</i> intact.")),
                    )
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(div().text_xs().text_color(t.muted).child("Translation"))
                            .child(subtitle_text("译文保留时间轴、标点与换行。")),
                    ),
            )
            .child(
                div()
                    .font_family(p.mono_font_family().unwrap_or("monospace").to_owned())
                    .text_xs()
                    .text_color(t.muted)
                    .child("00:00:12,000  →  00:00:14,500"),
            );

        let font_rows = vec![
            sl::row_shell(
                t,
                "Interface font",
                Some("Menus, labels and panels. System default uses GPUI system UI font."),
                div().w(px(230.)).child(self.choice(
                    cx,
                    "ui-font",
                    &ui_current,
                    ui_font_choices,
                    |v, value, cx| {
                        v.prefs.ui_font = unlabelled_choice_label(&value, "System default");
                        v.apply_pref_change(cx);
                    },
                )),
            ),
            sl::row_shell(
                t,
                "Subtitle font",
                Some("Original and Translation text. Timecodes use monospace below."),
                div().w(px(230.)).child(self.choice(
                    cx,
                    "subtitle-font",
                    &sub_current,
                    sub_font_choices,
                    |v, value, cx| {
                        v.prefs.subtitle_font = unlabelled_choice_label(&value, "Follow interface");
                        v.apply_pref_change(cx);
                    },
                )),
            ),
            sl::row_shell(
                t,
                "Timecode font",
                Some("Timecodes in the subtitle table."),
                div().w(px(230.)).child(self.choice(
                    cx,
                    "mono-font",
                    &mono_current,
                    mono_choices,
                    |v, value, cx| {
                        v.prefs.mono_font = unlabelled_choice_label(&value, "Monospace default");
                        v.apply_pref_change(cx);
                    },
                )),
            ),
        ];
        let size_rows = vec![
            sl::row_shell(
                t,
                "Interface text scale",
                Some("Scales interface labels and rem spacing (80% to 130%)."),
                sl::stepper(
                    t,
                    "font-scale",
                    format!("{}%", p.font_scale),
                    self.idle(),
                    cx,
                    |v, delta, w, cx| {
                        let next =
                            (i32::from(v.prefs.font_scale) + delta * 5).clamp(80, 130) as u16;
                        v.prefs.font_scale = next;
                        v.save_appearance(w, cx);
                    },
                ),
            ),
            sl::row_shell(
                t,
                "Subtitle font size",
                Some("Font size in pixels for Original and Translation text."),
                sl::stepper(
                    t,
                    "subtitle-size",
                    format!("{} px", p.subtitle_size),
                    self.idle(),
                    cx,
                    |v, delta, w, cx| {
                        v.prefs.subtitle_size =
                            (i32::from(v.prefs.subtitle_size) + delta).clamp(12, 24) as u8;
                        v.save_appearance(w, cx);
                    },
                ),
            ),
        ];
        sl::page_frame(
            t,
            "Typography",
            "Fonts and text sizes. Choices apply immediately to the interface and subtitles.",
            "typography-scroll",
            column()
                .flex()
                .flex_col()
                .w_full()
                .child(preview)
                .child(sl::page_groups(
                    t,
                    vec![
                        sl::group(
                            t,
                            "Fonts",
                            Some("Installed system font families."),
                            font_rows,
                        ),
                        sl::group(t, "Sizes", None, size_rows),
                    ],
                )),
            p.page_max_width(),
            None,
            None,
        )
    }

    pub(super) fn interaction_panel(&self, cx: &Context<Self>) -> Div {
        use crate::views::settings::layout as sl;
        let t = self.theme;
        let p = &self.prefs;
        let lang_current = if p.language == "zh" {
            "简体中文"
        } else {
            "English"
        };
        let lang_control = sl::segmented(
            t,
            "ui-language",
            vec!["English".into(), "简体中文".into()],
            lang_current,
            true,
            cx,
            |v, value, cx| {
                v.prefs.language = if value == "简体中文" { "zh" } else { "en" }.into();
                v.apply_pref_change(cx);
            },
        );
        let pace_label = match p.pace.as_str() {
            "quick" => "Quick",
            "slow" => "Slow",
            _ => "Standard",
        };
        let pace_control = sl::segmented(
            t,
            "motion-pace",
            vec!["Quick".into(), "Standard".into(), "Slow".into()],
            pace_label,
            p.motion,
            cx,
            |v, value, cx| {
                v.prefs.pace = match value.as_str() {
                    "Quick" => "quick",
                    "Slow" => "slow",
                    _ => "base",
                }
                .into();
                v.apply_pref_change(cx);
            },
        );
        let row_label = match p.row_size.as_str() {
            "compact" => "Compact",
            "spacious" => "Spacious",
            _ => "Regular",
        };
        let row_control = sl::segmented(
            t,
            "row-density",
            vec!["Compact".into(), "Regular".into(), "Spacious".into()],
            row_label,
            true,
            cx,
            |v, value, cx| {
                v.prefs.row_size = match value.as_str() {
                    "Compact" => "compact",
                    "Spacious" => "spacious",
                    _ => "regular",
                }
                .into();
                v.apply_pref_change(cx);
            },
        );
        let width_label = if p.page_width == "wide" {
            "Wide"
        } else {
            "Centered"
        };
        let width_control = sl::segmented(
            t,
            "page-width",
            vec!["Centered".into(), "Wide".into()],
            width_label,
            true,
            cx,
            |v, value, cx| {
                v.prefs.page_width = if value == "Wide" { "wide" } else { "centered" }.into();
                v.apply_pref_change(cx);
            },
        );
        let motion_switch = switch(t, "motion", p.motion, p.motion)
            .cursor_pointer()
            .on_click(cx.listener(|v, _, w, cx| {
                v.prefs.motion = !v.prefs.motion;
                v.save_appearance(w, cx);
            }));
        let groups = vec![
            sl::group(
                t,
                self.tr("Language", "语言"),
                Some(self.tr(
                    "Choose the interface display language. Applies immediately and is saved.",
                    "选择界面显示语言，立即生效并自动保存。",
                )),
                vec![sl::row_shell(
                    t,
                    self.tr("Language", "语言"),
                    Some(self.tr(
                        "English or Simplified Chinese.",
                        "可选 English（英语）或简体中文。",
                    )),
                    lang_control,
                )],
            ),
            sl::group(
                t,
                self.tr("Motion", "动效"),
                Some(self.tr(
                    "System reduce-motion always overrides these settings.",
                    "系统“减少动态效果”设置始终优先于此处选项。",
                )),
                vec![
                    sl::row_shell(
                        t,
                        self.tr("Animations", "动画效果"),
                        Some(self.tr(
                            "Slide panels and fade in menus.",
                            "面板滑动与菜单淡入动画。",
                        )),
                        motion_switch,
                    ),
                    sl::row_shell(
                        t,
                        self.tr("Motion pace", "动效速度"),
                        Some(self.tr(
                            "Transition duration multipliers: Quick 0.6x, Standard 1x, Slow 1.6x.",
                            "过渡时长倍率：快速 0.6x，标准 1x，缓慢 1.6x。",
                        )),
                        pace_control,
                    ),
                ],
            ),
            sl::group(
                t,
                self.tr("Layout", "布局"),
                None,
                vec![
                    sl::row_shell(
                        t,
                        self.tr("Row density", "行密度"),
                        Some(self.tr(
                            "Density of buttons, file trees and settings rows.",
                            "按钮、文件树和设置行的紧凑程度。",
                        )),
                        row_control,
                    ),
                    sl::row_shell(
                        t,
                        self.tr("Settings column width", "设置栏宽度"),
                        Some(self.tr(
                            "Maximum width of settings content on wide windows.",
                            "宽窗口下设置内容的最大宽度。",
                        )),
                        width_control,
                    ),
                ],
            ),
        ];
        sl::page_frame(
            t,
            self.tr("Interaction", "交互"),
            self.tr(
                "Language, motion, row density and layout. Changes apply immediately.",
                "界面语言、动效、行密度和布局。更改立即生效。",
            ),
            "interaction-scroll",
            sl::page_groups(t, groups),
            p.page_max_width(),
            Some(self.reset_button(cx)),
            None,
        )
    }
}

#[test]
fn slider_preserves_intermediate_values() {
    assert_eq!(percent(186., 20., 200.), 83);
    assert_eq!(percent(-1., 20., 200.), 0);
    assert_eq!(percent(300., 20., 200.), 100);
    assert_eq!(percent(70., 20., 200.), 25);
}

#[test]
fn reveal_spring_converges_and_reverses_continuously() {
    let mut reveal = Reveal::default();
    let start = Instant::now();
    assert!(!reveal.step(false, true, false, 1., start));
    assert_eq!(reveal.state.position, 0.);

    let mut now = start;
    assert!(reveal.step(true, true, false, 1., now));
    for _ in 0..8 {
        now += Duration::from_millis(16);
        reveal.step(true, true, false, 1., now);
    }
    let peak_before_reverse = reveal.state.position;
    assert!(peak_before_reverse > 0.1 && peak_before_reverse < 0.95);
    let velocity = reveal.state.velocity;
    assert!(velocity > 0.);

    now += Duration::from_millis(16);
    assert!(reveal.step(false, true, false, 1., now));
    assert!(reveal.state.position <= peak_before_reverse + 1e-4);
    assert!(reveal.state.velocity < velocity);
    for _ in 0..200 {
        if !reveal.step(false, true, false, 1., now) {
            break;
        }
        now += Duration::from_millis(16);
    }
    assert_eq!(reveal.state.position, 0.);
    assert_eq!(reveal.state.velocity, 0.);
}

#[test]
fn reveal_spring_exits_faster_than_enters() {
    fn settle_steps(target_open: bool, pace: f32) -> usize {
        let mut reveal = Reveal::default();
        let start = Instant::now();
        if !target_open {
            let mut t = start;
            for _ in 0..200 {
                if !reveal.step(true, true, false, pace, t) {
                    break;
                }
                t += Duration::from_millis(16);
            }
        }
        let mut now = start + Duration::from_secs(10);
        let mut steps = 0;
        while reveal.step(target_open, true, false, pace, now) && steps < 500 {
            steps += 1;
            now += Duration::from_millis(16);
        }
        steps
    }
    assert!(settle_steps(false, 1.) < settle_steps(true, 1.));
    assert!(settle_steps(true, 0.6) < settle_steps(true, 1.6));
}

#[test]
fn reveal_spring_honours_disabled_and_reduced_motion() {
    let mut reveal = Reveal::default();
    let now = Instant::now();
    assert!(reveal.step(true, true, false, 1., now));
    assert!(!reveal.step(true, true, true, 1., now));
    assert_eq!(reveal.state.position, 1.);
    assert!(!reveal.step(false, false, false, 1., now));
    assert_eq!(reveal.state.position, 0.);
}
