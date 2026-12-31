use super::*;
use gpui::{CursorStyle, MouseButton, ResizeEdge};

impl Workspace {
    pub(super) fn controls(&self, window: &Window, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let zoom = if window.is_maximized() || window.is_fullscreen() {
            "restore"
        } else {
            "maximize"
        };
        let mut controls = row().gap_1().flex_none();
        for id in ["minimize", zoom, "close"] {
            controls = controls.child(
                row()
                    .id(id)
                    .justify_center()
                    .size(px(28.))
                    .rounded(px(t.radius))
                    .hover(move |b| {
                        b.bg(if id == "close" {
                            t.danger.opacity(0.22)
                        } else {
                            t.text.opacity(0.10)
                        })
                    })
                    .child(icon(id, t.muted).size(px(15.)))
                    .on_click(cx.listener(move |v, _, window, cx| match id {
                        "minimize" => window.minimize_window(),
                        "close" => {
                            if v.should_close(cx) {
                                window.remove_window()
                            }
                        }
                        _ => toggle_zoom(window),
                    })),
            );
        }
        controls
    }
}

// Thin client-side resize targets keep the title bar and panel handles independent.
pub(super) fn borders(mut root: Div) -> Div {
    use ResizeEdge::*;
    for edge in [
        Top,
        Right,
        Bottom,
        Left,
        TopLeft,
        TopRight,
        BottomLeft,
        BottomRight,
    ] {
        let handle = div().absolute().occlude().size(px(8.));
        let (handle, cursor) = match edge {
            Top => (handle.top_0().w_full().h(px(4.)), CursorStyle::ResizeUpDown),
            Right => (
                handle.right_0().h_full().w(px(4.)),
                CursorStyle::ResizeLeftRight,
            ),
            Bottom => (
                handle.bottom_0().w_full().h(px(4.)),
                CursorStyle::ResizeUpDown,
            ),
            Left => (
                handle.left_0().h_full().w(px(4.)),
                CursorStyle::ResizeLeftRight,
            ),
            TopLeft => (handle.top_0().left_0(), CursorStyle::ResizeUpLeftDownRight),
            TopRight => (handle.top_0().right_0(), CursorStyle::ResizeUpRightDownLeft),
            BottomLeft => (
                handle.bottom_0().left_0(),
                CursorStyle::ResizeUpRightDownLeft,
            ),
            BottomRight => (
                handle.bottom_0().right_0(),
                CursorStyle::ResizeUpLeftDownRight,
            ),
        };
        root = root.child(handle.cursor(cursor).on_mouse_down(
            MouseButton::Left,
            move |_, w, cx| {
                cx.stop_propagation();
                w.start_window_resize(edge)
            },
        ));
    }
    root
}

pub(super) fn toggle_zoom(window: &Window) {
    if window.is_fullscreen() {
        window.toggle_fullscreen()
    } else {
        window.zoom_window()
    }
}
