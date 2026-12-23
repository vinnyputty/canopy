use super::{ACCOUNT, Choice, Duration, LAST_TREES, LAST_WRITE, LOST, Leaving, SETTLED, UNFINISHED};
use crate::{
    account_window::{
        Action,
        harness::{App, REPLY, WRITTEN, account, issue, said},
    },
    desk::{edit::Problem, position::Goal},
    handoff::SWITCH,
    placement::Placement,
    profile::{Profile, tests::Home},
};
use gpui_kit::{TestAppContext, WindowOptions, px, size};
use std::cell::Cell;

thread_local! {
    /// How often the app was told to end. GPUI's test platform only ignores it.
    pub static QUITS: Cell<usize> = const { Cell::new(0) };
}

const DRAFT: &str = "Half typed";

fn with_draft(cx: &mut TestAppContext) -> App {
    let mut app = App::with_tree(cx);
    app.desk(|desk, w, cx| desk.type_title(DRAFT, w, cx));
    WRITTEN.take();
    app
}

fn leaving(app: &mut App) -> Option<Leaving> {
    app.update(|s, _, _| s.leaving)
}

/// Moves the selection, so that there is something new to save.
fn move_on(app: &mut App) {
    app.command(&issue("alpha", "TEAM-20", "TEAM-22"));
    assert!(!app.saved().contains("TEAM-22"));
}

fn move_on_quietly(app: &mut App) {
    app.desk(|desk, w, cx| {
        assert!(desk.show("TEAM-20", &Goal::Issue("TEAM-22".into()), None, w, cx));
    });
}

#[gpui_kit::test]
fn closing_without_a_draft_saves_the_tabs(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    move_on(&mut app);
    assert!(app.v.simulate_close());
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
    assert!(app.saved().contains("TEAM-22"));
    assert!(app.profile.window().exists());
}

#[gpui_kit::test]
fn every_way_out_asks_about_a_draft(cx: &mut TestAppContext) {
    let mut app = with_draft(cx);
    assert!(!app.v.simulate_close());
    let shown = app.shown();
    assert!(shown.contains("Save changes before quitting?"));
    for choice in ["Keep editing", "Discard and quit", "Save and quit"] {
        assert!(shown.contains(choice));
    }
    // Asking twice changes nothing.
    assert!(!app.v.simulate_close());
    app.v.simulate_keystrokes("escape");
    assert_eq!(leaving(&mut app), None);
    app.v.simulate_keystrokes("end !");
    assert!(app.shown().contains("Half typed!"));

    app.v.simulate_keystrokes("secondary-q");
    assert!(app.shown().contains("Save changes before quitting?"));
    assert!(!app.saved().contains(DRAFT));
    assert_eq!(WRITTEN.take(), Vec::<String>::new());
    assert_eq!(QUITS.get(), 0);
    app.update(|s, w, cx| s.decide(Choice::Discard, w, cx));
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
    assert_eq!(QUITS.get(), 1);
    assert_eq!(WRITTEN.take(), Vec::<String>::new());
    assert!(!app.saved().contains(DRAFT));
}

#[gpui_kit::test]
fn quitting_from_the_keyboard_works_without_a_draft(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.v.simulate_keystrokes("secondary-q");
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
    assert_eq!(QUITS.get(), 1);
}

#[gpui_kit::test]
fn save_and_quit_sends_the_draft_once(cx: &mut TestAppContext) {
    let mut app = with_draft(cx);
    assert!(!app.v.simulate_close());
    app.shown();
    app.v.simulate_keystrokes("enter");
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
    assert_eq!(QUITS.get(), 1);
    assert_eq!(WRITTEN.take(), [DRAFT]);
}

/// The title of the issue that `with_draft` edits, as this computer would show it offline.
fn title_on_disk(app: &mut App) -> String {
    let trees = app.update(|s, _, _| s.trees.clone());
    let (page, _) = trees.get(&account("alpha"), "TEAM-10").unwrap();
    page.issue(page.selected).title
}

#[gpui_kit::test]
fn save_and_quit_puts_the_title_in_the_saved_tree(cx: &mut TestAppContext) {
    let mut app = with_draft(cx);
    assert!(!app.v.simulate_close());
    app.update(|s, w, cx| s.decide(Choice::Save, w, cx));
    app.shown();
    assert_eq!(QUITS.get(), 1);
    assert_eq!(title_on_disk(&mut app), DRAFT);
}

#[gpui_kit::test]
fn quitting_waits_for_saved_trees(cx: &mut TestAppContext) {
    let mut app = with_draft(cx);
    app.desk(|desk, w, cx| desk.save_draft(w, cx));
    while app.desk(|desk, _, _| desk.saving()) {
        assert!(app.v.executor().tick());
    }
    move_on_quietly(&mut app);
    assert!(!app.v.simulate_close());
    assert_eq!(QUITS.get(), 0);
    // The tabs are safe already, whatever happens to the trees.
    assert!(app.saved().contains("TEAM-22"));
    app.shown();
    assert_eq!(QUITS.get(), 1);
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
    assert_eq!(title_on_disk(&mut app), DRAFT);
}

#[gpui_kit::test]
fn a_stuck_disk_does_not_keep_the_app_open(cx: &mut TestAppContext) {
    let ways: [fn(&mut App); 3] = [
        |app| assert!(!app.v.simulate_close()),
        |app| app.terminate(),
        |app| {
            // The tabs can't be saved either.
            app.update(|s, w, cx| {
                s.leaving = Some(Leaving::SaveFailed("Not saved."));
                s.decide(Choice::SkipSaving, w, cx)
            });
        },
    ];
    for (way, leave) in ways.into_iter().enumerate() {
        QUITS.set(0);
        let mut app = App::with_tree(cx);
        move_on_quietly(&mut app);
        app.update(|s, _, _| s.saves.waiting += 1);
        leave(&mut app);
        assert!(app.shown().contains("Saving your issue trees on this computer."), "{way}");
        assert_eq!(app.saved().contains("TEAM-22"), way < 2);
        // Nothing brings the window back, asks again or starts another wait.
        app.v.simulate_keystrokes("escape enter");
        assert!(!app.v.simulate_close());
        let launch = app.launch(&[]);
        app.v.run_until_parked();
        app.terminate();
        app.v.executor().advance_clock(LAST_TREES - Duration::from_secs(1));
        app.shown();
        assert_eq!(said(launch), "closing");
        assert_eq!((leaving(&mut app), QUITS.get()), (Some(Leaving::SavingTrees), 0), "{way}");
        app.v.executor().advance_clock(Duration::from_secs(1));
        app.v.run_until_parked();
        assert_eq!((leaving(&mut app), QUITS.get()), (Some(Leaving::Approved), 1), "{way}");
        app.v.executor().advance_clock(LAST_TREES);
        app.v.run_until_parked();
        assert_eq!(QUITS.get(), 1);
    }
}

#[gpui_kit::test]
fn a_save_that_fails_keeps_the_app_open(cx: &mut TestAppContext) {
    for (reply, can_save) in [
        (
            (|| Err(Problem::Conflict("Theirs".into()))) as fn() -> _,
            true,
        ),
        (|| Err(Problem::Unknown), false),
    ] {
        let mut app = with_draft(cx);
        REPLY.set(reply);
        assert!(!app.v.simulate_close());
        app.update(|s, w, cx| s.decide(Choice::Save, w, cx));
        assert_eq!(leaving(&mut app), Some(Leaving::Waiting));
        assert!(app.shown().contains(DRAFT));
        assert_eq!(leaving(&mut app), None);
        assert_eq!(WRITTEN.take(), [DRAFT]);
        // Quitting again asks again, and offers to save only if that can't repeat the write.
        assert!(!app.v.simulate_close());
        assert_eq!(app.shown().contains("Save and quit"), can_save);
        app.v.simulate_keystrokes("enter");
        app.shown();
        assert_eq!(WRITTEN.take().len(), usize::from(can_save));
        REPLY.set(|| Ok(()));
    }
}

#[gpui_kit::test]
fn a_save_in_flight_finishes_before_the_app_goes(cx: &mut TestAppContext) {
    let mut app = with_draft(cx);
    app.desk(|desk, w, cx| desk.save_draft(w, cx));
    assert!(!app.v.simulate_close());
    assert_eq!(leaving(&mut app), Some(Leaving::Waiting));
    assert_eq!(QUITS.get(), 0);
    app.shown();
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
    assert_eq!(QUITS.get(), 1);
    assert_eq!(WRITTEN.take(), [DRAFT]);
}

#[gpui_kit::test]
fn keeping_the_app_open_outlasts_the_save(cx: &mut TestAppContext) {
    let mut app = with_draft(cx);
    app.desk(|desk, w, cx| desk.save_draft(w, cx));
    assert!(!app.v.simulate_close());
    app.update(|s, w, cx| s.decide(Choice::Stay, w, cx));
    app.shown();
    assert_eq!(leaving(&mut app), None);
    assert_eq!(QUITS.get(), 0);
    assert_eq!(WRITTEN.take(), [DRAFT]);
}

#[gpui_kit::test]
fn an_account_save_finishes_before_the_app_goes(cx: &mut TestAppContext) {
    for (works, expected) in [(true, Some(Leaving::Approved)), (false, None)] {
        let mut app = App::new(cx);
        app.act(Action::Remove(1));
        app.update(|s, w, cx| {
            if !works {
                s.services.save = |_, _| Err("Keychain denied");
            }
            s.act(Action::Confirm(1), w, cx);
            assert!(!s.may_leave(w, cx));
            assert_eq!(s.leaving, Some(Leaving::Waiting));
        });
        let shown = app.shown();
        assert_eq!(leaving(&mut app), expected);
        assert_eq!(QUITS.take(), usize::from(works));
        assert_eq!(shown.contains("Keychain denied"), !works);
    }
}

#[gpui_kit::test]
fn tabs_that_cannot_be_saved_offer_a_retry(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    move_on(&mut app);
    let before = app.saved();
    let lock = app.profile.workspaces().with_extension("lock");
    let held = app.profile.lock(&lock).unwrap();
    assert!(!app.v.simulate_close());
    let shown = app.shown();
    assert!(shown.contains("Your tabs aren't saved") && shown.contains("Workspace is busy"));
    assert!(shown.contains("Try again"));
    app.v.simulate_keystrokes("enter");
    assert!(matches!(leaving(&mut app), Some(Leaving::SaveFailed(_))));
    app.v.simulate_keystrokes("escape");
    assert_eq!(leaving(&mut app), None);
    let shown = app.shown();
    assert!(shown.contains("Meadow") && shown.contains("Workspace is busy"));
    assert_eq!(QUITS.get(), 0);

    assert!(!app.v.simulate_close());
    drop(held);
    app.shown();
    app.v.simulate_keystrokes("enter");
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
    assert_eq!(QUITS.get(), 1);
    assert_ne!(app.saved(), before);
}

#[gpui_kit::test]
fn quitting_without_saving_leaves_the_file_alone(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    move_on(&mut app);
    let before = app.saved();
    std::fs::write(
        app.profile.workspaces(),
        before.replace("harbor", "lantern"),
    )
    .unwrap();
    let changed = app.saved();
    assert!(!app.v.simulate_close());
    let shown = app.shown();
    assert!(shown.contains("Another pilot changed the workspace"));
    // Trying again could never work, so Enter keeps the app open instead.
    assert!(shown.contains("Quit without saving") && !shown.contains("Try again"));
    app.v.simulate_keystrokes("enter");
    assert_eq!(leaving(&mut app), None);
    assert!(app.shown().contains("Another pilot changed the workspace"));
    assert_eq!(QUITS.get(), 0);

    assert!(!app.v.simulate_close());
    app.update(|s, w, cx| s.decide(Choice::SkipSaving, w, cx));
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
    assert_eq!(QUITS.get(), 1);
    assert_ne!(changed, before);
    // Saving would work again now, but the person chose not to.
    std::fs::write(app.profile.workspaces(), &before).unwrap();
    let (_home, profile) = vanish(app, cx);
    assert_eq!(
        std::fs::read_to_string(profile.workspaces()).unwrap(),
        before
    );
}

#[gpui_kit::test]
fn a_failed_save_adds_to_a_standing_warning(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    move_on(&mut app);
    app.update(|s, _, _| s.problem = Some("Some roots are unavailable."));
    let lock = app.profile.workspaces().with_extension("lock");
    let _held = app.profile.lock(&lock).unwrap();
    for _ in 0..2 {
        assert!(!app.v.simulate_close());
        app.shown();
        app.v.simulate_keystrokes("escape");
        assert_eq!(
            app.problem(),
            "Some roots are unavailable. Workspace is busy. Try again."
        );
    }
}

#[gpui_kit::test]
fn a_launch_during_the_last_save_waits_for_the_app_to_go(cx: &mut TestAppContext) {
    let mut app = with_draft(cx);
    assert!(!app.v.simulate_close());
    let launch = app.launch(&[]);
    app.shown();
    assert_eq!(said(launch), "shown");
    assert_eq!(leaving(&mut app), Some(Leaving::Asking));

    app.desk(|desk, _, _| desk.hold_saving(true));
    assert!(!app.v.simulate_close());
    assert_eq!(leaving(&mut app), Some(Leaving::Waiting));
    let launch = app.launch(&[SWITCH, "canopy://handoff/view?view=meadow"]);
    app.shown();
    assert_eq!(said(launch), "closing");
    app.update(|s, w, cx| s.decide(Choice::Stay, w, cx));
    let launch = app.launch(&[]);
    app.shown();
    assert_eq!(said(launch), "shown");
}

#[gpui_kit::test]
fn a_launch_brings_back_a_failed_save(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    move_on(&mut app);
    let lock = app.profile.workspaces().with_extension("lock");
    let _held = app.profile.lock(&lock).unwrap();
    assert!(!app.v.simulate_close());
    let launch = app.launch(&[]);
    assert!(app.shown().contains("Your tabs aren't saved"));
    assert_eq!(said(launch), "shown");
}

#[gpui_kit::test]
fn being_told_to_stop_says_what_it_cut_short(cx: &mut TestAppContext) {
    let mut app = with_draft(cx);
    let cut_short = |app: &mut App| app.update(|s, _, cx| s.cut_short(cx));
    assert_eq!(cut_short(&mut app), Some(LOST));
    app.desk(|desk, _, _| desk.hold_saving(true));
    assert_eq!(cut_short(&mut app), Some(UNFINISHED));
    app.desk(|desk, _, _| desk.hold_saving(false));
    app.desk(|desk, w, cx| desk.stop_typing(w, cx));
    assert_eq!(cut_short(&mut app), None);

    app.act(Action::Remove(1));
    app.update(|s, w, cx| {
        s.services.save = |_, _| Err("Keychain denied");
        s.act(Action::Confirm(1), w, cx);
        assert_eq!(s.cut_short(cx), Some(ACCOUNT));
    });
    assert!(app.shown().contains("Keychain denied"));
    assert_eq!(cut_short(&mut app), Some(ACCOUNT));
}

/// AppKit asks its own way, which is not one of GPUI's events.
#[cfg(target_os = "macos")]
mod appkit {
    use super::*;
    use crate::system::mac::ask;

    #[gpui_kit::test]
    fn appkit_asks_the_window(cx: &mut TestAppContext) {
        let mut app = with_draft(cx);
        assert!(!ask());
        assert_eq!(leaving(&mut app), Some(Leaving::Asking));
        app.v.simulate_keystrokes("escape");
        app.desk(|desk, w, cx| desk.stop_typing(w, cx));
        assert!(ask());
        assert_eq!(leaving(&mut app), Some(Leaving::Approved));
        assert_eq!(QUITS.get(), 0);
    }

    #[gpui_kit::test]
    fn a_busy_window_is_asked_right_after(cx: &mut TestAppContext) {
        let mut app = App::with_tree(cx);
        move_on(&mut app);
        assert!(!app.update(|_, _, _| ask()));
        assert_eq!(QUITS.get(), 0);
        app.shown();
        assert_eq!(leaving(&mut app), Some(Leaving::Approved));
        assert_eq!(QUITS.get(), 1);
        assert!(app.saved().contains("TEAM-22"));
    }

    #[gpui_kit::test]
    fn a_busy_window_can_still_refuse(cx: &mut TestAppContext) {
        let mut app = with_draft(cx);
        assert!(!app.update(|_, _, _| ask()));
        assert!(app.shown().contains("Save changes before quitting?"));
        assert_eq!(QUITS.get(), 0);
    }

    #[gpui_kit::test]
    fn an_app_without_its_window_may_quit(cx: &mut TestAppContext) {
        let app = App::new(cx);
        let _left = vanish(app, cx);
        assert!(ask());
    }

    #[gpui_kit::test]
    fn a_window_that_goes_while_it_is_busy_lets_the_app_quit(cx: &mut TestAppContext) {
        let mut app = App::new(cx);
        assert!(!app.update(|_, _, _| ask()));
        let _left = vanish(app, cx);
        cx.run_until_parked();
        assert_eq!(QUITS.get(), 1);
    }
}

/// Takes the window away without asking it, as a display server that ends does.
fn vanish(mut app: App, cx: &mut TestAppContext) -> (Home, Profile) {
    app.v.update(|w, _| w.remove_window());
    let App {
        home,
        profile,
        view,
        ..
    } = app;
    drop(view);
    cx.update(|_| {});
    (home, profile)
}

#[gpui_kit::test]
fn a_window_that_vanishes_still_saves_its_tabs(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    move_on(&mut app);
    let (_home, profile) = vanish(app, cx);
    assert!(
        std::fs::read_to_string(profile.workspaces())
            .unwrap()
            .contains("TEAM-22")
    );
}

#[gpui_kit::test]
fn being_told_to_stop_loses_only_the_draft(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    move_on(&mut app);
    app.desk(|desk, w, cx| desk.type_title(DRAFT, w, cx));
    // The question on screen no longer matters.
    assert!(!app.v.simulate_close());
    app.terminate();
    app.shown();
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
    assert_eq!(QUITS.get(), 1);
    assert!(app.saved().contains("TEAM-22") && !app.saved().contains(DRAFT));
    assert_eq!(WRITTEN.take(), Vec::<String>::new());
    let late = app.launch(&[SWITCH, "canopy://handoff/view?view=meadow"]);
    app.shown();
    assert_eq!(said(late), "closing");
}

#[gpui_kit::test]
fn being_told_to_stop_waits_a_little_for_a_save(cx: &mut TestAppContext) {
    let mut app = with_draft(cx);
    app.desk(|desk, _, _| desk.hold_saving(true));
    app.terminate();
    assert!(app.shown().contains("Waiting for a save to finish."));
    assert_eq!(leaving(&mut app), Some(Leaving::Waiting));
    let late = app.launch(&[]);
    app.shown();
    assert_eq!(said(late), "closing");
    // Nothing on screen can cancel it.
    app.v.simulate_keystrokes("escape");
    assert_eq!(leaving(&mut app), Some(Leaving::Waiting));
    app.v
        .executor()
        .advance_clock(LAST_WRITE - Duration::from_secs(1));
    app.shown();
    assert_eq!(leaving(&mut app), Some(Leaving::Waiting));
    app.v.executor().advance_clock(Duration::from_secs(1));
    app.shown();
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
}

#[gpui_kit::test]
fn being_told_to_stop_ends_when_the_save_does(cx: &mut TestAppContext) {
    for reply in [(|| Ok(())) as fn() -> _, || Err(Problem::Retry)] {
        let mut app = with_draft(cx);
        REPLY.set(reply);
        app.update(|s, w, cx| {
            let tree = s.tree.clone().unwrap();
            tree.update(cx, |desk, cx| desk.save_draft(w, cx));
            s.stop(w, cx);
            assert_eq!(s.leaving, Some(Leaving::Waiting));
        });
        app.shown();
        assert_eq!(leaving(&mut app), Some(Leaving::Approved));
        assert_eq!(QUITS.take(), 1);
        assert_eq!(WRITTEN.take(), [DRAFT]);
        REPLY.set(|| Ok(()));
    }
}

#[gpui_kit::test]
fn being_told_to_stop_ends_even_if_the_tabs_cannot_be_saved(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    move_on(&mut app);
    let before = app.saved();
    let lock = app.profile.workspaces().with_extension("lock");
    let _held = app.profile.lock(&lock).unwrap();
    app.terminate();
    app.shown();
    assert_eq!(leaving(&mut app), Some(Leaving::Approved));
    assert_eq!(app.saved(), before);
}

#[gpui_kit::test]
fn the_window_is_remembered_after_it_stops_moving(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    assert!(!app.profile.window().exists());
    app.v.simulate_resize(size(px(900.), px(600.)));
    app.v.executor().advance_clock(SETTLED / 2);
    app.v.simulate_resize(size(px(800.), px(500.)));
    app.v.executor().advance_clock(SETTLED / 2);
    app.shown();
    assert!(!app.profile.window().exists());
    app.v.executor().advance_clock(SETTLED);
    app.shown();
    let saved = std::fs::read_to_string(app.profile.window()).unwrap();
    assert!(saved.contains("800") && saved.contains("500"));
    let mut options = WindowOptions::default();
    let placement = Placement::load(&app.profile);
    app.v.update(|_, cx| placement.apply(&mut options, cx));
    assert!(options.window_bounds.is_some());
}
