use crate::{
    account_roots::NOT_SELECTED,
    accounts::{DENIED, EXPIRED, GONE, LIMITED, OFFLINE},
    account_window::{
        Action,
        harness::{ANSWER, App, OPENED, account, issue, view},
        workspace::{Store, Workspace},
    },
    model::{Arrangement, Choice, Facet, SortBy},
    profile::Profile,
};
use gpui_kit::TestAppContext;
use std::time::Duration;
use serde_json::{Value, json};

fn stored(profile: &Profile, name: &str) -> Workspace {
    let mut store = Store::new(profile);
    store.refresh().unwrap();
    store.get(&account(name)).cloned().unwrap_or_default()
}

fn arranged() -> Arrangement {
    let mut arrangement = Arrangement {
        hide_done: true,
        ..Arrangement::default()
    };
    arrangement.filters.toggle(Facet::Status, Choice::Name("Active".into()));
    arrangement.filters.toggle(Facet::Assignee, Choice::Name("Sam".into()));
    arrangement.sort.by = SortBy::Title;
    arrangement.sort.descending = true;
    arrangement
}

impl App {
    fn go(&mut self, action: Action) -> String {
        self.act(action);
        self.shown()
    }
    fn type_keys(&mut self, keys: &str) -> String {
        self.v.simulate_keystrokes(keys);
        self.shown()
    }
    /// Starts the app again on the same files, at the list of accounts.
    fn restarted(&mut self) {
        self.go(Action::Cancel);
        self.update(|s, _, _| {
            let mut store = Store::new(&s.profile);
            store.refresh().unwrap();
            s.store = store;
            s.tree = None;
        });
    }
    fn arrangement(&mut self) -> (String, Arrangement) {
        self.desk(|desk, _, _| {
            let (tabs, active) = desk.capture();
            (tabs[active].query.clone(), tabs[active].arrangement.clone())
        })
    }
    fn arrange(&mut self, arrangement: Arrangement) {
        self.desk(|desk, _, cx| desk.rearrange(arrangement, cx));
    }
    fn stored(&self) -> Workspace {
        stored(&self.profile, "alpha")
    }
}

#[gpui_kit::test]
fn a_root_is_pinned_unpinned_and_opened_from_the_menu(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let shown = app.type_keys("p");
    assert_eq!(app.problem(), "TEAM-10 pinned.");
    assert!(shown.contains("TEAM-10 pinned."));
    // It is on disk already, whatever happens to the window.
    assert_eq!(app.stored().pinned, ["TEAM-10"]);
    app.type_keys("secondary-2 p");
    assert_eq!(app.stored().pinned, ["TEAM-10", "TEAM-20"]);
    let menu = app.type_keys("b");
    for text in ["Unpin TEAM-20", "Open TEAM-10", "Unpin TEAM-10", "Pinned", "Recent"] {
        assert!(menu.contains(text), "{text}");
    }
    OPENED.take();
    std::fs::remove_dir_all(app.profile.trees()).unwrap();
    assert!(!app.go(Action::Pinned(0)).contains("Unpin TEAM-20"));
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    // It had a tab, which is shown as it was.
    assert_eq!(app.arrangement().0, "lantern");
    assert_eq!(OPENED.take(), [""; 0]);
    app.type_keys("p");
    assert_eq!(app.problem(), "TEAM-10 unpinned.");
    assert_eq!(app.stored().pinned, ["TEAM-20"]);
    app.go(Action::Unpin(0));
    assert_eq!(app.problem(), "TEAM-20 unpinned.");
    assert!(app.stored().pinned.is_empty());
    // A row that is gone by the time it is pressed does nothing.
    app.go(Action::Unpin(0));
    app.go(Action::Pinned(3));
    assert_eq!(app.place().unwrap().0, "TEAM-10");
}

#[gpui_kit::test]
fn the_roots_menu_gives_the_focus_back(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let focused = |app: &mut App| {
        app.shown();
        app.shown();
        let tree: Value = serde_json::from_str(&app.shown()).unwrap();
        let id = tree["active_descendant_focus"].as_str().or(tree["gpui_focus"].as_str());
        tree["nodes"][id.unwrap()]["aria"]["label"].as_str().unwrap().to_owned()
    };
    let before = focused(&mut app);
    app.type_keys("b");
    assert_eq!(focused(&mut app), "Pin TEAM-10");
    app.type_keys("escape");
    assert_eq!(focused(&mut app), before);
    app.update(|s, _, _| assert!(!s.roots_open));
}

#[gpui_kit::test]
fn recent_roots_are_the_ones_shown_before_newest_first(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let recent = |app: &mut App| app.update(|s, _, cx| s.recent(cx));
    app.type_keys("secondary-2");
    assert_eq!(recent(&mut app), ["TEAM-10"]);
    app.command(&issue("alpha", "TEAM-30", "TEAM-31"));
    assert_eq!(app.place().unwrap().0, "TEAM-30");
    assert_eq!(recent(&mut app), ["TEAM-20", "TEAM-10"]);
    app.go(Action::Recent(1));
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    assert_eq!(recent(&mut app), ["TEAM-30", "TEAM-20"]);
    app.restarted();
    // With no tree on screen the root shown last comes first.
    assert_eq!(recent(&mut app), ["TEAM-10", "TEAM-30", "TEAM-20"]);
    app.go(Action::Recent(2));
    assert_eq!(app.place().unwrap().0, "TEAM-20");
}

#[gpui_kit::test]
fn a_closed_tab_comes_back_the_way_it_was(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.type_keys("r down down");
    app.arrange(arranged());
    assert_eq!(app.place().unwrap(), ("TEAM-10".into(), "TEAM-12".into()));
    let before = app.arrangement();
    app.type_keys("secondary-w");
    assert_eq!(app.roots(), ["TEAM-20"]);
    let menu = app.type_keys("b");
    assert!(menu.contains("Reopen TEAM-10"));
    app.type_keys("escape");
    app.type_keys("secondary-shift-t");
    assert_eq!(app.roots(), ["TEAM-20", "TEAM-10"]);
    assert_eq!(app.place().unwrap(), ("TEAM-10".into(), "TEAM-12".into()));
    assert_eq!(app.arrangement(), before);
    app.type_keys("secondary-shift-t");
    assert_eq!(app.problem(), "No closed tab to reopen.");

    // It works from the search box, and after a restart.
    app.type_keys("secondary-w");
    app.restarted();
    app.go(Action::Resume);
    assert_eq!(app.roots(), ["TEAM-20"]);
    app.type_keys("/ secondary-shift-t");
    assert_eq!(app.place().unwrap(), ("TEAM-10".into(), "TEAM-12".into()));
    assert_eq!(app.arrangement(), before);
    assert_eq!(app.desk(|desk, _, _| desk.closed.len()), 0);
}

#[gpui_kit::test]
fn a_root_opened_again_is_no_longer_closed(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.type_keys("down secondary-w");
    let place = ("TEAM-10".to_owned(), "TEAM-11".to_owned());
    app.go(Action::Cancel);
    assert_eq!(app.stored().closed.len(), 1);
    // The list of accounts opens it at the place it was closed in.
    app.go(Action::Recent(1));
    assert_eq!(app.place().unwrap(), place);
    app.command(&issue("alpha", "TEAM-10", "TEAM-11"));
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
    app.type_keys("secondary-shift-t");
    assert_eq!(app.problem(), "No closed tab to reopen.");
    app.go(Action::Cancel);
    assert!(app.stored().closed.is_empty());
}

#[gpui_kit::test]
fn a_tab_that_cannot_be_reopened_waits_behind_the_others(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.command(&issue("alpha", "TEAM-30", "TEAM-31"));
    app.type_keys("secondary-1 secondary-w");
    app.desk(|desk, w, cx| desk.switch_to("TEAM-30", w, cx));
    app.type_keys("secondary-w");
    let closed = |app: &mut App| -> Vec<String> {
        app.desk(|desk, _, _| desk.closed.iter().map(|tab| tab.root.clone()).collect())
    };
    assert_eq!(closed(&mut app), ["TEAM-30", "TEAM-10"]);
    std::fs::remove_dir_all(app.profile.trees()).ok();
    // These end by themselves or when the person signs in, so the tab keeps its turn.
    for reason in [OFFLINE, EXPIRED, LIMITED] {
        ANSWER.set(Box::new(move |_, _, _| Err(reason)));
        app.type_keys("secondary-shift-t");
        assert_eq!(app.problem(), format!("TEAM-30 couldn't be opened. {reason}"));
        assert_eq!(closed(&mut app), ["TEAM-30", "TEAM-10"]);
    }
    app.update(|s, _, cx| {
        let limit = &s.book.entries[0].limit;
        limit.refused(s.now(cx), Some(Duration::from_secs(120)));
    });
    ANSWER.set(Box::new(|_, _, _| Err(DENIED)));
    app.type_keys("secondary-shift-t");
    assert_eq!(closed(&mut app), ["TEAM-30", "TEAM-10"]);
    app.v.executor().advance_clock(Duration::from_secs(121));
    // The provider or the account's own repositories refuse these, so others go first.
    for (reason, after) in [
        (NOT_SELECTED, ["TEAM-10", "TEAM-30"]),
        (DENIED, ["TEAM-30", "TEAM-10"]),
        (GONE, ["TEAM-10", "TEAM-30"]),
        (GONE, ["TEAM-30", "TEAM-10"]),
    ] {
        ANSWER.set(Box::new(move |_, _, _| Err(reason)));
        app.type_keys("secondary-shift-t");
        assert_eq!(closed(&mut app), after);
    }
    ANSWER.set(Box::new(|_, root, _| match root {
        "TEAM-30" => Err(DENIED),
        _ => Ok(()),
    }));
    let shown = app.type_keys("secondary-shift-t");
    assert_eq!(app.problem(), format!("TEAM-30 couldn't be opened. {DENIED}"));
    assert!(shown.contains("TEAM-30 couldn't be opened."));
    assert_eq!(closed(&mut app), ["TEAM-10", "TEAM-30"]);
    app.type_keys("secondary-shift-t");
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    // It is still there for when the provider answers.
    ANSWER.set(Box::new(|_, _, _| Ok(())));
    app.type_keys("secondary-shift-t");
    assert_eq!(app.place().unwrap().0, "TEAM-30");
}

#[gpui_kit::test]
fn a_pin_that_cannot_be_opened_stays_and_can_be_removed(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.update(|s, _, _| {
        s.change_pins(|pins| {
            pins.push("TEAM-90".into());
            String::new()
        })
    });
    app.go(Action::Pinned(0));
    assert_eq!(app.problem(), "TEAM-90 couldn't be opened. Provider unavailable.");
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    app.go(Action::Cancel);
    let shown = app.go(Action::Pinned(0));
    assert!(shown.contains("Provider unavailable."));
    assert_eq!(app.place(), None);
    assert!(shown.contains("Open TEAM-90"));
    app.go(Action::Unpin(0));
    assert_eq!(app.problem(), "TEAM-90 unpinned.");
    assert!(app.stored().pinned.is_empty());
}

#[gpui_kit::test]
fn an_answer_that_comes_during_an_edit_opens_nothing(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.update(|s, w, cx| {
        s.change_pins(|pins| {
            pins.push("TEAM-30".into());
            String::new()
        });
        s.act(Action::Pinned(0), w, cx);
    });
    app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
    app.shown();
    assert_eq!(
        app.problem(),
        "TEAM-30 was not opened because you are editing. Finish, then open it again."
    );
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
    assert!(app.desk(|desk, _, _| desk.editing()));
}

#[gpui_kit::test]
fn choices_come_back_after_a_restart_and_stay_with_their_account(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.arrange(arranged());
    let before = app.arrangement();
    assert_eq!(before.0, "lantern");
    app.type_keys("p");
    app.type_keys("secondary-2");
    // Each tab has its own.
    assert_eq!(app.arrangement().1, Arrangement::default());
    app.type_keys("secondary-1");
    app.restarted();
    app.go(Action::Resume);
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    assert_eq!(app.arrangement(), before);

    app.go(Action::Cancel);
    app.go(Action::Select(1));
    let shown = app.go(Action::Resume);
    assert_eq!(app.place().unwrap().0, "OPS-10");
    assert_eq!(app.arrangement().1, Arrangement::default());
    let menu = app.type_keys("b");
    for text in ["TEAM-", "Pinned"] {
        assert!(!shown.contains(text) && !menu.contains(text), "{text}");
    }
    app.type_keys("escape");
    app.type_keys("secondary-shift-t");
    assert_eq!(app.problem(), "No closed tab to reopen.");
    app.go(Action::Cancel);
    let beta = stored(&app.profile, "beta");
    assert!(beta.pinned.is_empty() && beta.closed.is_empty());
    assert_eq!(beta.recent, ["OPS-10"]);
}

#[gpui_kit::test]
fn a_saved_view_keeps_filters_hide_done_and_sort(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.arrange(arranged());
    let before = app.arrangement();
    app.go(Action::NameView);
    app.update(|s, w, cx| {
        s.view_name.update(cx, |i, cx| i.set_value("Mine", w, cx));
    });
    assert!(app.go(Action::SaveView).contains("View saved."));
    app.type_keys("r");
    app.arrange(Arrangement::default());
    app.command(&view("Mine"));
    assert_eq!(app.arrangement(), before);
    app.arrange(Arrangement::default());
    app.restarted();
    let shown = app.shown();
    assert!(shown.contains("2 filters   ·   done hidden   ·   sorted by title"));
    // Views are listed by name, and capitals come first.
    app.go(Action::View(0));
    assert_eq!(app.arrangement(), before);
}

#[gpui_kit::test]
fn session_only_accounts_keep_nothing(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let before = app.saved();
    app.update(|s, _, _| s.book.entries[0].temporary = true);
    app.type_keys("p");
    assert_eq!(app.problem(), "Session-only accounts don't keep pinned roots.");
    let menu = app.type_keys("b");
    assert!(!menu.contains("Pin TEAM-10"));
    app.type_keys("escape");
    // Tabs can still be reopened for as long as the tree is open.
    app.type_keys("secondary-w secondary-shift-t");
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    app.go(Action::Cancel);
    assert_eq!(app.saved(), before);
}

#[gpui_kit::test]
fn a_pin_that_cannot_be_saved_says_why(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    std::fs::write(app.profile.workspaces(), b"broken").unwrap();
    app.type_keys("p");
    assert!(app.problem().contains("is damaged"), "{}", app.problem());
    app.update(|s, _, _| assert!(s.pinned().is_empty()));
    assert_eq!(app.saved(), "broken");
}

#[gpui_kit::test]
fn disconnecting_removes_everything_the_account_saved(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.arrange(arranged());
    app.type_keys("p secondary-w");
    app.go(Action::Cancel);
    let saved: Value = serde_json::from_str(&app.saved()).unwrap();
    let name = account("alpha").name();
    let alpha = &saved["accounts"][&name];
    for kept in ["tabs", "views", "pinned", "recent", "closed"] {
        assert!(!alpha[kept].as_array().is_some_and(Vec::is_empty), "{kept}");
    }
    app.go(Action::Remove(0));
    app.go(Action::Confirm(0));
    let saved: Value = serde_json::from_str(&app.saved()).unwrap();
    assert_eq!(saved["accounts"].as_object().unwrap().keys().len(), 1);
    assert!(!app.saved().contains("TEAM-") && !app.saved().contains("Active"));
    assert!(app.saved().contains("OPS-10"));
}

#[gpui_kit::test]
fn the_file_holds_no_titles(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.type_keys("r");
    app.arrange(arranged());
    app.type_keys("p secondary-w");
    app.go(Action::Cancel);
    for title in ["Harbor", "Lantern", "Meadow"] {
        assert!(!app.saved().contains(title), "{title}");
    }
    let saved: Value = serde_json::from_str(&app.saved()).unwrap();
    assert_eq!(saved["version"], json!(3));
}

#[gpui_kit::test]
fn a_handoff_reveals_its_issue_and_keeps_what_narrows_the_tab(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let mut arrangement = Arrangement::default();
    arrangement.filters.toggle(Facet::Label, Choice::Name("nothing has it".into()));
    app.arrange(arrangement);
    let before = app.arrangement();
    OPENED.take();
    app.command(&issue("alpha", "TEAM-10", "TEAM-12"));
    assert_eq!(app.place().unwrap(), ("TEAM-10".into(), "TEAM-12".into()));
    assert_eq!(app.arrangement(), before);
    // Every row is there only because of it, and each can be selected.
    let shown = |app: &mut App| {
        let shown = app.shown();
        ["TEAM-10 Harbor", "TEAM-11 Lantern", "TEAM-12 Meadow"].map(|row| shown.contains(row))
    };
    assert_eq!(shown(&mut app), [true; 3]);
    for (keys, key) in [("left", "TEAM-11"), ("up", "TEAM-10"), ("end", "TEAM-12"), ("home", "TEAM-10")] {
        app.type_keys(keys);
        assert_eq!(app.place().unwrap().1, key);
        assert_eq!(shown(&mut app), [true; 3], "{keys}");
        assert!(!app.shown().contains("Choose another issue."));
    }
    app.type_keys("down enter");
    assert_eq!(app.place().unwrap().1, "TEAM-11");
    // Moving on to a row that is there anyway hides it again.
    let mut arrangement = Arrangement::default();
    arrangement.filters.toggle(Facet::Label, Choice::Name("backend".into()));
    ANSWER.set(Box::new(|_, _, rows| {
        rows[1]["labels"] = json!(["backend"]);
        Ok(())
    }));
    app.arrange(arrangement);
    app.type_keys("secondary-r");
    app.command(&issue("alpha", "TEAM-10", "TEAM-12"));
    assert_eq!(shown(&mut app), [true; 3]);
    app.type_keys("up");
    assert_eq!(shown(&mut app), [true, true, false]);
}

/// What one tab keeps: its search, filters and folds.
fn kept(app: &mut App, root: &str) -> (String, Arrangement, Vec<String>) {
    app.desk(|desk, _, _| {
        let page = desk.tree(root).unwrap();
        let folded = page.folded.iter().map(|id| page.issue(*id).key).collect();
        (page.query.clone(), page.arrangement.clone(), folded)
    })
}

#[gpui_kit::test]
fn asking_for_one_issue_keeps_what_its_tab_had(cx: &mut TestAppContext) {
    let task = |app: &mut App| {
        app.go(Action::Tasks);
        let ix = app.update(|s, _, _| {
            let mut tasks = s.tasks.iter();
            tasks.position(|t| (t.root.as_str(), t.key.as_str()) == ("TEAM-10", "TEAM-11"))
        });
        app.go(Action::Task(ix.expect("no such task")));
    };
    let command = |app: &mut App| {
        app.command(&issue("alpha", "TEAM-10", "TEAM-11"));
    };
    let mut arrangement = arranged();
    arrangement.filters.toggle(Facet::Label, Choice::Name("nothing has it".into()));
    // A task or a command, from Accounts or a tree, with the tab open or closed.
    for (asked, from_accounts, closed) in [
        ("task", true, false),
        ("task", true, true),
        ("command", true, false),
        ("command", true, true),
        ("command", false, false),
        ("command", false, true),
    ] {
        let mut app = App::with_tree(cx);
        app.type_keys("r home down left");
        app.arrange(arrangement.clone());
        app.type_keys("/ x y z escape");
        let before = kept(&mut app, "TEAM-10");
        assert_eq!((before.0.as_str(), before.2.len()), ("xyz", 1));
        if asked == "task" {
            app.type_keys("g");
        }
        if closed {
            app.type_keys("secondary-w");
        }
        if from_accounts {
            app.restarted();
        }
        if asked == "task" { task(&mut app) } else { command(&mut app) }
        let case = format!("{asked} {from_accounts} {closed}");
        assert_eq!(app.place(), Some(("TEAM-10".into(), "TEAM-11".into())), "{case}");
        assert_eq!(kept(&mut app, "TEAM-10"), before, "{case}");
        let shown = app.shown();
        assert!(shown.contains("TEAM-11 Lantern") && shown.contains("Issue outline"), "{case}");
        assert_eq!(app.desk(|desk, _, _| desk.closed.len()), 0, "{case}");
        // It is saved like that too.
        app.restarted();
        app.go(Action::Resume);
        app.desk(|desk, w, cx| desk.switch_to("TEAM-10", w, cx));
        assert_eq!(kept(&mut app, "TEAM-10"), before, "{case}");
    }
}

#[gpui_kit::test]
fn an_issue_shown_despite_a_filter_stays_after_a_restart_or_reopening(cx: &mut TestAppContext) {
    for (closed, keys, key) in [
        (false, "", "TEAM-12"),
        (true, "", "TEAM-12"),
        // Its parent is there only because of it.
        (false, "left", "TEAM-11"),
    ] {
        let mut app = App::with_tree(cx);
        let mut arrangement = Arrangement::default();
        arrangement.filters.toggle(Facet::Label, Choice::Name("nothing has it".into()));
        app.arrange(arrangement);
        app.command(&issue("alpha", "TEAM-10", "TEAM-12"));
        if !keys.is_empty() {
            app.type_keys(keys);
        }
        if closed {
            app.type_keys("secondary-w secondary-shift-t");
        } else {
            app.restarted();
            app.go(Action::Resume);
            app.allow_edits();
        }
        assert_eq!(app.place(), Some(("TEAM-10".into(), key.into())));
        let shown = app.shown();
        assert!(shown.contains("TEAM-12 Meadow") && shown.contains("Enable edits"));
        assert!(!shown.contains("Choose another issue."));
    }
}

#[gpui_kit::test]
fn an_open_root_chosen_over_next_tasks_or_help_is_shown(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.type_keys("secondary-2");
    for (key, panel) in [("n", "Unfinished issues"), ("h", "Canopy Study help")] {
        assert!(app.type_keys(key).contains(panel));
        let from = app.place().unwrap().0;
        let shown = app.go(Action::Recent(0));
        assert_ne!(app.place().unwrap().0, from);
        assert!(!shown.contains(panel) && shown.contains("Issue outline"), "{panel}");
    }
}

#[gpui_kit::test]
fn the_roots_menu_needs_a_tree_and_closes_with_it(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.go(Action::Roots);
    app.update(|s, _, _| assert!(!s.roots_open));
    app.go(Action::Resume);
    app.type_keys("b");
    app.update(|s, _, _| assert!(s.roots_open));
    app.go(Action::Pin);
    app.update(|s, _, _| assert!(s.roots_open));
    app.go(Action::Cancel);
    app.go(Action::Resume);
    app.update(|s, _, _| assert!(!s.roots_open));
}

#[gpui_kit::test]
fn a_root_is_the_same_however_its_letters_were_typed(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.update(|s, _, _| {
        s.change_pins(|pins| {
            pins.push("team-10".into());
            String::new()
        })
    });
    assert!(app.type_keys("b").contains("Unpin TEAM-10"));
    app.go(Action::Pin);
    assert!(app.stored().pinned.is_empty());
}

#[gpui_kit::test]
fn a_saved_copy_that_is_reopened_says_so(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.type_keys("secondary-w");
    app.restarted();
    app.go(Action::Resume);
    ANSWER.set(Box::new(|_, _, _| Err(OFFLINE)));
    app.v.executor().advance_clock(Duration::from_secs(300));
    let shown = app.type_keys("secondary-shift-t");
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    assert!(shown.contains("Updated 5 minutes ago"));
}

#[gpui_kit::test]
fn a_tree_read_for_a_closed_tab_is_not_read_twice(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.type_keys("secondary-w");
    std::fs::remove_dir_all(app.profile.trees()).unwrap();
    app.v.executor().advance_clock(Duration::from_secs(30));
    app.v.run_until_parked();
    OPENED.take();
    let shown = app.type_keys("secondary-shift-t");
    assert_eq!(OPENED.take(), ["TEAM-10"]);
    assert!(shown.contains("Updated just now") && shown.contains("Enable edits"));
    let trees = app.update(|s, _, _| s.trees.clone());
    assert!(trees.get(&account("alpha"), "TEAM-10").is_some());
}

#[gpui_kit::test]
fn a_closed_tab_does_not_bring_back_a_title_from_before_a_save(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.type_keys("secondary-w");
    std::fs::remove_dir_all(app.profile.trees()).unwrap();
    let reads = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = reads.clone();
    ANSWER.set(Box::new(move |_, root, _| {
        count.set(count.get() + u32::from(root == "TEAM-10"));
        if count.get() > 1 { Err(OFFLINE) } else { Ok(()) }
    }));
    // The save has to end while the tab is read. Which one ends first is up to chance.
    let overtaken = (0..100).any(|_| {
        reads.set(0);
        app.update(|s, w, cx| s.act(Action::Reopen, w, cx));
        app.desk(|desk, w, cx| {
            desk.type_title("Half typed", w, cx);
            desk.save_draft(w, cx);
        });
        app.v.run_until_parked();
        !app.problem().contains("because you are editing")
    });
    // The first answer is too old to show, and the second one didn't come.
    assert!(overtaken);
    assert_eq!(app.problem(), format!("TEAM-10 couldn't be opened. {OFFLINE}"));
    assert_eq!((app.roots(), reads.get()), (vec!["TEAM-20".into()], 2));
    ANSWER.set(Box::new(|_, _, _| Ok(())));
    app.type_keys("secondary-shift-t");
    assert_eq!(app.place().unwrap().0, "TEAM-10");
}

#[gpui_kit::test]
fn a_tab_that_was_missing_returns_to_its_place(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    ANSWER.set(Box::new(|_, root, _| match root {
        "TEAM-10" => Err("Provider unavailable."),
        _ => Ok(()),
    }));
    app.go(Action::Resume);
    assert_eq!(app.roots(), ["TEAM-20"]);
    app.update(|s, _, _| {
        s.change_pins(|pins| {
            pins.push("TEAM-10".into());
            String::new()
        })
    });
    ANSWER.set(Box::new(|_, _, _| Ok(())));
    app.go(Action::Pinned(0));
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    assert_eq!(app.arrangement().0, "lantern");
}

#[gpui_kit::test]
fn a_missing_tab_whose_tree_is_on_disk_by_now_opens_as_it_was_left(cx: &mut TestAppContext) {
    for by_command in [false, true] {
        let mut app = App::with_tree(cx);
        app.type_keys("r home down left");
        app.arrange(arranged());
        app.type_keys("/ x y z escape");
        let before = kept(&mut app, "TEAM-10");
        assert_eq!((before.0.as_str(), before.2.len()), ("xyz", 1));
        app.type_keys("secondary-2");
        app.go(Action::Cancel);
        // Its tree isn't written yet when the workspace opens.
        let (trees, later) = (app.profile.trees(), app.home.path().join("later"));
        std::fs::rename(&trees, &later).unwrap();
        ANSWER.set(Box::new(|_, root, _| match root {
            "TEAM-10" => Err(OFFLINE),
            _ => Ok(()),
        }));
        app.go(Action::Resume);
        assert_eq!(app.roots(), ["TEAM-20"]);
        std::fs::remove_dir_all(&trees).unwrap();
        std::fs::rename(&later, &trees).unwrap();
        if by_command {
            app.command(&issue("alpha", "TEAM-10", "TEAM-11"));
        } else {
            app.go(Action::Recent(0));
        }
        assert_eq!(app.place().unwrap().0, "TEAM-10");
        assert_eq!(kept(&mut app, "TEAM-10"), before, "{by_command}");
        assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
        // It is saved like that too.
        app.restarted();
        app.go(Action::Resume);
        assert_eq!(kept(&mut app, "TEAM-10"), before, "{by_command}");
    }
}

#[gpui_kit::test]
fn a_closed_tab_says_when_its_issue_is_hidden_now(cx: &mut TestAppContext) {
    for searched in [true, false] {
        let mut app = App::with_tree(cx);
        if searched {
            app.type_keys("down");
        } else {
            let mut arrangement = Arrangement::default();
            arrangement.filters.toggle(Facet::Status, Choice::Name("Active".into()));
            app.type_keys("r");
            app.arrange(arrangement);
            app.type_keys("home down");
        }
        assert_eq!(app.place().unwrap().1, "TEAM-11");
        app.type_keys("secondary-w");
        std::fs::remove_dir_all(app.profile.trees()).unwrap();
        ANSWER.set(Box::new(|_, _, rows| {
            rows[1]["status"] = json!("Waiting");
            rows[2]["status"] = json!("Waiting");
            rows[1]["title"] = json!("Lighthouse");
            Ok(())
        }));
        let shown = app.type_keys("secondary-shift-t");
        app.allow_edits();
        assert!(shown.contains("TEAM-11 is now hidden. Choose another issue."));
        assert!(!app.shown().contains("Enable edits"));
        // Showing every issue again leaves nothing to say.
        let shown = app.type_keys("r");
        assert!(!shown.contains("Choose another issue.") && shown.contains("Enable edits"));
    }
}

#[gpui_kit::test]
fn commands_know_the_roots_that_are_only_pinned_or_recent(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let command = issue("alpha", "TEAM-40", "TEAM-41");
    app.command(&command);
    assert_eq!(app.place(), None);
    app.go(Action::Cancel);
    app.update(|s, _, _| {
        s.change_pins(|pins| {
            pins.push("TEAM-40".into());
            String::new()
        })
    });
    app.command(&command);
    assert_eq!(app.place().unwrap(), ("TEAM-40".into(), "TEAM-41".into()));
}

#[gpui_kit::test]
fn a_command_opens_no_details_even_without_other_tabs(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.update(|s, _, _| {
        let mut workspace = Workspace::default();
        workspace.pinned.push("TEAM-40".into());
        s.store.put(&account("alpha"), Some(workspace)).unwrap();
    });
    app.command(&issue("alpha", "TEAM-40", "TEAM-41"));
    assert_eq!(app.place().unwrap(), ("TEAM-40".into(), "TEAM-41".into()));
    assert_eq!(app.desk(|desk, _, _| desk.tree("TEAM-40").unwrap().opened), None);
}
