use gpui_kit::{
    App, Bounds, Window, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};
#[cfg(any(feature = "capture", not(feature = "pilot")))]
use std::{ffi::OsString, io::Write, process::ExitCode};

/// Sets up what every window needs. The app ends when its last window closes.
pub fn prepare(cx: &mut App) {
    gpui_kit::init(cx);
    #[cfg(target_os = "macos")]
    tell_focus();
    Theme::change(ThemeMode::Dark, None, cx);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit()
        }
    })
    .detach();
}

/// Lets screen readers find the focused row. macOS asks the window for it, but GPUI keeps that answer
/// in the view behind the one with the keyboard.
#[cfg(target_os = "macos")]
fn tell_focus() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: GPUI registers its window class before `main`, and this code is never unloaded.
    ONCE.call_once(|| unsafe {
        accesskit_macos::add_focus_forwarder_to_window_class("GPUIWindow")
    });
}

/// Gives a new window the keyboard. GPUI on macOS focuses a window before screen readers can hear
/// about it, and then says that nothing in it has focus until it's left and entered again.
pub fn take_focus(w: &Window) {
    if cfg!(target_os = "macos") {
        w.activate_window()
    }
}

/// The sample builds have no saved workspace for a command to open.
#[cfg(any(feature = "capture", not(feature = "pilot")))]
pub fn launch(
    args: impl Iterator<Item = OsString>,
    mut errors: impl Write,
    start: impl FnOnce(),
) -> ExitCode {
    for arg in args {
        if arg == "--canopy-open" || arg.as_encoded_bytes().starts_with(b"--canopy-open=") {
            let _ = writeln!(errors, "Use Electron for --canopy-open.");
            return ExitCode::from(2);
        }
    }
    start();
    ExitCode::SUCCESS
}

pub fn options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1000.), px(650.)), cx);
    WindowOptions {
        #[cfg(all(target_os = "linux", feature = "pilot"))]
        app_id: Some("app.canopy.native".into()),
        #[cfg(all(target_os = "linux", feature = "pilot"))]
        titlebar: Some(gpui_kit::TitlebarOptions {
            title: Some("Canopy Pilot".into()),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(640.), px(380.)).min(&bounds.size)),
        // See `take_focus`.
        focus: cfg!(not(target_os = "macos")),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{ExitCode, WindowBounds, launch, options, px, size};
    use gpui_kit::{DisplayId, TestAppContext};

    #[test]
    fn refuse_electron_handoffs_before_startup() {
        for args in [
            vec!["--canopy-open"],
            vec!["--canopy-open", "private"],
            vec!["-psn_1", "--canopy-open=private"],
        ] {
            let mut errors = vec![];
            let result = launch(args.into_iter().map(Into::into), &mut errors, || {
                panic!("opened a window")
            });
            assert_eq!(result, ExitCode::from(2));
            assert_eq!(errors, b"Use Electron for --canopy-open.\n");
        }
        let mut started = 0;
        for _ in 0..2 {
            let mut errors = vec![];
            assert_eq!(
                launch(std::iter::empty(), &mut errors, || started += 1),
                ExitCode::SUCCESS
            );
            assert!(errors.is_empty());
        }
        assert_eq!(started, 2);
    }

    #[cfg(all(target_os = "macos", feature = "pilot"))]
    #[test]
    fn macos_asks_the_view_behind_the_keyboard_for_focus() {
        use objc2::{runtime::AnyClass, sel};
        let answer = |class| {
            let class = AnyClass::get(class).unwrap();
            let method = class.instance_method(sel!(accessibilityFocusedUIElement));
            method.unwrap().implementation() as usize
        };
        super::tell_focus();
        super::tell_focus();
        assert_ne!(answer(c"GPUIWindow"), answer(c"NSWindow"));
    }

    #[gpui_kit::test]
    fn launch_bounds_follow_current_display(cx: &mut TestAppContext) {
        let primary = cx.update(|cx| cx.primary_display().unwrap().id());
        let other = DisplayId::from(312);
        cx.simulate_display_added(other, None);
        cx.simulate_display_removed(primary);
        cx.update(|cx| {
            let display = cx.primary_display().unwrap();
            assert_eq!(display.id(), other);
            let area = display.visible_bounds();
            let opts = options(cx);
            let Some(WindowBounds::Windowed(b)) = opts.window_bounds else {
                panic!()
            };
            assert_eq!(b.center(), area.center());
            assert_eq!(b.size, size(px(1000.), px(650.)).min(&area.size));
            assert_eq!(
                opts.window_min_size,
                Some(size(px(640.), px(380.)).min(&b.size))
            );
        });
        cx.simulate_display_removed(other);
        cx.update(|cx| {
            let Some(WindowBounds::Windowed(b)) = options(cx).window_bounds else {
                panic!()
            };
            assert_eq!(b.size, size(px(1000.), px(650.)));
        });
    }
}
