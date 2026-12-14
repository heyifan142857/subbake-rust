use super::*;
use crate::preferences::{Corners, Material};
use std::{cell::Cell, rc::Rc, time::Instant};

#[derive(Default)]
pub(super) struct Reveal {
    value: f32,
    last: Option<Instant>,
}
impl Reveal {
    pub(super) fn update(&mut self, open: bool, animate: bool, w: &mut Window) -> f32 {
        let now = Instant::now();
        let step = if animate {
            self.last
                .map_or(1. / 60., |last| now.duration_since(last).as_secs_f32())
                / 0.19
        } else {
            1.
        };
        self.value = (self.value + if open { step } else { -step }).clamp(0., 1.);
        self.last = if self.value > 0. && self.value < 1. {
            w.request_animation_frame();
            Some(now)
        } else {
            None
        };
        self.value * (2. - self.value)
    }
}

fn sample(t: Theme) -> Div {
    let line = |width, color| div().w(px(width)).h(px(4.)).rounded_full().bg(color);
    column()
        .rounded_md()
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
impl Workspace {
    fn preview_opacity(&mut self, value: u8, w: &mut Window, cx: &mut Context<Self>) {
        if self.prefs.material == Material::Solid && value < 100 {
            self.prefs.material = Material::Transparent;
            w.set_background_appearance(self.prefs.background());
        }
        self.prefs.opacity = value;
        self.theme = Theme::from_preferences(&self.prefs);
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
    fn slider(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let value = if self.prefs.material == Material::Solid {
            100
        } else {
            self.prefs.opacity
        };
        let ratio = f32::from(value) / 100.;
        let bounds = Rc::new(Cell::new((0., 0.)));
        let measured = bounds.clone();
        let step = |id, label, delta| {
            button(t, id, label, true)
                .size(px(26.))
                .px_0()
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.preview_opacity(value.saturating_add_signed(delta).min(100), w, cx);
                    v.save_appearance(w, cx)
                }))
        };
        row()
            .gap_3()
            .child(step("lower", "−", -1))
            .child(
                row()
                    .relative()
                    .w(px(200.))
                    .h(px(28.))
                    .cursor_pointer()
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
                                .bg(t.accent),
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
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |v, e: &gpui::MouseDownEvent, w, cx| {
                            v.opacity_drag = Some(bounds.get());
                            v.slide(e.position.x.into(), w, cx);
                            cx.stop_propagation();
                        }),
                    ),
            )
            .child(step("higher", "+", 1))
            .child(
                div()
                    .w(px(42.))
                    .text_right()
                    .text_color(t.accent)
                    .child(format!("{value}%")),
            )
    }
    pub(super) fn appearance_panel(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let p = &self.prefs;
        let heading = |title: &'static str| {
            div()
                .mt_4()
                .mb_1()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.muted)
                .child(title)
        };
        let setting = |title: &'static str, hint: &'static str| {
            row().bg(t.panel).p_3().gap_3().justify_between().child(
                column()
                    .flex_1()
                    .gap_1()
                    .child(title)
                    .child(div().text_xs().text_color(t.muted).child(hint)),
            )
        };
        let group = || {
            column()
                .rounded_lg()
                .overflow_hidden()
                .gap_px()
                .bg(t.line)
                .border_1()
                .border_color(t.line)
        };
        let themes = row()
            .gap_3()
            .children([("Dark", true), ("Light", false)].map(|(label, dark)| {
                let active = dark == p.dark;
                column()
                    .id(label)
                    .flex_1()
                    .p_2()
                    .gap_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .border_1()
                    .border_color(if active { t.accent } else { t.line })
                    .bg(if active { t.tint } else { t.panel })
                    .hover(move |d| d.border_color(t.accent))
                    .child(sample(Theme::new(dark)))
                    .child(
                        row()
                            .justify_between()
                            .px_1()
                            .child(label)
                            .when(active, |d| d.child(icon("check", t.accent))),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.prefs.dark = dark;
                        v.save_appearance(w, cx)
                    }))
            }));
        let corners = |window: bool| {
            let selected = if window { p.corners } else { p.controls };
            row().gap_1().children(
                [Corners::Square, Corners::Soft, Corners::Round]
                    .into_iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let active = selected == c;
                        let color = if active { t.accent } else { t.muted };
                        row()
                            .id((if window { "window" } else { "controls" }, i))
                            .h(px(32.))
                            .w(px(94.))
                            .justify_center()
                            .gap_2()
                            .cursor_pointer()
                            .rounded_md()
                            .text_xs()
                            .text_color(color)
                            .when(active, |d| d.bg(t.tint))
                            .hover(move |d| d.bg(t.raised))
                            .child(
                                div()
                                    .w(px(24.))
                                    .h(px(16.))
                                    .border_color(color)
                                    .when(window, |d| {
                                        d.border_l_2().border_t_2().rounded_tl(px(c.radius()))
                                    })
                                    .when(!window, |d| d.border_1().rounded(px(c.radius()))),
                            )
                            .child(["Square", "Soft", "Round"][i])
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if window {
                                    v.prefs.corners = c
                                } else {
                                    v.prefs.controls = c
                                }
                                v.save_appearance(w, cx)
                            }))
                    }),
            )
        };
        let materials = row().gap_1().children(
            [
                ("Solid", Material::Solid),
                ("Transparent", Material::Transparent),
                ("Frosted", Material::Frosted),
            ]
            .map(|(label, m)| {
                tool(t, label)
                    .h(px(30.))
                    .text_xs()
                    .child(label)
                    .when(p.material == m, |d| d.bg(t.tint).text_color(t.accent))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.prefs.material = m;
                        if m != Material::Solid && v.prefs.opacity == 100 {
                            v.prefs.opacity = 86
                        }
                        v.save_appearance(w, cx)
                    }))
            }),
        );
        let motion = row()
            .id("motion")
            .w(px(36.))
            .h(px(21.))
            .p(px(3.))
            .rounded_full()
            .cursor_pointer()
            .bg(if p.motion { t.accent } else { t.line })
            .when(p.motion, |d| d.justify_end())
            .child(div().size(px(15.)).rounded_full().bg(t.panel))
            .on_click(cx.listener(|v, _, w, cx| {
                v.prefs.motion = !v.prefs.motion;
                v.save_appearance(w, cx)
            }));
        let body = column()
            .max_w(px(830.))
            .mx_auto()
            .p_6()
            .gap_1()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Appearance"),
            )
            .child(heading("THEME"))
            .child(themes)
            .child(heading("SHAPE"))
            .child(
                group()
                    .child(
                        setting("Window corners", "Visible on floating windows.")
                            .child(corners(true)),
                    )
                    .child(
                        setting("Control corners", "Buttons and input fields.")
                            .child(corners(false)),
                    ),
            )
            .child(heading("WINDOW"))
            .child(
                group()
                    .child(
                        setting(
                            "Material",
                            "Frosted uses blur when supported by your compositor.",
                        )
                        .child(materials),
                    )
                    .child(
                        setting("Background opacity", "Drag to preview or step by 1%.")
                            .child(self.slider(cx)),
                    )
                    .child(
                        setting("Panel animation", "Slide the Agent panel in and out.")
                            .child(motion),
                    ),
            )
            .child(heading("HISTORY"))
            .child(
                group().child(
                    setting("Recent files and folders", "Keep files on disk.").child(
                        button(t, "clear-recent", "Clear history", !p.recent.is_empty())
                            .h(px(28.))
                            .text_xs()
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.prefs.recent.clear();
                                v.save_appearance(w, cx)
                            })),
                    ),
                ),
            );
        column().flex_1().min_w_0().child(
            div()
                .id("appearance-scroll")
                .flex_1()
                .overflow_y_scroll()
                .child(body),
        )
    }
}
#[test]
fn slider_preserves_intermediate_values() {
    assert_eq!(percent(186., 20., 200.), 83);
    assert_eq!(percent(-1., 20., 200.), 0);
    assert_eq!(percent(300., 20., 200.), 100);
}
