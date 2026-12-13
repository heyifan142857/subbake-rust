pub mod input;
use crate::theme::Theme;
use gpui::{Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px, rgb};

pub fn row() -> Div {
    div().flex().items_center()
}
pub fn column() -> Div {
    div().flex().flex_col()
}

pub fn button(
    t: Theme,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    row()
        .id(id)
        .justify_center()
        .px_3()
        .h(px(34.))
        .rounded_md()
        .flex_none()
        .border_1()
        .border_color(t.line)
        .bg(t.raised)
        .text_sm()
        .text_color(t.text)
        .font_weight(FontWeight::MEDIUM)
        .child(label.into())
        .when(enabled, |b| {
            b.cursor_pointer()
                .hover(move |s| s.opacity(0.82).border_color(t.accent))
        })
        .when(!enabled, |b| b.opacity(0.45))
}

pub fn primary(t: Theme, id: &'static str, label: &'static str, enabled: bool) -> Stateful<Div> {
    button(t, id, label, enabled)
        .bg(t.accent)
        .border_color(t.accent)
        .text_color(rgb(if t.dark { 0x102b25 } else { 0xffffff }))
}
