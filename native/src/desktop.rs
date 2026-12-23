use gpui_kit::{
    App, Bounds, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};
#[cfg(any(feature = "capture", not(feature = "pilot")))]
use std::{ffi::OsString, io::Write, process::ExitCode};

/// Sets up what every window needs. The app ends when its last window closes.
pub fn prepare(cx: &mut App) {
    gpui_kit::init(cx);
    Theme::change(ThemeMode::Dark, None, cx);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit()
        }
    })
    .detach();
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
