use super::{LIFETIME, OPENING, REFUSED, handoff};
use crate::account_window::{
    Accounts, Action,
    harness::{self, ANSWER, App, OPENED, REPLY, account, issue, view},
};
use gpui_kit::{Context, TestAppContext, Window};

const WARNING: &str = "Your saved workspaces cannot be opened.";

fn at(root: &str, key: &str) -> Option<(String, String)> {
    Some((root.into(), key.into()))
}

#[gpui_kit::test]
fn the_first_launch_opens_its_issue_once_accounts_are_loaded(cx: &mut TestAppContext) {
    let payload = issue("beta", "OPS-10", "OPS-12");
    let mut app = App::starting(cx, &[handoff::SWITCH, &payload]);
    assert!(app.shown().contains("Meadow"));
    assert_eq!(app.place(), at("OPS-10", "OPS-12"));
    assert_eq!(app.problem(), "");
    assert!(app.saved().contains("TEAM-20"));
}

#[gpui_kit::test]
fn a_broken_first_launch_opens_the_app_with_a_notice(cx: &mut TestAppContext) {
    let mut app = App::starting(cx, &[handoff::SWITCH, "private-payload"]);
    let shown = app.shown();
    assert!(shown.contains(REFUSED) && shown.contains("Offline alpha"));
    assert!(!shown.contains("private-payload"));
}

#[gpui_kit::test]
fn a_command_moves_within_the_open_tabs_without_reading(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    assert_eq!(app.place(), at("TEAM-10", "TEAM-10"));
    assert_eq!(app.command(&issue("alpha", "TEAM-20", "TEAM-22")), "shown");
    assert_eq!(app.place(), at("TEAM-20", "TEAM-22"));
    assert_eq!(app.command(&view("meadow")), "shown");
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    // The search stays, and an issue that it hides shows anyway.
    let query = |app: &mut App| app.desk(|desk, _, _| desk.capture().0[0].query.clone());
    app.command(&issue("alpha", "TEAM-10", "TEAM-12"));
    assert_eq!(query(&mut app), "meadow");
    app.command(&view("top"));
    assert_eq!(query(&mut app), "harbor");
    app.command(&issue("alpha", "TEAM-10", "TEAM-11"));
    assert_eq!(query(&mut app), "harbor");
    assert_eq!(app.place(), at("TEAM-10", "TEAM-11"));
    assert!(app.shown().contains("TEAM-11 Lantern"));
    assert_eq!(app.problem(), "");
    assert_eq!(OPENED.take(), Vec::<String>::new());
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
}

#[gpui_kit::test]
fn a_known_root_that_is_not_open_gets_a_tab(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    assert_eq!(app.command(&view("later")), "shown");
    assert_eq!(app.place().unwrap().0, "TEAM-30");
    assert_eq!(OPENED.take(), ["TEAM-30"]);
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20", "TEAM-30"]);
}

#[gpui_kit::test]
fn another_account_replaces_the_tree_after_its_tabs_are_saved(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.command(&issue("alpha", "TEAM-20", "TEAM-21"));
    assert!(!app.saved().contains("TEAM-21"));
    app.command(&issue("beta", "OPS-10", "OPS-11"));
    assert_eq!(app.place(), at("OPS-10", "OPS-11"));
    assert!(app.saved().contains("TEAM-21"));
    assert_eq!(OPENED.take(), ["OPS-10"]);

    // The tabs cannot be saved, so the tree stays.
    let lock = app.profile.workspaces().with_extension("lock");
    let held = app.profile.lock(&lock).unwrap();
    app.update(|s, _, _| s.problem = Some(WARNING));
    app.command(&issue("alpha", "TEAM-10", "TEAM-11"));
    assert_eq!(app.place(), at("OPS-10", "OPS-11"));
    let busy = "Workspace is busy. Try again.";
    assert_eq!(app.problem(), format!("{WARNING} {busy} {REFUSED}"));

    // From Accounts there is no tree to lose, so the command opens and only the save fails.
    drop(held);
    app.act(Action::Cancel);
    app.update(|s, _, _| s.problem = Some(WARNING));
    let held = app.profile.lock(&lock).unwrap();
    app.command(&issue("beta", "OPS-10", "OPS-12"));
    assert_eq!(app.place(), at("OPS-10", "OPS-12"));
    assert_eq!(app.problem(), format!("{WARNING} {busy}"));
    drop(held);
    app.update(|s, _, _| s.unsaved = true);
    app.command(&issue("alpha", "TEAM-20", "TEAM-22"));
    assert_eq!(app.place(), at("TEAM-20", "TEAM-22"));
    assert!(!app.shown().contains("Leave without saving"));
}

#[gpui_kit::test]
fn commands_that_match_nothing_known_are_refused(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.update(|s, _, _| {
        let mut session = account("session");
        session.temporary = true;
        s.book.entries.push(session);
    });
    let known = issue("alpha", "TEAM-10", "TEAM-11");
    let before = app.saved();
    for (payload, answer, reads) in [
        ("private-payload".to_owned(), "refused", 0),
        (known.replace("&key=", "&token=x&key="), "refused", 0),
        (issue("nobody", "TEAM-10", "TEAM-11"), "shown", 0),
        (issue("session", "TEAM-10", "TEAM-11"), "shown", 0),
        (issue("alpha", "OPS-10", "OPS-11"), "shown", 0),
        (issue("alpha", "TEAM-70", "TEAM-71"), "shown", 0),
        (issue("alpha", "TEAM-10", "TEAM-21"), "shown", 1),
        (known.replace("host=alpha", "host=beta"), "shown", 0),
        (view("missing"), "shown", 0),
        (view("both"), "shown", 0),
        (view("offline"), "shown", 1),
        (issue("alpha", "TEAM-30", "TEAM-11"), "shown", 1),
        (issue("beta", "OPS-10", "OPS-99"), "shown", 1),
    ] {
        app.act(Action::CancelView);
        assert_eq!(app.problem(), "");
        assert_eq!(app.command(&payload), answer, "{payload}");
        assert_eq!(app.problem(), REFUSED, "{payload}");
        assert!(!app.shown().contains("private-payload"));
        assert_eq!(app.place(), at("TEAM-10", "TEAM-10"), "{payload}");
        assert_eq!(OPENED.take().len(), reads, "{payload}");
    }
    assert_eq!(app.saved(), before);
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
}

#[gpui_kit::test]
fn a_command_does_not_bring_back_a_title_from_before_a_save(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let reads = std::cell::Cell::new(0);
    ANSWER.set(Box::new(move |_, _, rows| {
        reads.set(reads.get() + 1);
        if reads.get() > 1 {
            rows[0]["title"] = "Half typed".into();
        }
        let mut added = rows[1].clone();
        (added["id"], added["key"]) = ("19".into(), "TEAM-19".into());
        rows.push(added);
        Ok(())
    }));
    REPLY.set(|| Ok(()));
    app.update(|s, w, cx| {
        let command = [handoff::SWITCH.into(), issue("alpha", "TEAM-10", "TEAM-19")];
        assert!(s.admit(&command, w, cx).is_ok());
        s.advance(w, cx);
    });
    app.desk(|desk, w, cx| {
        desk.type_title("Half typed", w, cx);
        desk.save_draft(w, cx);
    });
    app.v.run_until_parked();
    assert_eq!(OPENED.take().len(), 2);
    assert_eq!(app.place(), at("TEAM-10", "TEAM-19"));
    app.desk(|desk, _, _| {
        let page = desk.tree("TEAM-10").unwrap();
        assert_eq!(page.issue(page.root).title, "Half typed");
    });
}

#[gpui_kit::test]
fn a_command_waits_for_an_edit_and_then_opens(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
    assert_eq!(app.command(&issue("alpha", "TEAM-20", "TEAM-21")), "shown");
    assert_eq!(app.command(&issue("alpha", "TEAM-20", "TEAM-22")), "shown");
    assert_eq!(app.place(), at("TEAM-10", "TEAM-10"));
    assert!(app.shown().contains("Half typed"));
    app.desk(|desk, w, cx| desk.stop_typing(w, cx));
    app.shown();
    assert_eq!(app.place(), at("TEAM-20", "TEAM-22"));
    assert_eq!(app.problem(), "");
}

#[gpui_kit::test]
fn a_waiting_command_expires_after_a_minute(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
    app.command(&issue("alpha", "TEAM-20", "TEAM-21"));
    app.v
        .executor()
        .advance_clock(LIFETIME - std::time::Duration::from_secs(1));
    app.shown();
    assert_eq!(app.problem(), "");
    app.v
        .executor()
        .advance_clock(std::time::Duration::from_secs(1));
    app.shown();
    assert_eq!(app.problem(), REFUSED);
    app.desk(|desk, w, cx| desk.stop_typing(w, cx));
    app.shown();
    assert_eq!(app.place(), at("TEAM-10", "TEAM-10"));
}

/// Starts opening alpha's `TEAM-30`, and acts before the provider answers.
fn while_loading(
    app: &mut App,
    act: impl FnOnce(&mut Accounts, &mut Window, &mut Context<Accounts>),
) {
    let command = [handoff::SWITCH.to_owned(), view("later")];
    app.update(|s, w, cx| {
        s.admit(&command, w, cx).unwrap();
        s.advance(w, cx);
        assert!(s.pending && s.commands.opening());
        assert_eq!(s.problem, None);
        act(s, w, cx);
    });
    app.shown();
}

#[gpui_kit::test]
fn the_window_says_what_it_is_opening(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let command = [handoff::SWITCH.to_owned(), view("later")];
    app.update(|s, w, cx| {
        s.admit(&command, w, cx).unwrap();
        s.advance(w, cx);
    });
    assert!(app.drawn().contains(OPENING));
    assert!(!app.shown().contains(OPENING));

    app.act(Action::Cancel);
    app.update(|s, w, cx| {
        s.admit(&command, w, cx).unwrap();
        s.advance(w, cx);
    });
    assert!(app.drawn().contains(OPENING));
    assert!(!app.shown().contains(OPENING));
}

#[gpui_kit::test]
fn opening_a_command_keeps_a_standing_warning(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.update(|s, _, _| s.problem = Some(WARNING));
    for payload in [
        issue("alpha", "TEAM-20", "TEAM-22"),
        view("later"),
        issue("beta", "OPS-10", "OPS-11"),
    ] {
        // The refusal of an earlier command goes away once a later one works.
        for _ in 0..2 {
            app.command(&view("missing"));
            assert_eq!(app.problem(), format!("{WARNING} {REFUSED}"));
        }
        app.command(&payload);
        assert_eq!(app.problem(), WARNING, "{payload}");
    }
}

#[gpui_kit::test]
fn a_warning_about_missing_roots_goes_with_its_tree(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.act(Action::Cancel);
    app.update(|s, _, _| {
        let mut workspace = s.store.get(&account("alpha")).unwrap().clone();
        workspace.add_tab("TEAM-90");
        s.store.put(&account("alpha"), Some(workspace)).unwrap();
        s.problem = Some(WARNING);
    });
    app.command(&issue("alpha", "TEAM-20", "TEAM-22"));
    let missing = format!("{WARNING} TEAM-90 couldn't be opened.");
    assert!(app.problem().starts_with(&missing));
    app.command(&issue("beta", "OPS-10", "OPS-11"));
    assert_eq!(app.problem(), WARNING);
}

#[gpui_kit::test]
fn a_load_that_takes_a_minute_is_dropped(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    while_loading(&mut app, |s, w, cx| {
        let now = cx.background_executor().now();
        s.expire(now + LIFETIME, w, cx);
    });
    assert_eq!(app.problem(), REFUSED);
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
    app.command(&view("later"));
    assert_eq!(app.place().unwrap().0, "TEAM-30");
}

#[gpui_kit::test]
fn a_draft_started_during_a_load_holds_the_command(cx: &mut TestAppContext) {
    for other_account in [false, true] {
        let mut app = App::with_tree(cx);
        let typing = |s: &mut Accounts, w: &mut Window, cx: &mut Context<Accounts>| {
            let tree = s.tree.clone().unwrap();
            tree.update(cx, |desk, cx| desk.type_title("Half typed", w, cx));
        };
        if other_account {
            let command = [
                handoff::SWITCH.to_owned(),
                issue("beta", "OPS-10", "OPS-11"),
            ];
            app.update(|s, w, cx| {
                s.admit(&command, w, cx).unwrap();
                s.advance(w, cx);
                typing(s, w, cx);
            });
            app.shown();
        } else {
            while_loading(&mut app, typing);
        }
        assert!(app.shown().contains("Half typed"));
        assert_eq!(app.problem(), "");
        assert_eq!(app.place(), at("TEAM-10", "TEAM-10"));
        app.desk(|desk, w, cx| desk.stop_typing(w, cx));
        app.shown();
        let root = if other_account { "OPS-10" } else { "TEAM-30" };
        assert_eq!(app.place().unwrap().0, root);
        assert_eq!(app.problem(), "");
    }
}

#[gpui_kit::test]
fn a_command_held_after_its_load_expires_on_time(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    while_loading(&mut app, |s, w, cx| {
        let tree = s.tree.clone().unwrap();
        tree.update(cx, |desk, cx| desk.type_title("Half typed", w, cx));
    });
    let second = std::time::Duration::from_secs(1);
    app.v.executor().advance_clock(LIFETIME - second);
    app.shown();
    assert_eq!(app.problem(), "");
    app.v.executor().advance_clock(second);
    app.shown();
    assert_eq!(app.problem(), REFUSED);
    app.desk(|desk, w, cx| desk.stop_typing(w, cx));
    app.shown();
    assert_eq!(app.place(), at("TEAM-10", "TEAM-10"));
}

#[gpui_kit::test]
fn cancelling_a_load_lets_the_next_command_open(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    while_loading(&mut app, |s, w, cx| s.act(Action::Cancel, w, cx));
    assert_eq!(app.place(), None);
    app.command(&issue("alpha", "TEAM-20", "TEAM-21"));
    assert_eq!(app.place(), at("TEAM-20", "TEAM-21"));
}

#[gpui_kit::test]
fn a_seventeenth_waiting_command_is_refused(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
    for n in 0..16 {
        assert_eq!(app.command(&view(&format!("v{n}"))), "shown");
    }
    assert_eq!(app.command(&view("v16")), "refused");
    assert_eq!(app.command(&view("v3")), "shown");
    assert_eq!(app.problem(), REFUSED);
}

#[gpui_kit::test]
fn a_launch_that_gave_up_changes_nothing(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let payload = issue("alpha", "TEAM-20", "TEAM-21");
    let late = app.launch(&[handoff::SWITCH, &payload]);
    late.shutdown(std::net::Shutdown::Both).unwrap();
    app.shown();
    assert_eq!(app.place(), at("TEAM-10", "TEAM-10"));
    let launch = app.launch(&[]);
    app.shown();
    assert_eq!(harness::said(launch), "shown");
    assert_eq!(app.place(), at("TEAM-10", "TEAM-10"));
}

#[gpui_kit::test]
fn a_command_does_not_replace_a_newer_tree(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let reads = std::cell::Cell::new(0);
    ANSWER.set(Box::new(move |_, _, rows| {
        reads.set(reads.get() + 1);
        if reads.get() > 1 {
            rows[0]["title"] = "Newer".into();
        }
        let mut added = rows[1].clone();
        (added["id"], added["key"]) = ("19".into(), "TEAM-19".into());
        rows.push(added);
        Ok(())
    }));
    app.update(|s, w, cx| {
        let command = [handoff::SWITCH.into(), issue("alpha", "TEAM-10", "TEAM-19")];
        assert!(s.admit(&command, w, cx).is_ok());
        s.advance(w, cx);
        // A refresh that began later ends first.
        let tree = s.tree.clone().unwrap();
        let mut newer = tree.read(cx).tree("TEAM-10").unwrap().clone();
        newer.apply_titles(&[(newer.issue(newer.root).identity, "Newer".into())].into());
        s.accept(&tree, "team-10", &newer, crate::saved_trees::Turn::next(), true, cx);
    });
    app.v.run_until_parked();
    assert_eq!(OPENED.take().len(), 2);
    assert_eq!(app.place(), at("TEAM-10", "TEAM-19"));
    let (saved, _) = app
        .update(|s, _, _| s.trees.clone())
        .get(&account("alpha"), "TEAM-10")
        .unwrap();
    assert_eq!(saved.issue(saved.root).title, "Newer");
}
