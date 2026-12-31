use crate::{components::button, theme::Theme, views::Workspace};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use std::rc::Rc;

pub(in crate::views) fn row_shell(
    t: Theme,
    title: &str,
    hint: Option<&str>,
    control: impl gpui::IntoElement,
) -> Div {
    div()
        .flex()
        .w_full()
        .min_w_0()
        .items_center()
        .justify_between()
        .gap_4()
        .min_h(px(t.setting_row_h))
        .py_1()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().text_sm().text_color(t.text).child(title.to_owned()))
                .when_some(hint, |d, text| {
                    d.child(div().text_xs().text_color(t.muted).child(text.to_owned()))
                }),
        )
        .child(div().flex_none().child(control))
}

pub(in crate::views) fn group<R: gpui::IntoElement>(
    t: Theme,
    title: &str,
    hint: Option<&str>,
    rows: Vec<R>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .flex_none()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .mb_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text)
                        .child(title.to_owned()),
                )
                .when_some(hint, |d, text| {
                    d.child(div().text_xs().text_color(t.muted).child(text.to_owned()))
                }),
        )
        .children(rows.into_iter().map(gpui::IntoElement::into_any_element))
}

pub(in crate::views) fn page_groups(t: Theme, groups: Vec<Div>) -> Div {
    let mut column = div().flex().flex_col().w_full();
    for (i, group) in groups.into_iter().enumerate() {
        if i > 0 {
            column = column.child(div().my_5().h(px(1.)).bg(t.line.opacity(0.75)));
        }
        column = column.child(group);
    }
    column
}

pub(in crate::views) fn segmented(
    t: Theme,
    id: &'static str,
    labels: Vec<String>,
    current: &str,
    enabled: bool,
    cx: &Context<Workspace>,
    change: impl Fn(&mut Workspace, String, &mut Context<Workspace>) + 'static,
) -> Div {
    let change = Rc::new(change);
    div()
        .flex()
        .flex_none()
        .p_1()
        .gap_1()
        .rounded(px(t.radius))
        .bg(t.raised)
        .border_1()
        .border_color(t.line)
        .when(!enabled, |r| r.opacity(0.5))
        .children(labels.into_iter().enumerate().map(|(ix, label)| {
            let active = label == current;
            let change = change.clone();
            let label_for_click = label.clone();
            div()
                .id((id, ix))
                .flex()
                .h(px(28.))
                .min_w(px(56.))
                .px_2()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px((t.radius - 2.).max(0.)))
                .text_xs()
                .when(active, |b| b.font_weight(FontWeight::MEDIUM))
                .text_color(if active { t.accent } else { t.muted })
                .when(active, |b| b.bg(t.tint))
                .when(enabled, |b| {
                    b.cursor_pointer()
                        .hover(move |s| {
                            s.bg(if active {
                                t.tint
                            } else {
                                t.raised.opacity(0.85)
                            })
                        })
                        .on_click(cx.listener(move |v, _, _, cx| {
                            change(v, label_for_click.clone(), cx);
                        }))
                })
                .child(label)
        }))
}

pub(in crate::views) fn stepper(
    t: Theme,
    id: &'static str,
    value_text: String,
    enabled: bool,
    cx: &Context<Workspace>,
    step: impl Fn(&mut Workspace, i32, &mut Window, &mut Context<Workspace>) + 'static,
) -> Div {
    let step = Rc::new(step);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .child({
            let step = step.clone();
            button(t, (id, 0usize), "−", enabled)
                .size(px(28.))
                .px_0()
                .on_click(cx.listener(move |v, _, w, cx| step(v, -1, w, cx)))
        })
        .child(
            div()
                .w(px(68.))
                .flex_none()
                .text_center()
                .text_sm()
                .text_color(t.text)
                .child(value_text),
        )
        .child({
            button(t, (id, 1usize), "+", enabled)
                .size(px(28.))
                .px_0()
                .on_click(cx.listener(move |v, _, w, cx| step(v, 1, w, cx)))
        })
}

pub(in crate::views) fn rows_container<R: gpui::IntoElement>(rows: Vec<R>) -> Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .children(rows.into_iter().map(gpui::IntoElement::into_any_element))
}

#[allow(clippy::too_many_arguments)]
pub(in crate::views) fn page_frame(
    t: Theme,
    title: &str,
    hint: &str,
    scroll_id: &'static str,
    content: Div,
    max_width: f32,
    trailing: Option<gpui::AnyElement>,
    footer: Option<Div>,
) -> Div {
    let header = div()
        .flex_none()
        .px_6()
        .pt_5()
        .pb_4()
        .border_b_1()
        .border_color(t.line)
        .child(
            div()
                .flex()
                .w_full()
                .max_w(px(max_width))
                .mx_auto()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text)
                                .child(title.to_owned()),
                        )
                        .child(div().text_sm().text_color(t.muted).child(hint.to_owned())),
                )
                .when_some(trailing, |d, trailing| {
                    d.child(div().flex_none().child(trailing))
                }),
        );
    let scroll = div()
        .id(scroll_id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .child(
            div()
                .w_full()
                .px_6()
                .py_5()
                .child(div().w_full().max_w(px(max_width)).mx_auto().child(content)),
        );
    let mut outer = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .h_full()
        .bg(t.bg)
        .child(header)
        .child(scroll);
    if let Some(footer) = footer {
        outer = outer.child(
            div()
                .flex_none()
                .px_6()
                .py_3()
                .border_t_1()
                .border_color(t.line)
                .child(div().w_full().max_w(px(max_width)).mx_auto().child(footer)),
        );
    }
    outer
}
