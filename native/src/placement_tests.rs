use super::{Placement, fit, fs};
use crate::profile::tests::Home;
use gpui_kit::{App, Bounds, Pixels, TestAppContext, WindowBounds, WindowOptions, point, px, size};

fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

fn opened(placement: &Placement, cx: &App) -> Option<(Option<u64>, WindowBounds)> {
    let mut options = WindowOptions::default();
    options.window_min_size = Some(size(px(640.), px(380.)));
    placement.apply(&mut options, cx);
    Some((options.display_id.map(u64::from), options.window_bounds?))
}

#[test]
fn a_window_is_moved_and_shrunk_until_it_is_visible() {
    let screen = area(0., 25., 1440., 875.);
    let least = size(px(640.), px(380.));
    for (saved, expected) in [
        (area(100., 100., 800., 600.), area(100., 100., 800., 600.)),
        (area(1400., 880., 800., 600.), area(640., 300., 800., 600.)),
        (area(-3000., -900., 800., 600.), area(0., 25., 800., 600.)),
        (area(50., 50., 4000., 3000.), screen),
        (area(100., 100., 5., 5.), area(100., 100., 640., 380.)),
    ] {
        assert_eq!(fit(saved, px(0.), screen, least), expected, "{saved:?}");
    }
    let small = area(0., 0., 500., 300.);
    assert_eq!(fit(area(9., 9., 800., 600.), px(0.), small, least), small);
    // The title bar comes on top of the content.
    for (saved, expected) in [
        (area(100., 100., 800., 600.), area(100., 100., 800., 600.)),
        (area(1400., 880., 800., 600.), area(640., 268., 800., 600.)),
        (area(50., 50., 4000., 3000.), area(0., 25., 1440., 843.)),
    ] {
        assert_eq!(fit(saved, px(32.), screen, least), expected, "{saved:?}");
    }
}

#[gpui_kit::test]
fn a_missing_or_damaged_file_means_the_default_window(cx: &mut TestAppContext) {
    let home = Home::new();
    let profile = home.isolated("one");
    let place = r#"{"display":null,"x":1,"y":2,"width":700,"height":500,"maximized":false}"#;
    cx.update(|cx| {
        assert!(opened(&Placement::load(&profile), cx).is_none());
        let damaged = [
            "",
            "null",
            "{}",
            &place[..40],
            &place.replace("700", "0"),
            &place.replace("500", "-5"),
            &place.replace("700", "1e999"),
            &place.replace("700", "\"700\""),
            &place.replace("}", r#","title_bar":-32}"#),
        ];
        for text in damaged {
            fs::write(profile.window(), text).unwrap();
            let mut placement = Placement::load(&profile);
            assert!(opened(&placement, cx).is_none(), "{text}");
            placement.record(None, area(1., 2., 700., 500.), false);
            assert!(opened(&Placement::load(&profile), cx).is_some(), "{text}");
        }
        fs::remove_file(profile.window()).unwrap();
        fs::create_dir(profile.window()).unwrap();
        let mut placement = Placement::load(&profile);
        assert!(opened(&placement, cx).is_none());
        placement.record(None, area(1., 2., 700., 500.), false);
        assert!(profile.window().is_dir());
    });
}

#[gpui_kit::test]
fn a_window_opens_on_its_own_display_or_the_main_one(cx: &mut TestAppContext) {
    let home = Home::new();
    let profile = home.isolated("one");
    cx.update(|cx| {
        let main = cx.primary_display().unwrap();
        let name = main.uuid().ok().map(|id| id.to_string());
        for (display, x) in [
            (name, 40.),
            (Some("gone".into()), 90_000.),
            (None, -90_000.),
        ] {
            Placement::load(&profile).record(display, area(x, 60., 700., 500.), false);
            let (id, bounds) = opened(&Placement::load(&profile), cx).unwrap();
            assert_eq!(id, Some(u64::from(main.id())));
            let WindowBounds::Windowed(bounds) = bounds else {
                panic!("not an ordinary window")
            };
            assert_eq!(bounds.size, size(px(700.), px(500.)));
            assert_eq!(bounds.intersect(&main.visible_bounds()), bounds);
            assert_eq!(bounds.origin.x == px(40.), x == 40.);
        }
        let area_of_main = main.visible_bounds();
        let mut placement = Placement::load(&profile);
        placement.title_bar = px(32.);
        placement.record(None, area(40., 90_000., 700., 532.), false);
        let (_, bounds) = opened(&Placement::load(&profile), cx).unwrap();
        assert_eq!(bounds.get_bounds().bottom(), area_of_main.bottom() - px(32.));
    });
}

#[gpui_kit::test]
fn a_maximized_window_in_full_screen_keeps_the_size_it_returns_to(cx: &mut TestAppContext) {
    let home = Home::new();
    let profile = home.isolated("one");
    cx.update(|cx| {
        let mut placement = Placement::load(&profile);
        let (ordinary, whole) = (area(30., 40., 700., 500.), area(0., 0., 1900., 1000.));
        let mut see = |now, maximized| {
            let (bounds, maximized) = placement.state(now, maximized);
            placement.record(None, bounds, maximized);
            opened(&Placement::load(&profile), cx).unwrap().1
        };
        see(WindowBounds::Windowed(ordinary), false);
        let full = see(WindowBounds::Fullscreen(ordinary), false);
        assert_eq!(full, WindowBounds::Windowed(ordinary));
        see(WindowBounds::Windowed(whole), true);
        let full = see(WindowBounds::Fullscreen(whole), false);
        assert_eq!(full, WindowBounds::Maximized(ordinary));
    });
}

#[gpui_kit::test]
fn a_window_maximized_before_any_save_returns_to_its_first_size(cx: &mut TestAppContext) {
    let home = Home::new();
    let profile = home.isolated("one");
    cx.update(|cx| {
        let mut placement = Placement::load(&profile);
        // It was never seen at any other size, so there is nothing true to save.
        placement.record(None, area(0., 0., 1900., 1000.), true);
        assert!(!profile.window().exists());
        placement.opened = Some(area(30., 40., 700., 500.));
        placement.record(None, area(0., 0., 1900., 1000.), true);
        let (_, bounds) = opened(&Placement::load(&profile), cx).unwrap();
        assert_eq!(bounds, WindowBounds::Maximized(area(30., 40., 700., 500.)));
    });
}

#[gpui_kit::test]
fn a_new_window_notes_where_it_opened(cx: &mut TestAppContext) {
    let mut app = crate::account_window::harness::App::new(cx);
    let opened = app.placement().opened;
    assert_eq!(opened.unwrap().size, size(px(1000.), px(650.)));
}

#[gpui_kit::test]
fn a_maximized_window_keeps_the_size_it_returns_to(cx: &mut TestAppContext) {
    let home = Home::new();
    let profile = home.isolated("one");
    cx.update(|cx| {
        let mut placement = Placement::load(&profile);
        placement.record(None, area(30., 40., 700., 500.), false);
        placement.record(None, area(0., 0., 1900., 1000.), true);
        let (_, bounds) = opened(&Placement::load(&profile), cx).unwrap();
        assert_eq!(bounds, WindowBounds::Maximized(area(30., 40., 700., 500.)));
        placement.record(None, area(5., 6., 800., 600.), false);
        let (_, bounds) = opened(&Placement::load(&profile), cx).unwrap();
        assert_eq!(bounds, WindowBounds::Windowed(area(5., 6., 800., 600.)));
    });
}

#[gpui_kit::test]
fn a_window_with_a_title_bar_reopens_at_the_same_height(cx: &mut TestAppContext) {
    let home = Home::new();
    let profile = home.isolated("one");
    cx.update(|cx| {
        let mut height = px(500.);
        for _ in 0..3 {
            let mut placement = Placement::load(&profile);
            placement.title_bar = px(32.);
            placement.record(None, area(30., 40., 700., height.into()), false);
            placement.record(None, area(0., 0., 1900., 1000.), true);
            let (_, bounds) = opened(&Placement::load(&profile), cx).unwrap();
            height = bounds.get_bounds().size.height + px(32.);
        }
        assert_eq!(height, px(500.));
    });
}
