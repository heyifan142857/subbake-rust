mod components;
mod state;
mod tasks;
mod theme;
mod views;

use std::path::PathBuf;

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

fn main() {
    let input = std::env::args_os().nth(1).map(PathBuf::from);
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let options = WindowOptions {
            app_id: Some("subbake".into()),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(800.), px(540.))),
            titlebar: Some(TitlebarOptions {
                title: Some("SubBake".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let window = cx.open_window(options, move |window, cx| {
            views::Workspace::create(input, window, cx)
        });
        cx.spawn(async move |cx| match window.await {
            Ok(_) => cx.update(|cx| cx.activate(true)),
            Err(error) => {
                eprintln!("Could not open SubBake: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}
