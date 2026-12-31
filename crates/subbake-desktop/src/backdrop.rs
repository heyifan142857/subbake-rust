use crate::preferences::{Material, Preferences};
use std::sync::OnceLock;

pub fn window_blur_supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(detect_window_blur)
}

fn detect_window_blur() -> bool {
    if std::env::var_os("GPUI_HEADLESS").is_some() {
        return false;
    }
    if cfg!(target_os = "macos") {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
            return wayland_blur_supported();
        }
        return true;
    }
    #[allow(unreachable_code)]
    false
}

#[cfg(target_os = "linux")]
fn wayland_blur_supported() -> bool {
    use wayland_client::{
        Connection, Dispatch, QueueHandle, WEnum,
        globals::{GlobalListContents, registry_queue_init},
        protocol::wl_registry,
    };
    use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::{
        Event, ExtBackgroundEffectManagerV1,
    };

    struct Probe {
        ext_blur: bool,
    }
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Probe {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Probe {
        fn event(
            state: &mut Self,
            _: &ExtBackgroundEffectManagerV1,
            event: Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let Event::Capabilities { flags } = event {
                let bits = match flags {
                    WEnum::Value(c) => u32::from(c),
                    WEnum::Unknown(raw) => raw,
                };
                state.ext_blur = bits & 1 != 0;
            }
        }
    }

    let Ok(conn) = Connection::connect_to_env() else {
        return false;
    };
    let Ok((globals, mut queue)) = registry_queue_init::<Probe>(&conn) else {
        return false;
    };
    let has_kde = globals.contents().with_list(|list| {
        list.iter()
            .any(|g| g.interface == "org_kde_kwin_blur_manager")
    });
    if has_kde {
        return true;
    }
    let qh = queue.handle();
    let mut state = Probe { ext_blur: false };
    let Ok(manager) = globals.bind::<ExtBackgroundEffectManagerV1, Probe, ()>(&qh, 1..=1, ())
    else {
        return false;
    };
    if queue.roundtrip(&mut state).is_err() {
        return false;
    }
    manager.destroy();
    state.ext_blur
}

pub fn apply_x11_blur(window: &gpui::Window, prefs: &Preferences) {
    #[cfg(target_os = "linux")]
    apply_x11(window, prefs);
}

#[cfg(target_os = "linux")]
fn apply_x11(window: &gpui::Window, prefs: &Preferences) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::{
        protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode},
        wrapper::ConnectionExt as _,
    };

    let Ok(handle) = <gpui::Window as HasWindowHandle>::window_handle(window) else {
        return;
    };
    let xid = match handle.as_raw() {
        RawWindowHandle::Xlib(xlib) => xlib.window as u32,
        RawWindowHandle::Xcb(xcb) => xcb.window.get(),
        _ => return,
    };
    let frost = prefs.material == Material::Frosted && window_blur_supported();
    let w = (f32::from(window.viewport_size().width) * window.scale_factor())
        .round()
        .max(1.) as u32;
    let h = (f32::from(window.viewport_size().height) * window.scale_factor())
        .round()
        .max(1.) as u32;

    let Ok((conn, _)) = x11rb::rust_connection::RustConnection::connect(None) else {
        return;
    };
    let Ok(atom_reply) = conn.intern_atom(false, b"_KDE_NET_WM_BLUR_BEHIND_REGION") else {
        return;
    };
    let Ok(atom_reply) = atom_reply.reply() else {
        return;
    };
    let result = if frost {
        conn.change_property32(
            PropMode::REPLACE,
            xid,
            atom_reply.atom,
            AtomEnum::CARDINAL,
            &[0, 0, w, h],
        )
        .map_err(|e| e.to_string())
        .and_then(|cookie| cookie.check().map_err(|e| e.to_string()))
    } else {
        conn.delete_property(xid, atom_reply.atom)
            .map_err(|e| e.to_string())
            .and_then(|cookie| cookie.check().map_err(|e| e.to_string()))
    };
    if let Err(error) = result {
        eprintln!("X11 background blur hint update failed: {error}");
    }
}
