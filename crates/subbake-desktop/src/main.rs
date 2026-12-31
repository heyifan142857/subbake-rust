mod backdrop;
mod components;
mod css_theme;
mod locale;
mod preferences;
mod themes;
use subbake_runtime::{state, tasks};
mod terminal;
mod theme;
mod views;

use std::path::PathBuf;

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

fn main() {
    let input = std::env::args_os().nth(1).map(PathBuf::from);
    let prefs = preferences::Preferences::load();
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let options = WindowOptions {
            window_background: prefs.background(),
            window_decorations: Some(gpui::WindowDecorations::Client),
            app_id: Some("subbake".into()),
            window_bounds: Some(WindowBounds::Windowed(bounds)),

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
            views::Workspace::create(input, prefs, window, cx)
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
