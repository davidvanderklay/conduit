//! The system's setting for less motion.

use gpui::{App, AppContext as _};

/// Pictures then appear at once, and GPUI holds its animations still.
pub fn follow_system(cx: &mut App) {
    let reduced = cx.background_spawn(async { is_reduced() });
    cx.spawn(async move |cx| {
        let reduced = reduced.await;
        cx.update(|cx| cx.set_reduce_motion(reduced));
    })
    .detach();
}

/// Desktops share it through the portal, under one of two names.
#[cfg(target_os = "linux")]
fn is_reduced() -> bool {
    use zbus::{blocking::Connection, zvariant::OwnedValue};
    let Ok(desktop) = Connection::session() else {
        return false;
    };
    let read = |group: &str, name: &str| {
        let reply = desktop.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Settings"),
            "ReadOne",
            &(group, name),
        );
        reply.ok()?.body().deserialize::<OwnedValue>().ok()
    };
    let reduced = read("org.freedesktop.appearance", "reduced-motion");
    let animations = read("org.gnome.desktop.interface", "enable-animations");
    reduced.and_then(|value| u32::try_from(value).ok()) == Some(1)
        || animations.and_then(|value| bool::try_from(value).ok()) == Some(false)
}

#[cfg(target_os = "macos")]
fn is_reduced() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(windows)]
fn is_reduced() -> bool {
    use windows::{
        Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        },
        core::BOOL,
    };
    let mut animations = BOOL(1);
    let answer = Some((&raw mut animations).cast());
    let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    // SAFETY: this setting is one `BOOL`.
    let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, answer, flags) };
    read.is_ok() && !animations.as_bool()
}
