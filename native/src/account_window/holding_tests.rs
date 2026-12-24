//! Settings keeps the keyboard while it is open, and gives it back when it closes.

use super::{
    Accounts, Action,
    harness::{App, issue},
    leaving::Leaving,
};
use crate::settings::{self, OpenSettings, Settings, Theme};
use gpui_kit::{
    AppContext as _, Context, TestAppContext, VisualTestContext, Window, WindowAppearance, base::Root, component::WindowExt as _, px, size,
};

const OPEN: &str = "secondary-,";

/// Opens Settings before what `start` does can finish.
fn settings_first(
    app: &mut App,
    start: impl FnOnce(&mut Accounts, &mut Window, &mut Context<Accounts>),
) {
    app.update(|s, w, cx| {
        start(s, w, cx);
        w.dispatch_action(Box::new(OpenSettings), cx);
    });
    app.drawn();
    app.v.update(|w, cx| assert!(w.has_active_sheet(cx)));
}

/// Settings still has the keyboard after everything finished. Then closes it, in one of two ways.
fn use_and_close(app: &mut App, done: bool) {
    assert_eq!(app.screen().focused(), "System");
    let before = app.place();
    assert_eq!(app.press("s d n e down").focused(), "Light");
    let theme = app.v.update(|_, cx| cx.global::<Settings>().choices.theme);
    assert_eq!(theme, Theme::Light);
    assert_eq!(app.press(OPEN).focused(), "Light");
    assert_eq!(app.press("tab").focused(), "Default");
    assert_eq!(app.place(), before);
    if done {
        assert_eq!(app.press("shift-tab shift-tab").focused(), "Done");
    }
    let closed = app.press(if done { "enter" } else { "escape" });
    assert!(closed.named("Dialog", "Settings").is_none());
}

fn typed(app: &mut App) -> String {
    app.update(|s, _, cx| s.root.read(cx).value().to_string())
}

/// Tries both layouts and both ways out, each with an app of its own.
fn every_way(mut check: impl FnMut(&mut TestAppContext, f32, bool)) {
    for width in [640., 1000.] {
        for done in [false, true] {
            let mut cx = TestAppContext::single();
            check(&mut cx, width, done);
            cx.quit();
        }
    }
}

#[test]
fn accounts_that_load_leave_settings_the_keyboard() {
    every_way(|cx, width, done| {
        let mut app = App::starting(cx, &[]);
        app.v.simulate_resize(size(px(width), px(380.)));
        app.update(|s, w, cx| s.reload(w, cx));
        settings_first(&mut app, |s, _, _| assert!(s.pending));
        use_and_close(&mut app, done);
        assert_eq!(app.screen().focused(), "Issue key or URL");
        app.press("x");
        assert_eq!(typed(&mut app), "x");
    });
}

#[test]
fn a_tree_that_arrives_leaves_settings_the_keyboard() {
    every_way(|cx, width, done| {
        let mut app = App::new(cx);
        app.v.simulate_resize(size(px(width), px(380.)));
        settings_first(&mut app, |s, w, cx| {
            s.act(Action::Resume, w, cx);
            assert!(s.tree.is_none());
        });
        use_and_close(&mut app, done);
        app.press("r home");
        let top = app.place();
        app.press("down");
        assert_ne!(app.place(), top);
        app.press("/ x");
        assert!(app.desk(|desk, _, _| desk.capture().0[0].query.contains('x')));
    });
}

#[test]
fn a_save_that_ends_leaves_settings_the_keyboard() {
    every_way(|cx, width, done| {
        let mut app = App::with_tree(cx);
        app.press("r home");
        app.v.simulate_resize(size(px(width), px(380.)));
        app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
        settings_first(&mut app, |s, w, cx| {
            let tree = s.tree.clone().unwrap();
            tree.update(cx, |desk, cx| desk.save_draft(w, cx));
        });
        use_and_close(&mut app, done);
        assert!(app.shown().contains("Saved and verified"));
        let top = app.place();
        app.press("down");
        assert_ne!(app.place(), top);
    });
}

#[gpui_kit::test]
fn a_launch_that_opens_a_tree_leaves_settings_the_keyboard(cx: &mut TestAppContext) {
    let link = issue("alpha", "TEAM-20", "TEAM-22");
    let mut app = App::new(cx);
    settings_first(&mut app, |s, w, cx| {
        let arguments = vec![crate::handoff::SWITCH.into(), link];
        s.listen(arguments, async_channel::bounded(1).1, w, cx);
        s.advance(w, cx);
        assert!(s.opening() && s.tree.is_none());
    });
    use_and_close(&mut app, true);
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-22".into())));
    app.press("up");
    assert_ne!(app.place(), Some(("TEAM-20".into(), "TEAM-22".into())));
}

#[gpui_kit::test]
fn closing_settings_never_leaves_the_keyboard_nowhere(cx: &mut TestAppContext) {
    // Nothing had the focus.
    let mut app = App::with_tree(cx);
    app.press("r home");
    app.v.update(|w, cx| w.blur(cx));
    app.press(OPEN);
    app.press("escape");
    let top = app.place();
    app.press("down");
    assert_ne!(app.place(), top);

    // What had it is gone.
    app.update(|s, w, cx| s.view_name.update(cx, |name, cx| name.focus(w, cx)));
    app.press(OPEN);
    app.press("escape");
    let before = app.place();
    app.press("down");
    assert_ne!(app.place(), before);

    let mut app = App::new(cx);
    app.act(Action::Add(true));
    app.update(|s, w, cx| s.token.update(cx, |token, cx| token.focus(w, cx)));
    app.press(OPEN);
    app.act(Action::Cancel);
    app.update(|s, w, cx| {
        s.token.update(cx, |token, cx| token.focus(w, cx));
        cx.notify();
    });
    app.press("escape");
    app.update(|s, w, _| assert!(s.focus.is_focused(w)));

    // A question hides the tree.
    let mut app = App::with_tree(cx);
    app.press(OPEN);
    app.update(|s, _, cx| {
        s.leaving = Some(Leaving::Asking);
        cx.notify();
    });
    app.press("escape");
    app.update(|s, w, _| assert!(s.focus.is_focused(w)));
}

#[gpui_kit::test]
fn whoever_closes_settings_can_move_the_focus(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.press(OPEN);
    // The account changed, but that was not drawn yet.
    app.update(|s, w, cx| {
        s.select(Some(1), w, cx);
        settings::close(w, cx);
    });
    assert_eq!(app.screen().focused(), "Issue key or URL");
    app.press(OPEN);
    app.update(|s, w, cx| {
        settings::close(w, cx);
        s.focus.focus(w, cx);
    });
    assert_ne!(app.screen().focused(), "Issue key or URL");
    app.update(|s, w, _| assert!(s.focus.is_focused(w)));
}

#[gpui_kit::test]
fn the_focus_goes_back_to_where_it_was_on_both_sides(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.press("x");
    app.v.update(|w, cx| w.blur(cx));
    app.press(OPEN);
    assert_eq!(app.press("tab").focused(), "Default");
    app.update(|s, w, cx| s.view_name.update(cx, |name, cx| name.focus(w, cx)));
    assert_eq!(app.screen().focused(), "Default");
    app.update(|s, w, cx| s.root.update(cx, |root, cx| root.focus(w, cx)));
    assert_eq!(app.screen().focused(), "Default");
    app.v.update(|w, cx| w.blur(cx));
    assert_eq!(app.screen().focused(), "Default");
    app.press("escape y");
    assert_eq!(typed(&mut app), "xy");
}

#[gpui_kit::test]
fn a_tree_without_accounts_gets_the_keyboard_back(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        settings::offer(cx);
        settings::start(Default::default(), WindowAppearance::Light, cx);
    });
    let mut desk = None;
    let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
        let sample = cx.new(|cx| crate::desk::Desk::new(w, cx));
        desk = Some(sample.clone());
        Root::new(sample, w, cx)
    });
    let desk = desk.unwrap();
    let mut v = VisualTestContext::from_window(window.into(), cx);
    let place = |v: &mut VisualTestContext| v.update(|_, cx| desk.read(cx).place());
    v.update(|w, cx| {
        w.activate_window();
        w.blur(cx);
        w.dispatch_action(Box::new(OpenSettings), cx);
    });
    v.run_until_parked();
    let before = place(&mut v);
    v.simulate_keystrokes("down");
    assert_eq!(place(&mut v), before);
    v.simulate_keystrokes("escape");
    v.simulate_keystrokes("down");
    assert_ne!(place(&mut v), before);
}
