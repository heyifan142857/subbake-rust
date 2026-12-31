pub mod input;
use crate::theme::Theme;
use gpui::{
    AnimationExt, Div, ElementId, FontWeight, Pixels, SharedString, SpringAnimation, SpringConfig,
    Stateful, div, prelude::*, px,
};

pub fn row() -> Div {
    div().flex().items_center()
}
pub fn column() -> Div {
    div().flex().flex_col()
}

fn base_button(
    t: Theme,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    row()
        .id(id)
        .justify_center()
        .px_3()
        .h(px(t.control_h))
        .rounded(px(t.radius))
        .flex_none()
        .border_1()
        .border_color(t.line)
        .bg(t.raised)
        .text_sm()
        .text_color(t.text)
        .font_weight(FontWeight::MEDIUM)
        .child(label.into())
        .when(enabled, |b| b.cursor_pointer())
        .when(!enabled, |b| b.opacity(0.45))
}

pub fn button(
    t: Theme,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    base_button(t, id, label, enabled).when(enabled, |b| {
        b.hover(move |s| {
            s.bg(t.tint.opacity(0.55))
                .border_color(t.accent.opacity(0.65))
        })
        .active(|s| s.bg(t.tint).border_color(t.accent))
    })
}

pub fn primary(t: Theme, id: &'static str, label: &'static str, enabled: bool) -> Stateful<Div> {
    base_button(t, id, label, enabled)
        .bg(t.accent)
        .border_color(t.accent)
        .text_color(primary_foreground(t))
        .when(enabled, |b| {
            b.hover(move |s| s.bg(t.accent.opacity(0.9)).border_color(t.accent))
                .active(|s| s.bg(t.accent.opacity(0.82)))
        })
}

pub fn primary_foreground(t: Theme) -> gpui::Hsla {
    t.on_accent
}

pub fn switch(t: Theme, id: impl Into<ElementId>, checked: bool, animate: bool) -> Stateful<Div> {
    let id: ElementId = id.into();
    let left = if checked { px(19.) } else { px(3.) };
    let track = div()
        .id(id.clone())
        .relative()
        .w(px(36.))
        .h(px(20.))
        .flex_none()
        .rounded_full()
        .bg(if checked { t.accent } else { t.line });
    let knob = div()
        .absolute()
        .top(px(3.))
        .left(left)
        .size(px(14.))
        .rounded_full()
        .bg(t.panel);
    let knob = if animate {
        knob.with_spring(
            id,
            SpringAnimation::new(SpringConfig::new(360., 38., 1.)).to(left),
            |el, position: Pixels| el.left(position),
        )
        .into_any_element()
    } else {
        knob.into_any_element()
    };
    track.child(knob)
}

pub fn icon(name: &str, color: gpui::Hsla) -> gpui::Svg {
    let path = match name {
        "eye" => "M2 12Q12 -3 22 12Q12 27 2 12ZM9 12A3 3 0 1 1 15 12A3 3 0 1 1 9 12",
        "eye-off" => {
            "M3 3L21 21M6 6.5Q4 8 2 12Q8 21 16 18.5M10 5Q17 4 22 12Q21 14 19 16M9 9A4 4 0 0 0 15 15"
        }
        "undo" => "M9 5L3 11L9 17M3 11H14Q21 11 21 19",
        "play" => "M6 4L20 12L6 20Z",
        "stop" => "M5 5H19V19H5Z",
        "tree" => "M4 3H20Q22 3 22 5V19Q22 21 20 21H4Q2 21 2 19V5Q2 3 4 3ZM9 3V21",
        "terminal" => {
            "M4 3H20Q22 3 22 5V19Q22 21 20 21H4Q2 21 2 19V5Q2 3 4 3ZM6 8L10 12L6 16M13 16H18"
        }
        "trash" => "M4 6H20M9 6V3H15V6M6 6L7 21H17L18 6M10 10V17M14 10V17",
        "split-right" => "M3 4H21V20H3ZM12 4V20",
        "split-down" => "M3 4H21V20H3ZM3 12H21",
        "copy" => "M8 8H21V21H8ZM4 16H3V3H16V4",
        "minimize" => "M5 12H19",
        "maximize" => "M5 5H19V19H5Z",
        "restore" => "M4 9H15V20H4ZM9 9V4H20V15H15",
        "close" => "M5 5L19 19M5 19L19 5",
        "search" => "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21",
        "folder" => "M2 18V6Q2 4 4 4H9L12 7H20Q22 7 22 9V10H6L2 19H19L22 11",
        "gear" => {
            "M9 3L10 1H14L15 4L18 5L21 5L23 9L21 11V14L23 16L21 20L18 19L15 21L14 23H10L9 20L6 19L3 20L1 16L3 14V10L1 8L3 4L6 5Z M16 12A4 4 0 1 1 8 12A4 4 0 1 1 16 12"
        }
        "menu" => "M3 6H21M3 12H21M3 18H21",
        "server" => "M3 4H21V10H3ZM3 14H21V20H3ZM6 7H8M6 17H8",
        "info" => "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M12 11V17M12 7V7.3",
        "user" => "M16 8A4 4 0 1 1 8 8A4 4 0 1 1 16 8M4 21Q4 15 12 15Q20 15 20 21",
        "expand" => "M9 5L16 12L9 19",
        "collapse" => "M15 5L8 12L15 19",
        "chevron-up" => "M6 15L12 9L18 15",
        "down" => "M6 9L12 15L18 9",
        "arrow" => "M3 12H21M15 6L21 12L15 18",
        "opts" => {
            "M3 7H8M12 7H21M3 17H14M18 17H21M12 7A2 2 0 1 1 8 7A2 2 0 1 1 12 7M18 17A2 2 0 1 1 14 17A2 2 0 1 1 18 17"
        }
        "cc" => {
            "M4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18V6Q2 4 4 4M6 11H9M13 11H18M6 15H14M17 15H18"
        }
        "warn" => "M11 4Q12 2 13 4L22 19Q23 21 21 21H3Q1 21 2 19ZM12 9V14M12 17V17.2",
        "x" => "M6 6L18 18M6 18L18 6",
        "file" => "M5 2H14L20 8V22H5ZM14 2V8H20M9 13H16M9 17H14",
        "check" => "M4 12L9 17L20 6",
        "star" => "M10 4Q11 13 20 14Q11 15 10 23Q9 15 1 14Q9 13 10 4ZM19 1V8M15.5 4.5H22.5",
        "plus" => "M5 12H19M12 5V19",
        "up" => "M12 19V5M5 12L12 5L19 12",
        "hist" => "M3 5V11H9M3 11A9 9 0 1 1 5 18M12 7V12L16 14",
        _ => unreachable!("unknown icon {name}"),
    };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    gpui::svg()
        .data(data.as_bytes())
        .size(px(18.))
        .flex_none()
        .text_color(color)
}

pub fn tool_base(t: Theme, id: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .gap_2()
        .px_2()
        .h(px(t.control_h))
        .rounded(px(t.radius))
        .cursor_pointer()
}

pub fn tool(t: Theme, id: &'static str) -> Stateful<Div> {
    tool_base(t, id)
        .hover(move |s| s.bg(t.raised))
        .active(|s| s.bg(t.tint))
}
