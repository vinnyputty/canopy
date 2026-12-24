use crate::{
    account_window::{
        Account, Action,
        TREES_GONE, also,
        harness::{
            ANSWER, App, ONLINE, OPENED, REPLY, WRITTEN, account, clock, issue, open, view,
        },
        refreshing::CLOSED,
        workspace::{Store, Workspace},
    },
    accounts::{EXPIRED, Edits, OFFLINE},
    desk::{
        edit::Problem,
        position::{Goal, Position},
    },
    limits::Limit,
    live::Check,
    saved_trees::{SavedTrees, Turn},
};
use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    os::unix::fs::PermissionsExt,
    rc::Rc,
    time::Duration,
};

fn answer(change: impl Fn(&Account, &str, &mut Vec<Value>) -> Check<()> + 'static) {
    ANSWER.set(Box::new(change));
}
fn rename(title: &'static str) {
    answer(move |_, _, rows| {
        rows[0]["title"] = json!(title);
        Ok(())
    });
}
fn fail(reason: &'static str) {
    answer(move |_, _, _| Err(reason));
}
fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

impl App {
    pub(crate) fn pass(&mut self, count: u64) {
        for _ in 0..count {
            self.v.executor().advance_clock(seconds(1));
            self.v.run_until_parked();
        }
    }
    /// What was read during the next `count` seconds, and after how many of them.
    pub(crate) fn reads(&mut self, count: u64) -> Vec<(u64, String)> {
        OPENED.take();
        let mut reads = vec![];
        for second in 1..=count {
            self.pass(1);
            reads.extend(OPENED.take().into_iter().map(|root| (second, root)));
        }
        reads
    }
    /// Starts reading the tree on screen. The answer arrives when the test lets it.
    pub(crate) fn ask(&mut self) {
        OPENED.take();
        self.update(|s, w, cx| s.refresh_asked(w, cx));
        assert!(OPENED.with_borrow(|opened| opened.is_empty()));
    }
    fn title(&mut self, root: &str) -> String {
        self.desk(|desk, _, _| {
            let page = desk.tree(root).unwrap();
            page.issue(page.root).title
        })
    }
    /// Leaves the tree for the list of accounts.
    fn go_back(&mut self) {
        self.act(Action::Cancel);
        self.v.run_until_parked();
        OPENED.take();
    }
    pub(crate) fn limit(&mut self) -> Limit {
        self.update(|s, _, _| s.refreshing.as_ref().unwrap().account.limit.clone())
    }
    fn resume(&mut self) -> String {
        self.act(Action::Resume);
        self.shown()
    }
    /// The text a screen reader would announce when it changes.
    fn announced(&mut self) -> Vec<String> {
        fn collect(node: &Value, found: &mut Vec<String>) {
            if let Value::Object(fields) = node {
                let role = fields.get("role").and_then(Value::as_str);
                if matches!(role, Some("Status" | "Alert")) {
                    found.push(fields["label"].to_string());
                }
            }
            match node {
                Value::Object(fields) => fields.values().for_each(|n| collect(n, found)),
                Value::Array(nodes) => nodes.iter().for_each(|n| collect(n, found)),
                _ => {}
            }
        }
        let mut found = vec![];
        collect(&serde_json::from_str(&self.shown()).unwrap(), &mut found);
        assert!(!found.is_empty());
        found
    }
}

#[gpui_kit::test]
fn the_tree_on_screen_is_read_most_often(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let read = |second: u64, root: &str| (second, root.to_owned());
    assert_eq!(
        app.reads(125),
        [
            read(30, "TEAM-10"),
            read(60, "TEAM-10"),
            read(60, "TEAM-20"),
            read(90, "TEAM-10"),
            read(120, "TEAM-10"),
        ]
    );
    // In the background both are read less and less often, and coming back reads the one on screen.
    app.v.deactivate_window();
    assert_eq!(app.reads(300).len(), 4);
    app.update(|_, w, _| w.activate_window());
    OPENED.take();
    app.v.run_until_parked();
    assert_eq!(OPENED.take(), ["TEAM-10"]);
}

#[gpui_kit::test]
fn a_network_that_comes_back_is_noticed(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    ONLINE.set(false);
    assert_eq!(app.reads(600), []);
    let shown = app.shown();
    assert!(shown.contains("You're offline. This tree may be out of date."));
    assert!(shown.contains("Updated 10 minutes ago"));
    // Asking is always allowed, whatever this computer thinks of its network.
    fail(OFFLINE);
    app.ask();
    app.v.run_until_parked();
    assert_eq!(OPENED.take(), ["TEAM-10"]);
    app.pass(5);
    answer(|_, _, _| Ok(()));
    ONLINE.set(true);
    assert_eq!(app.reads(1)[0].1, "TEAM-10");
    assert!(!app.shown().contains("offline"));
}

#[gpui_kit::test]
fn a_root_saved_twice_is_read_once(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let tab = |root: &str| Position::filtered(root.into(), String::new());
    let tabs = ["TEAM-10", "team-10", "TEAM-20", "Team-20"].map(tab);
    let mut store = Store::new(&app.profile);
    store.refresh().unwrap();
    let saved = Workspace::sample(tabs.into(), &[]);
    store.put(&account("alpha"), Some(saved)).unwrap();
    app.update(|s, w, cx| s.reload(w, cx));
    app.v.run_until_parked();
    app.resume();
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
    assert_eq!(app.reads(30), [(30, "TEAM-10".into())]);
    app.go_back();
    app.update(|s, w, cx| {
        let saved = Workspace::sample(["TEAM-10", "TEAM-20", "Team-20"].map(tab).into(), &[]);
        s.store.put(&account("alpha"), Some(saved)).unwrap();
        s.act(Action::Resume, w, cx);
    });
    app.v.run_until_parked();
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
}

#[gpui_kit::test]
fn a_limited_account_waits_and_another_does_not(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    answer(|account, _, _| {
        if account.id != "id-alpha" {
            return Ok(());
        }
        account.limit.refused(clock(), Some(seconds(200)));
        Err("Read limit reached. Try again later.")
    });
    assert_eq!(app.reads(200), [(30, "TEAM-10".into())]);
    let shown = app.shown();
    assert!(shown.contains("Jira asked Canopy to slow down."));
    assert!(shown.contains("Next update in less than a minute."));
    OPENED.take();
    app.v.simulate_keystrokes("secondary-r");
    let waiting = "Jira asked Canopy to slow down. Try again in less than a minute.";
    assert!(app.shown().contains(waiting));
    assert_eq!(OPENED.take(), Vec::<String>::new());

    app.go_back();
    // A tree that isn't on this computer has to wait as well.
    app.update(|s, w, cx| {
        s.root.update(cx, |input, cx| input.set_value("TEAM-40", w, cx));
        s.act(Action::Open, w, cx);
    });
    assert!(app.shown().contains("Jira asked Canopy to slow down. Try again in 4 minutes."));
    app.act(Action::Select(1));
    app.resume();
    assert_eq!(app.reads(31).last(), Some(&(30, "OPS-10".into())));
    assert!(!app.shown().contains("slow down"));

    answer(|_, _, _| Ok(()));
    app.go_back();
    app.act(Action::Select(0));
    assert!(app.resume().contains("TEAM-20"));
}

#[gpui_kit::test]
fn the_tree_on_screen_is_first_after_a_pause(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.pass(59);
    answer(|account, _, _| {
        account.limit.refused(clock(), Some(seconds(10)));
        Err("Read limit reached. Try again later.")
    });
    assert_eq!(app.reads(1), [(1, "TEAM-10".into())]);
    answer(|_, _, _| Ok(()));
    let reads = app.reads(10);
    assert_eq!(reads, [(10, "TEAM-10".into()), (10, "TEAM-20".into())]);
    assert!(!app.shown().contains("slow down"));
}

#[gpui_kit::test]
fn an_expired_sign_in_is_not_tried_again_by_itself(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    answer(|account, _, _| {
        account.limit.sign_in_expired();
        Err(EXPIRED)
    });
    assert_eq!(app.reads(3600), [(30, "TEAM-10".into())]);
    let expired = "Your Jira sign-in expired or was revoked. Choose Reconnect to update this tree.";
    assert!(app.shown().contains(expired));
    app.v.simulate_keystrokes("secondary-r");
    assert!(app.shown().contains("Refresh failed."));
    assert_eq!(OPENED.take(), ["TEAM-10"]);
    assert_eq!(app.reads(3600), []);
}

#[gpui_kit::test]
fn asking_twice_reads_once_and_says_what_happened(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.ask();
    app.ask();
    let before = app.desk(|desk, _, _| desk.tree("TEAM-10").unwrap().clone());
    assert!(app.shown().contains("Up to date. Nothing changed."));
    assert_eq!(OPENED.take(), ["TEAM-10"]);
    assert!(app.desk(|desk, _, _| desk.tree("TEAM-10").unwrap().shares_data(&before)));
    rename("Quay");
    app.ask();
    assert!(app.shown().contains("Updated with changes."));
    // Asking during an automatic read waits for that one.
    app.pass(29);
    OPENED.take();
    app.update(|s, w, cx| {
        s.drive(w, cx);
        s.refreshing.as_mut().unwrap().schedule.hurry(clock() + seconds(30));
    });
    fail(OFFLINE);
    app.ask();
    let shown = app.shown();
    assert!(shown.contains("Refresh failed.") && shown.contains("Retry"));
    assert!(shown.contains("Canopy can't reach Jira. This tree may be out of date."));
    assert!(shown.contains("Quay"));
    rename("Pier");
    app.pass(30);
    let shown = app.shown();
    assert!(shown.contains("Pier") && shown.contains("Updated just now"));
    assert!(!shown.contains("Refresh failed.") && !shown.contains("Retry"));
}

#[gpui_kit::test]
fn a_draft_is_left_alone(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    rename("Quay");
    app.ask();
    app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
    app.v.run_until_parked();
    assert_eq!(OPENED.take(), ["TEAM-10"]);
    assert_eq!(app.title("TEAM-10"), "Harbor");
    // Nothing is read while it is open.
    assert_eq!(app.reads(300), []);
    assert!(app.shown().contains("Half typed"));
    app.desk(|desk, w, cx| desk.stop_typing(w, cx));
    app.v.run_until_parked();
    assert_eq!(OPENED.take()[0], "TEAM-10");
    assert_eq!(app.title("TEAM-10"), "Quay");
}

// The order in which the save and the read end differs from run to run.
#[gpui_kit::test(iterations = 20)]
fn an_answer_from_before_a_save_is_not_shown(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let reads = Rc::new(Cell::new(0));
    let count = reads.clone();
    answer(move |_, _, rows| {
        count.set(count.get() + 1);
        if count.get() > 1 {
            rows[0]["title"] = json!("Half typed");
        }
        Ok(())
    });
    REPLY.set(|| Ok(()));
    app.ask();
    app.desk(|desk, w, cx| {
        desk.type_title("Half typed", w, cx);
        desk.save_draft(w, cx);
    });
    app.v.run_until_parked();
    assert_eq!(reads.get(), 2);
    assert_eq!(app.title("TEAM-10"), "Half typed");
}

#[gpui_kit::test]
fn an_answer_goes_to_its_own_tab(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.ask();
    app.v.run_until_parked();
    rename("Quay");
    app.ask();
    app.v.simulate_keystrokes("secondary-2");
    let shown = app.shown();
    assert_eq!(app.place().unwrap().0, "TEAM-20");
    assert_eq!(app.title("TEAM-10"), "Quay");
    // So does the news about it.
    assert!(!shown.contains("Updated with changes.") && !shown.contains("Up to date."));
    assert_eq!(OPENED.take(), ["TEAM-10"]);
    assert_eq!(app.title("TEAM-20"), "Harbor");
}

#[gpui_kit::test]
fn an_answer_for_a_closed_tree_is_dropped(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let closed = app.update(|s, _, _| s.tree.clone().unwrap());
    app.ask();
    app.go_back();
    app.resume();
    app.ask();
    app.update(|s, w, cx| {
        let mut late = closed.read(cx).tree("TEAM-20").unwrap().clone();
        late.apply_titles(&[(late.issue(late.root).identity, "Late".into())].into());
        s.arrived(&closed, "team-20".into(), Ok((late, true)), w, cx);
    });
    // The read of the open tree is still the only one.
    app.v.run_until_parked();
    assert_eq!(OPENED.take(), ["TEAM-10"]);
    assert_eq!(app.title("TEAM-20"), "Harbor");
    app.go_back();
    assert_eq!(app.reads(300), []);
    assert!(app.update(|s, _, _| s.refreshing.is_none()));
}

#[gpui_kit::test]
fn nothing_is_read_on_the_way_out(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.desk(|desk, _, _| desk.hold_saving(true));
    app.terminate();
    app.v.run_until_parked();
    app.desk(|desk, _, _| desk.hold_saving(false));
    app.update(|s, w, cx| {
        assert!(s.stopping);
        s.drive(w, cx)
    });
    assert_eq!(app.reads(60), []);
}

#[gpui_kit::test]
fn the_reader_stays_where_they_were(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.v.simulate_keystrokes("secondary-2 down down enter");
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-22".into())));
    app.v.simulate_keystrokes("/ m e a");
    app.v.run_until_parked();
    answer(|_, root, rows| {
        if root == "TEAM-20" {
            let mut added = rows[1].clone();
            (added["id"], added["key"]) = (json!("29"), json!("TEAM-29"));
            rows.insert(1, added);
            rows[2]["title"] = json!("Lighthouse");
        }
        Ok(())
    });
    app.pass(30);
    let shown = app.shown();
    assert!(shown.contains("Updated just now"));
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-22".into())));
    app.v.simulate_keystrokes("d");
    app.v.run_until_parked();
    let (tabs, active) = app.desk(|desk, _, _| desk.capture());
    // Typing still goes to the search field.
    assert_eq!((tabs[active].query.as_str(), active), ("mead", 1));
    app.v.simulate_keystrokes("escape r");
    assert!(app.shown().contains("Lighthouse"));
    // The open issue goes away.
    app.v.simulate_keystrokes("end");
    assert_eq!(app.place().unwrap().1, "TEAM-22");
    answer(|_, _, rows| {
        rows.truncate(2);
        Ok(())
    });
    app.pass(30);
    // The root only stands in for it until the reader chooses.
    let lost = "TEAM-22 is no longer in this tree. Choose another issue.";
    let shown = app.shown();
    assert!(shown.contains(lost) && !shown.contains("Enable edits"));
    app.v.simulate_keystrokes("e");
    assert!(!app.desk(|desk, _, _| desk.editing()));
    // It is still said after a tab switch and another update.
    app.v.simulate_keystrokes("secondary-1");
    assert!(!app.shown().contains(lost));
    app.v.simulate_keystrokes("secondary-2 secondary-r");
    assert!(app.shown().contains(lost));
    app.v.simulate_keystrokes("down");
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-21".into())));
    let shown = app.shown();
    assert!(!shown.contains("Choose another issue.") && shown.contains("Enable edits"));
    app.v.simulate_keystrokes("e");
    assert!(app.desk(|desk, _, _| desk.editing()));
}

#[gpui_kit::test]
fn an_issue_that_no_longer_matches_the_search_is_not_replaced(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.desk(|desk, w, cx| {
        desk.show("TEAM-10", &Goal::Issue("TEAM-11".into()), None, w, cx);
    });
    // A handoff's issue would stay. The reader's own choice doesn't.
    app.v.simulate_keystrokes("up down");
    assert_eq!(app.place(), Some(("TEAM-10".into(), "TEAM-11".into())));
    assert!(app.shown().contains("Enable edits"));
    answer(|_, _, rows| {
        rows[1]["title"] = json!("Lighthouse");
        Ok(())
    });
    app.v.simulate_keystrokes("secondary-r");
    let shown = app.shown();
    assert!(shown.contains("TEAM-11 is now hidden. Choose another issue."));
    assert!(!shown.contains("Enable edits") && !shown.contains("Updated with changes."));
    app.v.simulate_keystrokes("/ secondary-a");
    app.v.simulate_input("lighthouse");
    let shown = app.shown();
    assert!(!shown.contains("Choose another issue.") && shown.contains("Enable edits"));
}

#[gpui_kit::test]
fn resetting_the_filters_brings_a_hidden_issue_back(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.desk(|desk, w, cx| {
        desk.show("TEAM-10", &Goal::Issue("TEAM-11".into()), None, w, cx);
    });
    app.v.simulate_keystrokes("up down");
    answer(|_, _, rows| {
        rows[1]["title"] = json!("Lighthouse");
        Ok(())
    });
    app.v.simulate_keystrokes("secondary-r");
    assert!(app.shown().contains("TEAM-11 is now hidden."));
    app.v.simulate_keystrokes("r");
    let shown = app.shown();
    assert!(!shown.contains("Choose another issue.") && shown.contains("Enable edits"));
    assert_eq!(app.place(), Some(("TEAM-10".into(), "TEAM-11".into())));
}

#[gpui_kit::test]
fn an_issue_that_comes_back_is_selected_again(cx: &mut TestAppContext) {
    let select = |app: &mut App| {
        app.desk(|desk, w, cx| {
            desk.show("TEAM-20", &Goal::Issue("TEAM-21".into()), None, w, cx);
        });
    };
    let lose = |app: &mut App| {
        answer(|_, _, rows| {
            rows.truncate(1);
            Ok(())
        });
        app.v.simulate_keystrokes("secondary-r");
        assert!(app.shown().contains("TEAM-21 is no longer in this tree."));
        answer(|_, _, _| Ok(()));
    };
    let mut app = App::with_tree(cx);
    let there = Some(("TEAM-20".to_owned(), "TEAM-21".to_owned()));
    select(&mut app);
    lose(&mut app);
    app.v.simulate_keystrokes("secondary-r");
    let shown = app.shown();
    assert!(!shown.contains("Choose another issue.") && shown.contains("Enable edits"));
    assert_eq!(app.place(), there);

    // It is still wanted after a visit to Accounts.
    lose(&mut app);
    app.go_back();
    app.resume();
    app.pass(1);
    assert_eq!(app.place(), there);

    // The person's own choice counts, even of the row that stood in for it.
    app.allow_edits();
    lose(&mut app);
    app.v.simulate_keystrokes("home secondary-r");
    app.shown();
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-20".into())));
}

#[gpui_kit::test]
fn an_issue_with_another_parent_and_key_is_still_selected_after_resume(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.desk(|desk, w, cx| {
        desk.show("TEAM-20", &Goal::Issue("TEAM-22".into()), None, w, cx);
    });
    app.go_back();
    std::fs::remove_dir_all(app.profile.trees()).unwrap();
    answer(|_, _, rows| {
        rows[2]["parent"] = rows[0]["key"].clone();
        rows[2]["key"] = json!("TEAM-99");
        Ok(())
    });
    let shown = app.resume();
    assert!(!shown.contains("Choose another issue."));
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-99".into())));
}

#[gpui_kit::test]
fn a_saved_title_that_hides_its_issue_keeps_the_next_edit_away_from_others(
    cx: &mut TestAppContext,
) {
    let mut app = App::with_tree(cx);
    app.desk(|desk, w, cx| {
        desk.show("TEAM-10", &Goal::Issue("TEAM-11".into()), None, w, cx);
    });
    app.v.simulate_keystrokes("up down");
    app.desk(|desk, w, cx| {
        desk.type_title("Lighthouse", w, cx);
        desk.save_draft(w, cx);
    });
    let shown = app.shown();
    let told = "Saved and verified. TEAM-11 is now hidden. Choose another issue.";
    assert!(shown.contains(told) && !shown.contains("Enable edits"));
    app.v.simulate_keystrokes("e");
    assert!(!app.desk(|desk, _, _| desk.editing()));
}

#[gpui_kit::test]
fn following_a_link_to_a_closed_root_shows_it_as_new(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let titled = |title: &'static str| {
        answer(move |_, root, rows| {
            if root == "TEAM-20" {
                rows[1]["links"] = json!([{"id": "1", "key": "FAR-1", "title": "Elsewhere",
                    "label": "blocks", "direction": "outward", "done": false}]);
            } else {
                rows[0]["title"] = json!(title);
            }
            Ok(())
        });
    };
    titled("Older");
    app.v.simulate_keystrokes("secondary-2 secondary-r");
    app.shown();
    let follow = |app: &mut App| {
        app.v.simulate_keystrokes("home down down down");
        assert_eq!(app.place(), Some(("TEAM-20".into(), "FAR-1".into())));
        app.v.simulate_keystrokes("o");
        let shown = app.shown();
        assert_eq!(app.place(), Some(("FAR-1".into(), "FAR-1".into())));
        shown
    };
    follow(&mut app);
    app.v.simulate_keystrokes("secondary-w secondary-2");
    app.pass(120);
    titled("Newer");
    // Nothing but the link itself may read it.
    ONLINE.set(false);
    let shown = follow(&mut app);
    assert!(shown.contains("Newer") && shown.contains("Updated just now"));
    assert_eq!(saved_title(&mut app, "alpha", "FAR-1").unwrap(), "Newer");
    ONLINE.set(true);
    app.update(|s, w, cx| s.drive(w, cx));
    let shown = app.drawn();
    assert!(!shown.contains(CLOSED) && shown.contains("Enable edits"));
}

#[gpui_kit::test]
fn links_that_could_not_be_read_stay(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let link = |rows: &mut Vec<Value>| {
        rows[1]["links"] = json!([{"id": "900", "key": "FAR-1", "title": "Elsewhere",
            "label": "blocks", "direction": "outward", "done": false}]);
    };
    answer(move |_, _, rows| {
        link(rows);
        Ok(())
    });
    // The search in the first tab hides links.
    app.v.simulate_keystrokes("secondary-2");
    app.pass(30);
    assert!(app.shown().contains("FAR-1"));
    answer(|_, _, rows| {
        rows[1]["linksIncomplete"] = json!(true);
        rows[2]["title"] = json!("Quay");
        Ok(())
    });
    app.pass(30);
    let shown = app.shown();
    assert!(shown.contains("FAR-1") && shown.contains("Quay"));
    assert!(shown.contains("Some issues or links are unavailable"));
    answer(|_, _, _| Ok(()));
    app.pass(30);
    assert!(!app.shown().contains("FAR-1"));
}

#[gpui_kit::test]
fn passing_time_announces_nothing(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let before = app.announced();
    app.pass(95);
    assert_eq!(app.announced(), before);
    fail(OFFLINE);
    app.pass(30);
    let old = app.announced();
    assert_ne!(old, before);
    app.pass(120);
    assert!(app.shown().contains("Updated 2 minutes ago"));
    assert_eq!(app.announced(), old);
}

#[gpui_kit::test]
fn a_saved_tree_is_shown_at_once_and_then_updated(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.go_back();
    app.pass(3 * 3600);
    rename("Quay");
    ONLINE.set(false);
    app.act(Action::Resume);
    let shown = app.shown();
    assert_eq!(OPENED.take(), Vec::<String>::new());
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
    assert!(shown.contains("Harbor") && shown.contains("Updated 3 hours ago"));
    assert!(shown.contains("You're offline. This tree may be out of date."));
    app.allow_edits();
    let refused = app.desk(|desk, w, cx| {
        desk.save_draft(w, cx);
        desk.draft(cx).is_none()
    });
    let shown = app.shown();
    assert!(refused && !shown.contains("Enable edits"));
    assert!(shown.contains("Editing is off until this tree updates"));
    ONLINE.set(true);
    app.pass(1);
    let shown = app.shown();
    assert_eq!(OPENED.take(), ["TEAM-10", "TEAM-20"]);
    assert!(shown.contains("Quay") && shown.contains("Updated just now"));
    assert!(shown.contains("Enable edits"));
    assert!(!shown.contains("saved on this computer") && !shown.contains("offline"));
}

#[gpui_kit::test]
fn a_saved_tree_says_so_until_it_is_updated(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.go_back();
    app.pass(2 * 3600);
    app.act(Action::Resume);
    // The first answer is still on its way.
    while app.place().is_none() {
        assert!(app.v.executor().tick());
    }
    app.v.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
        let shown = w.debug_a11y_tree_json().unwrap();
        assert!(shown.contains("Showing the tree saved on this computer until it updates."));
        assert!(shown.contains("Updated 2 hours ago · Updating…"));
    });
    assert!(!app.shown().contains("saved on this computer"));
    // If the read fails, the tree stays and says why.
    app.go_back();
    fail("Access denied.");
    let shown = app.resume();
    assert!(shown.contains("Harbor") && shown.contains("Retry"));
    assert!(shown.contains("This tree couldn't be updated. Access denied."));
}

#[gpui_kit::test]
fn a_missing_root_says_what_would_help(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    answer(|_, root, _| if root == "TEAM-10" { Err("Access denied.") } else { Ok(()) });
    app.resume();
    let denied = "TEAM-10 couldn't be opened. Access denied. Canopy will keep trying.";
    assert_eq!(app.problem(), denied);
    answer(|account, _, _| {
        account.limit.sign_in_expired();
        Err(EXPIRED)
    });
    app.pass(60);
    let expired = "TEAM-10 couldn't be opened. Access expired. Reconnect this account.";
    assert_eq!(app.problem(), expired);
}

#[gpui_kit::test]
fn a_missing_root_leaves_other_warnings_alone(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    answer(|_, root, _| if root == "TEAM-10" { Err("Access denied.") } else { Ok(()) });
    app.resume();
    let other = "Workspace is busy. Try again.";
    app.update(|s, _, _| s.problem = also(s.problem, other));
    answer(|_, root, _| if root == "TEAM-10" { Err(OFFLINE) } else { Ok(()) });
    app.pass(60);
    let reason = "Canopy can't reach Jira and will keep trying.";
    assert_eq!(app.problem(), format!("{other} TEAM-10 couldn't be opened. {reason}"));
    answer(|_, _, _| Ok(()));
    // The next action clears every message, but the root is still missing.
    app.act(Action::CancelView);
    assert_eq!(app.problem(), "");
    fail(OFFLINE);
    app.pass(30);
    assert_eq!(app.problem(), format!("TEAM-10 couldn't be opened. {reason}"));
    app.update(|s, _, _| s.problem = also(s.problem, other));
    answer(|_, _, _| Ok(()));
    app.pass(240);
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
    assert_eq!(app.problem(), other);
}

#[gpui_kit::test]
fn without_a_saved_tree_only_the_reason_is_shown(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    fail(OFFLINE);
    assert!(app.resume().contains(OFFLINE));
    assert_eq!(app.place(), None);
    assert_eq!(OPENED.take(), ["TEAM-10", "TEAM-20"]);
    answer(|_, root, _| if root == "TEAM-10" { Err(OFFLINE) } else { Ok(()) });
    let shown = app.resume();
    let missing =
        "TEAM-10 couldn't be opened. Canopy can't reach Jira and will keep trying.";
    assert!(shown.contains(missing));
    assert_eq!(app.roots(), ["TEAM-20"]);
    // It takes its old place among the tabs, and the tab on screen stays.
    app.act(Action::Tasks);
    app.act(Action::Cancel);
    let saved = app.saved();
    assert!(saved.find("\"TEAM-10\"") < saved.find("\"TEAM-20\""));
    app.resume();
    answer(|_, _, _| Ok(()));
    app.pass(60);
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
    assert_eq!(app.place().unwrap().0, "TEAM-20");
    assert_eq!(app.problem(), "");
}

#[gpui_kit::test]
fn a_command_uses_a_saved_tree_only_if_it_has_the_issue(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.command(&view("later"));
    app.go_back();
    fail(OFFLINE);
    assert_eq!(app.command(&issue("alpha", "TEAM-20", "TEAM-21")), "shown");
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-21".into())));
    assert!(app.shown().contains("Canopy can't reach Jira."));
    app.go_back();
    answer(|_, _, rows| {
        let mut added = rows[1].clone();
        (added["id"], added["key"]) = (json!("29"), json!("TEAM-29"));
        rows.push(added);
        Ok(())
    });
    app.command(&issue("alpha", "TEAM-20", "TEAM-29"));
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-29".into())));
    assert_eq!(OPENED.take()[0], "TEAM-20");
    app.go_back();
    app.command(&issue("alpha", "TEAM-20", "TEAM-28"));
    assert_eq!(app.place(), None);

    // The same goes for a tree that is added to the open ones.
    app.resume();
    app.v.simulate_keystrokes("secondary-1");
    app.desk(|desk, w, cx| {
        desk.show("TEAM-10", &Goal::Issue("TEAM-10".into()), None, w, cx);
    });
    fail(OFFLINE);
    app.desk(|desk, w, cx| {
        desk.show("TEAM-30", &Goal::Issue("TEAM-30".into()), None, w, cx);
    });
    app.v.simulate_keystrokes("secondary-w");
    let kept = app.roots();
    assert_eq!(kept.len(), 2);
    app.update(|s, _, _| {
        let trees = s.trees.clone();
        assert!(trees.get(&account("alpha"), "TEAM-30").is_some());
    });
    app.command(&issue("alpha", "TEAM-30", "TEAM-32"));
    assert_eq!(app.place(), Some(("TEAM-30".into(), "TEAM-32".into())));
    let added: Vec<_> = kept.into_iter().chain(["TEAM-30".into()]).collect();
    assert_eq!(app.roots(), added);
    assert!(app.shown().contains("Canopy can't reach Jira."));
    assert!(!app.shown().contains("Enable edits"));
}

#[gpui_kit::test(iterations = 10)]
fn a_command_reads_an_open_tree_again_before_it_gives_up(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    // A refresh is under way, and what it found is from before the issue was there.
    app.v.simulate_keystrokes("secondary-2");
    app.ask();
    while OPENED.with_borrow(|opened| opened.is_empty()) {
        assert!(app.v.executor().tick());
    }
    answer(|_, _, rows| {
        let mut added = rows[1].clone();
        (added["id"], added["key"]) = (json!("29"), json!("TEAM-29"));
        rows.push(added);
        Ok(())
    });
    assert_eq!(app.command(&issue("alpha", "TEAM-20", "TEAM-29")), "shown");
    let reads = OPENED.take();
    assert!(reads.len() >= 2 && reads.iter().all(|root| root == "TEAM-20"), "{reads:?}");
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-29".into())));
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
    let shown = app.shown();
    assert!(shown.contains("Updated just now") && app.problem().is_empty());
    let (saved, _) = app
        .update(|s, _, _| s.trees.clone())
        .get(&account("alpha"), "TEAM-20")
        .unwrap();
    assert!(Goal::Issue("TEAM-29".into()).is_in(&saved));
    // Links that this read misses are still known.
    answer(|_, _, rows| {
        rows[1]["links"] = json!([{"id": "900", "key": "FAR-1", "title": "Elsewhere",
            "label": "blocks", "direction": "outward", "done": false}]);
        Ok(())
    });
    app.v.simulate_keystrokes("secondary-r");
    assert!(app.shown().contains("FAR-1"));
    answer(|_, _, rows| {
        rows[1]["linksIncomplete"] = json!(true);
        rows[2]["key"] = json!("TEAM-27");
        Ok(())
    });
    app.command(&issue("alpha", "TEAM-20", "TEAM-27"));
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-27".into())));
    assert!(app.shown().contains("FAR-1"));
    app.v.simulate_keystrokes("down up");
    OPENED.take();
    // It really isn't there.
    app.command(&issue("alpha", "TEAM-20", "TEAM-28"));
    assert_eq!(OPENED.take(), ["TEAM-20"]);
    assert_eq!(app.place().unwrap().0, "TEAM-20");
    assert!(!app.problem().is_empty());
    // An issue that is there needs no read.
    app.command(&issue("alpha", "TEAM-20", "TEAM-21"));
    assert_eq!(OPENED.take(), Vec::<String>::new());
    assert_eq!(app.problem(), "");
}

#[gpui_kit::test]
fn an_answer_does_not_replace_a_newer_one(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.ask();
    app.update(|s, _, cx| {
        let tree = s.tree.clone().unwrap();
        let mut newer = tree.read(cx).tree("TEAM-10").unwrap().clone();
        newer.apply_titles(&[(newer.issue(newer.root).identity, "Newer".into())].into());
        s.accept(&tree, "team-10", &newer, Turn::next(), true, cx);
        let older = open(&account("alpha"), "TEAM-10").unwrap().2;
        s.accept(&tree, "team-10", &older, Turn::default(), true, cx);
        OPENED.take();
    });
    assert_eq!(app.title("TEAM-10"), "Newer");
    app.v.run_until_parked();
    // The older answer was dropped, so it took another read to answer the person.
    assert_eq!(OPENED.take(), ["TEAM-10", "TEAM-10"]);
}

/// Closes the tab of `TEAM-20` and brings it back with `then` in between.
fn reopen(app: &mut App, then: impl FnOnce(&mut App)) {
    app.v.simulate_keystrokes("secondary-2 secondary-w");
    assert_eq!(app.roots(), ["TEAM-10"]);
    then(app);
    app.v.simulate_keystrokes("secondary-[");
    assert_eq!(app.place().unwrap().0, "TEAM-20");
}

#[gpui_kit::test]
fn a_closed_tab_comes_back_with_its_age(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let saved = |app: &mut App| {
        let trees = app.update(|s, _, _| s.trees.clone());
        let (page, _) = trees.get(&account("alpha"), "TEAM-20").unwrap();
        page.issue(page.root).title
    };
    reopen(&mut app, |app| {
        app.pass(40 * 60);
        // Something else, such as Next tasks, saved a newer tree in the meantime.
        app.update(|s, _, cx| {
            let mut newer = s.trees.get(&account("alpha"), "TEAM-20").unwrap().0;
            newer.apply_titles(&[(newer.issue(newer.root).identity, "Newer".into())].into());
            let permit = s.trees.permit(&account("alpha")).unwrap();
            s.trees.put(&permit, &newer, Turn::next(), s.now(cx), true).unwrap();
        });
        ONLINE.set(false);
        app.pass(1);
    });
    let shown = app.shown();
    assert!(shown.contains("Updated 40 minutes ago") && !shown.contains("Enable edits"));
    assert_eq!(saved(&mut app), "Newer");
    ONLINE.set(true);
    app.pass(1);
    let shown = app.shown();
    assert!(shown.contains("Updated just now") && shown.contains("Enable edits"));

    // It is read at once, however short the tab was closed, and says what it is until then.
    app.v.simulate_keystrokes("secondary-w");
    app.desk(|desk, w, cx| desk.go_back(w, cx));
    let shown = app.drawn();
    assert!(shown.contains(CLOSED) && shown.contains("Updated just now · Updating…"));
    OPENED.take();
    assert!(!app.shown().contains(CLOSED));
    assert_eq!(OPENED.take(), ["TEAM-20"]);
}

#[gpui_kit::test]
fn an_answer_for_a_closed_tab_is_there_when_it_comes_back(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.v.simulate_keystrokes("secondary-2");
    rename("Quay");
    app.ask();
    reopen(&mut app, |app| {
        app.v.run_until_parked();
        fail(OFFLINE);
    });
    assert_eq!(app.title("TEAM-20"), "Quay");
}

#[gpui_kit::test]
fn nothing_is_edited_while_it_could_not_be_saved(cx: &mut TestAppContext) {
    let states: [(fn(&mut App), fn(&mut App), &str); 3] = [
        (|_| ONLINE.set(false), |_| ONLINE.set(true), "You're offline."),
        (
            |app| app.limit().refused(clock(), Some(seconds(300))),
            |app| app.pass(300),
            "Jira asked Canopy to slow down.",
        ),
        (
            |app| app.limit().sign_in_expired(),
            |app| app.limit().answered(clock()),
            "Your Jira sign-in expired",
        ),
    ];
    for (start, end, reason) in states {
        let mut app = App::with_tree(cx);
        WRITTEN.take();
        assert!(app.shown().contains("Enable edits"));
        start(&mut app);
        app.pass(1);
        let shown = app.shown();
        assert!(shown.contains(reason) && !shown.contains("Enable edits"), "{reason}");
        assert!(shown.contains("Editing is off until this tree updates"));
        app.v.simulate_keystrokes("e");
        assert!(!app.desk(|desk, _, _| desk.editing()));
        end(&mut app);
        app.pass(1);
        assert!(app.shown().contains("Enable edits"), "{reason}");

        // An editor that was open already keeps the text and can send it later.
        app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
        start(&mut app);
        app.pass(1);
        app.desk(|desk, w, cx| desk.save_draft(w, cx));
        let shown = app.shown();
        let told = format!("Change was not sent. {reason}");
        assert!(shown.contains(&told) && shown.contains("Half typed") && shown.contains("Retry"));
        assert_eq!(WRITTEN.take(), Vec::<String>::new());
        end(&mut app);
        app.pass(1);
        app.desk(|desk, w, cx| desk.save_draft(w, cx));
        app.v.run_until_parked();
        assert_eq!(WRITTEN.take(), ["Half typed"], "{reason}");
    }
}

#[gpui_kit::test]
fn an_unconfirmed_save_stays_unconfirmed_while_offline(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    REPLY.set(|| Err(Problem::Unknown));
    app.desk(|desk, w, cx| {
        desk.type_title("Half typed", w, cx);
        desk.save_draft(w, cx);
    });
    assert!(app.shown().contains("Save unconfirmed."));
    ONLINE.set(false);
    app.pass(1);
    WRITTEN.take();
    app.v.simulate_keystrokes("enter");
    let shown = app.shown();
    assert!(shown.contains("Save unconfirmed, and Canopy can't check it right now. You're offline."));
    assert!(shown.contains("Try Check again later, or look at the issue in Jira."));
    assert_eq!(WRITTEN.take(), Vec::<String>::new());
    ONLINE.set(true);
    app.pass(1);
    assert!(app.shown().contains("Save unconfirmed. Check before retrying."));
    REPLY.set(|| Err(Problem::Unchecked(EXPIRED)));
    app.v.simulate_keystrokes("enter");
    let shown = app.shown();
    assert!(shown.contains(&format!("Canopy can't check it right now. {EXPIRED}")), "{shown}");
    assert_eq!(WRITTEN.take(), ["Half typed"]);
    REPLY.set(|| Ok(()));
    app.v.simulate_keystrokes("enter");
    app.v.run_until_parked();
    assert_eq!(WRITTEN.take(), ["Half typed"]);
}

#[gpui_kit::test]
fn a_saved_title_reaches_the_disk_at_once(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    rename("Half typed");
    REPLY.set(|| Ok(()));
    app.desk(|desk, w, cx| {
        desk.type_title("Half typed", w, cx);
        desk.save_draft(w, cx);
    });
    app.v.run_until_parked();
    assert_eq!(OPENED.take(), Vec::<String>::new());
    let trees = app.update(|s, _, _| s.trees.clone());
    let (page, _) = trees.get(&account("alpha"), "TEAM-10").unwrap();
    let page = page.issue(page.selected);
    assert_eq!(page.title, "Half typed");
    // An update takes back only what was said about another update.
    app.pass(30);
    assert_eq!(OPENED.take(), ["TEAM-10"]);
    assert!(app.shown().contains("Saved and verified"));
}

#[gpui_kit::test]
fn a_waiting_tree_does_not_replace_its_newer_copy_on_disk(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    answer(|_, root, _| if root == "TEAM-20" { Err(OFFLINE) } else { Ok(()) });
    reopen(&mut app, |app| {
        app.update(|s, _, cx| {
            let mut newer = s.trees.get(&account("alpha"), "TEAM-20").unwrap().0;
            newer.apply_titles(&[(newer.issue(newer.root).identity, "Newer".into())].into());
            let permit = s.trees.permit(&account("alpha")).unwrap();
            s.trees.put(&permit, &newer, Turn::next(), s.now(cx), true).unwrap();
        });
    });
    app.v.simulate_keystrokes("secondary-1");
    app.desk(|desk, w, cx| {
        desk.type_title("Half typed", w, cx);
        desk.save_draft(w, cx);
    });
    app.v.run_until_parked();
    assert_eq!(app.title("TEAM-20"), "Harbor");
    let trees = app.update(|s, _, _| s.trees.clone());
    let (page, _) = trees.get(&account("alpha"), "TEAM-20").unwrap();
    assert_eq!(page.issue(page.root).title, "Newer");
}

#[gpui_kit::test]
fn an_issue_lost_while_away_is_not_replaced(cx: &mut TestAppContext) {
    for (query, hidden) in [("", false), ("lantern", true)] {
        let mut app = App::with_tree(cx);
        app.desk(|desk, w, cx| {
            desk.show("TEAM-20", &Goal::Issue("TEAM-21".into()), None, w, cx);
        });
        if hidden {
            app.v.simulate_keystrokes("/");
            app.v.simulate_input(query);
            app.v.simulate_keystrokes("escape");
        }
        assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-21".into())));
        app.go_back();
        std::fs::remove_dir_all(app.profile.trees()).unwrap();
        answer(move |_, _, rows| {
            if hidden {
                rows[1]["title"] = json!("Lighthouse");
                rows[0]["title"] = json!("Lantern");
            } else {
                rows.truncate(1);
            }
            Ok(())
        });
        let shown = app.resume();
        app.allow_edits();
        let place = if hidden { "now hidden" } else { "no longer in this tree" };
        let lost = format!("TEAM-21 is {place}. Choose another issue.");
        assert!(shown.contains(&lost), "{lost}");
        app.v.simulate_keystrokes("e");
        assert!(!app.desk(|desk, _, _| desk.editing()));
        // The person's own choice counts, even of the same row.
        app.v.simulate_keystrokes("home");
        assert!(!app.shown().contains("Choose another issue."));
    }
}

#[gpui_kit::test]
fn open_details_scroll_back_once_their_text_is_there(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    answer(|_, _, rows| {
        rows[0]["body"] = json!("A line of text.\n\n".repeat(200));
        Ok(())
    });
    app.v.simulate_keystrokes("secondary-2 secondary-r home enter");
    app.shown();
    app.v.simulate_keystrokes("pagedown pagedown pagedown");
    app.shown();
    let offset = app.desk(|desk, _, _| desk.body_offset());
    assert_eq!(offset, -3. * 76.);
    app.go_back();
    ONLINE.set(false);
    for _ in 0..2 {
        // Leaving again before the text is there must not lose the place either.
        let shown = app.resume();
        assert!(shown.contains("This computer keeps no descriptions"));
        app.shown();
        app.go_back();
    }
    app.resume();
    app.v.simulate_keystrokes("secondary-1");
    app.shown();
    app.v.simulate_keystrokes("secondary-2");
    app.shown();
    ONLINE.set(true);
    app.pass(1);
    app.shown();
    app.shown();
    assert_eq!(app.desk(|desk, _, _| desk.body_offset()), offset);
}

#[gpui_kit::test]
fn old_news_goes_away_when_nothing_changed(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    fail(OFFLINE);
    app.v.simulate_keystrokes("secondary-r");
    assert!(app.shown().contains("Refresh failed."));
    // It is as true after another failure, which has nothing new to announce.
    app.pass(30);
    assert!(app.shown().contains("Refresh failed."));
    answer(|_, _, _| Ok(()));
    app.pass(30);
    assert!(!app.shown().contains("Refresh failed."));
    app.v.simulate_keystrokes("secondary-r");
    assert!(app.shown().contains("Up to date."));
    app.pass(60);
    assert!(app.shown().contains("Up to date."));

    app.limit().refused(clock(), Some(seconds(90)));
    app.v.simulate_keystrokes("secondary-r");
    assert!(app.shown().contains("Try again in 2 minutes."));
    app.pass(91);
    assert!(!app.shown().contains("Try again in"));
    app.limit().refused(clock(), Some(seconds(90)));
    app.v.simulate_keystrokes("secondary-r");
    fail(OFFLINE);
    app.pass(91);
    assert!(!app.shown().contains("Try again in"));
}

#[gpui_kit::test]
fn a_read_that_breaks_is_reported_and_tried_again(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    answer(|_, _, _| panic!("a defect that this test puts there"));
    app.v.simulate_keystrokes("secondary-r");
    let shown = app.shown();
    assert!(shown.contains("This tree couldn't be updated. Something went wrong inside Canopy."));
    assert!(shown.contains("Retry") && !shown.contains("Updating…"));
    rename("Quay");
    app.pass(30);
    let shown = app.shown();
    assert!(shown.contains("Quay") && shown.contains("Updated just now"));
    assert!(!shown.contains("went wrong"));
    // The same goes for a tree that is not open yet.
    app.go_back();
    std::fs::remove_dir_all(app.profile.trees()).unwrap();
    answer(|_, _, _| panic!("a defect that this test puts there"));
    app.resume();
    assert_eq!(app.problem(), "Something went wrong inside Canopy.");
    // Nor does a tab that is still missing stop the others, or itself, for good.
    answer(|_, root, _| if root == "TEAM-20" { Err(OFFLINE) } else { Ok(()) });
    assert!(app.resume().contains("Harbor"));
    app.update(|s, _, _| s.services.open = |_, _| panic!("a defect that this test puts there"));
    app.pass(60);
    let reason = "Something went wrong inside Canopy. Canopy will keep trying.";
    assert_eq!(app.problem(), format!("TEAM-20 couldn't be opened. {reason}"));
    app.update(|s, _, _| s.services.open = open);
    answer(|_, _, _| Ok(()));
    app.pass(240);
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
    // Saving the accounts is no read, but it must not leave the window waiting either.
    app.go_back();
    app.update(|s, _, _| s.services.save = |_, _| panic!("a defect that this test puts there"));
    app.act(Action::Remove(1));
    app.act(Action::Confirm(1));
    app.v.run_until_parked();
    assert!(app.problem().starts_with("Something went wrong inside Canopy."));
    assert!(!app.update(|s, _, _| s.pending));
}

#[gpui_kit::test]
fn next_tasks_saves_what_it_reads(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.go_back();
    std::fs::remove_dir_all(app.profile.trees()).unwrap();
    answer(|_, root, rows| {
        if root == "TEAM-20" {
            rows[1]["linksIncomplete"] = json!(true);
        }
        Ok(())
    });
    app.act(Action::Tasks);
    app.v.run_until_parked();
    let trees = app.update(|s, _, _| s.trees.clone());
    let saved = |name: &str, root: &str| trees.get(&account(name), root);
    assert_eq!(saved("alpha", "TEAM-30").unwrap().1, clock());
    assert!(saved("alpha", "TEAM-10").is_some() && saved("beta", "OPS-10").is_some());
    // Links that could not be read would look removed.
    assert!(saved("alpha", "TEAM-20").is_none());
}

#[gpui_kit::test]
fn next_tasks_falls_back_to_saved_trees(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.go_back();
    fail(OFFLINE);
    app.act(Action::Tasks);
    let shown = app.shown();
    assert!(shown.contains("Meadow") && shown.contains("copies saved on this computer"));
    assert!(shown.contains("Some saved roots are unavailable"));
}

#[gpui_kit::test]
fn a_tree_that_cannot_be_saved_says_so(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let folder = app.profile.trees().read_dir().unwrap().next().unwrap();
    let folder = folder.unwrap().path();
    let allow = |mode| {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap()
    };
    allow(0o500);
    rename("Quay");
    app.pass(30);
    let failed = app.shown();
    allow(0o700);
    assert!(failed.contains("Quay") && failed.contains("Not saved for offline use."));
    app.pass(30);
    assert!(!app.shown().contains("Not saved for offline use."));
    // A save of a tree that is closed by now says nothing about the one on screen.
    app.update(|s, _, cx| {
        s.saves.waiting += 1;
        s.saved((cx.entity_id(), "team-10".into()), Some("Not saved for offline use."), cx);
    });
    assert!(!app.shown().contains("Not saved for offline use."));
}

#[gpui_kit::test]
fn disconnecting_removes_drafts_once_the_account_is_gone(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let (drafts, alpha, beta) = app.update(|s, _, _| {
        let [alpha, beta] = [0, 1].map(|n| s.book.entries[n].clone());
        (s.drafts.clone(), alpha, beta)
    });
    for account in [&alpha, &beta] {
        let permit = drafts.permit(account).unwrap();
        drafts.put(&permit, &crate::model::ALL[0], "Hello", None, Turn::next()).unwrap();
    }
    app.go_back();
    app.update(|s, _, _| s.services.save = |_, _| Err("The Keychain said no."));
    app.act(Action::Remove(1));
    app.act(Action::Confirm(1));
    app.v.run_until_parked();
    assert!(drafts.has_any(&beta));
    app.update(|s, _, _| s.services.save = |book, _| Ok(book));
    app.act(Action::Cancel);
    app.act(Action::Remove(1));
    app.act(Action::Confirm(1));
    app.v.run_until_parked();
    assert_eq!(app.problem(), "");
    assert!(!drafts.has_any(&beta) && drafts.has_any(&alpha));

    let folder = app.profile.drafts().read_dir().unwrap().next().unwrap().unwrap().path();
    let allow = |mode| {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap()
    };
    allow(0o500);
    app.act(Action::Remove(0));
    app.act(Action::Confirm(0));
    app.v.run_until_parked();
    allow(0o700);
    let problem = app.problem();
    assert!(problem.starts_with("The account was disconnected. Its drafts were not removed."));
}

#[gpui_kit::test]
fn the_question_before_disconnecting_mentions_drafts(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.desk(|desk, w, cx| desk.start_comment(w, cx));
    app.shown();
    app.v.simulate_input("Hello");
    app.press("escape");
    app.go_back();
    let drafts = "drafts of comments and descriptions in this account will be deleted.";
    app.act(Action::Remove(0));
    assert!(app.drawn().contains(&format!("Any {drafts}")));
    assert!(app.shown().contains(&format!("Your {drafts}")));
    app.act(Action::Cancel);
    app.act(Action::Remove(1));
    assert!(app.drawn().contains(&format!("Any {drafts}")));
    assert!(!app.shown().contains(drafts));
}

#[gpui_kit::test]
fn disconnecting_removes_saved_trees(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.go_back();
    app.act(Action::Select(1));
    app.resume();
    let accounts = |app: &App| app.profile.trees().read_dir().unwrap().count();
    assert_eq!(accounts(&app), 2);
    // An answer that is still on its way must not bring them back.
    rename("Quay");
    app.ask();
    app.act(Action::Remove(1));
    assert!(app.shown().contains("the issue trees saved on this computer"));
    // The trees are gone before the account is, so nothing can stop between the two and leave them.
    app.update(|s, _, _| {
        s.services.save = |_, profile| {
            assert_eq!(profile.trees().read_dir().unwrap().count(), 1);
            Err("The Keychain said no.")
        }
    });
    app.act(Action::Confirm(1));
    app.v.run_until_parked();
    assert_eq!(app.problem(), format!("The Keychain said no. {TREES_GONE}"));
    app.update(|s, _, _| s.services.save = |book, _| Ok(book));
    app.act(Action::Cancel);
    app.act(Action::Remove(1));
    app.act(Action::Confirm(1));
    app.v.run_until_parked();
    assert_eq!(accounts(&app), 1);
    assert_eq!(app.problem(), "");

    let folder = app.profile.trees().read_dir().unwrap().next().unwrap();
    let folder = folder.unwrap().path();
    let allow = |mode| {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap()
    };
    allow(0o500);
    app.update(|s, _, _| s.services.save = |_, _| Err("The Keychain said no."));
    app.act(Action::Remove(0));
    app.act(Action::Confirm(0));
    app.v.run_until_parked();
    let problem = app.problem();
    assert!(problem.starts_with("The Keychain said no. Its saved issue trees were not removed."));
    assert!(problem.contains(folder.to_str().unwrap()));
    app.update(|s, _, _| s.services.save = |book, _| Ok(book));
    app.act(Action::Cancel);
    app.act(Action::Remove(0));
    app.act(Action::Confirm(0));
    app.v.run_until_parked();
    allow(0o700);
    let problem = app.problem();
    assert!(problem.starts_with("The account was disconnected. Its saved issue trees were not"));
    assert!(problem.contains(folder.to_str().unwrap()));
}

#[gpui_kit::test]
fn a_session_only_account_leaves_nothing_behind(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.update(|s, _, _| s.book.entries[0].temporary = true);
    app.update(|s, w, cx| {
        s.root.update(cx, |input, cx| input.set_value("TEAM-10", w, cx));
        s.act(Action::Open, w, cx);
    });
    app.pass(30);
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    assert_eq!(OPENED.take(), ["TEAM-10", "TEAM-10"]);
    assert!(!app.profile.trees().exists());
}

#[gpui_kit::test]
fn the_tab_that_was_on_screen_comes_first(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.v.simulate_keystrokes("secondary-2");
    app.go_back();
    std::fs::remove_dir_all(app.profile.trees()).unwrap();
    app.resume();
    assert_eq!(OPENED.take(), ["TEAM-20", "TEAM-10"]);
    assert_eq!(app.place().unwrap().0, "TEAM-20");
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);

    // A root that was just refused is not asked for again at once.
    app.go_back();
    std::fs::remove_dir_all(app.profile.trees()).unwrap();
    answer(|_, root, _| if root == "TEAM-20" { Err(OFFLINE) } else { Ok(()) });
    app.resume();
    assert_eq!(OPENED.take(), ["TEAM-20", "TEAM-10"]);
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    assert!(app.problem().starts_with("TEAM-20 couldn't be opened."));
}

#[gpui_kit::test]
fn a_task_is_opened_from_a_saved_tree_only_if_it_is_there(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.go_back();
    answer(|_, _, rows| {
        let mut added = rows[1].clone();
        (added["id"], added["key"]) = (json!("29"), json!("TEAM-29"));
        rows.push(added);
        Ok(())
    });
    let open = |app: &mut App, key: &str| {
        let position = Position::task("TEAM-20".into(), key.into());
        app.update(|s, w, cx| {
            s.open_workspace(0, Some(("TEAM-20".into(), Some(position))), w, cx)
        });
        while app.place().is_none() {
            assert!(app.v.executor().tick());
        }
        OPENED.take()
    };
    assert_eq!(open(&mut app, "TEAM-21"), Vec::<String>::new());
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-21".into())));
    app.v.run_until_parked();
    std::fs::remove_dir_all(app.profile.trees()).unwrap();
    app.go_back();
    answer(|_, _, _| Ok(()));
    app.resume();
    app.go_back();
    answer(|_, _, rows| {
        let mut added = rows[1].clone();
        (added["id"], added["key"]) = (json!("28"), json!("TEAM-28"));
        rows.push(added);
        Ok(())
    });
    assert_eq!(open(&mut app, "TEAM-28"), ["TEAM-20"]);
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-28".into())));
}

/// Gives the saved tree of `root` another title, as a newer read or a save would.
fn put_newer(trees: &SavedTrees, name: &str, root: &str, title: &str) {
    let account = account(name);
    let (mut page, loaded) = trees.get(&account, root).unwrap();
    page.apply_titles(&[(page.issue(page.root).identity, title.into())].into());
    let permit = trees.permit(&account).unwrap();
    trees.put(&permit, &page, Turn::next(), loaded, true).unwrap();
}
fn saved_title(app: &mut App, name: &str, root: &str) -> Option<String> {
    let trees = app.update(|s, _, _| s.trees.clone());
    let (page, _) = trees.get(&account(name), root)?;
    Some(page.issue(page.root).title)
}

#[gpui_kit::test]
fn next_tasks_brings_back_no_tree_of_a_disconnected_account(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.go_back();
    let trees = app.update(|s, _, _| s.trees.clone());
    // Beta is disconnected while alpha's trees are still being read.
    answer(move |_, root, _| {
        if root == "TEAM-10" {
            trees.disconnect(&account("beta")).unwrap();
        }
        Ok(())
    });
    app.act(Action::Tasks);
    app.v.run_until_parked();
    assert!(OPENED.take().contains(&"OPS-10".into()));
    assert!(saved_title(&mut app, "beta", "OPS-10").is_none());
    assert!(saved_title(&mut app, "alpha", "TEAM-30").is_some());
}

#[gpui_kit::test]
fn next_tasks_does_not_replace_a_newer_saved_tree(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.go_back();
    let trees = app.update(|s, _, _| s.trees.clone());
    answer(move |_, root, _| {
        if root == "TEAM-10" {
            put_newer(&trees, "alpha", root, "Newer");
        }
        Ok(())
    });
    app.act(Action::Tasks);
    app.v.run_until_parked();
    assert_eq!(saved_title(&mut app, "alpha", "TEAM-10").unwrap(), "Newer");
}

#[gpui_kit::test(iterations = 20)]
fn trees_are_saved_one_at_a_time(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    std::fs::remove_dir_all(app.profile.trees()).unwrap();
    app.update(|s, _, _| {
        for root in ["TEAM-10", "TEAM-20", "TEAM-30", "TEAM-40"] {
            let (_, _, page) = open(&account("alpha"), root).unwrap();
            s.save_tree(page, Turn::next(), clock(), true);
        }
    });
    loop {
        let folders = app.profile.trees().read_dir().into_iter().flatten().flatten();
        let written: usize = folders.map(|folder| folder.path().read_dir().unwrap().count()).sum();
        let ended = 4 - app.update(|s, _, _| s.saves.waiting);
        assert!(written <= ended + 1, "{written} trees were written after {ended} saves ended");
        if ended == 4 {
            break;
        }
        assert!(app.v.executor().tick());
    }
}

#[gpui_kit::test]
fn a_late_answer_for_next_tasks_does_not_undo_a_saved_title(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.go_back();
    let (view, v, left) = (app.view.clone(), app.v.clone(), Rc::new(Cell::new(false)));
    let (seen, drafts) = (left.clone(), app.update(|s, _, _| s.drafts.clone()));
    // The person leaves Next tasks and saves a title before the first answer arrives.
    answer(move |_, root, _| {
        if root == "TEAM-10" && !left.replace(true) {
            let mut v = v.clone();
            for action in [Action::Cancel, Action::Resume] {
                v.update(|w, cx| view.update(cx, |s, cx| s.act(action, w, cx)));
                v.run_until_parked();
            }
            let desk = v.update(|_, cx| view.read(cx).tree.clone().unwrap());
            v.update(|w, cx| {
                desk.update(cx, |desk, cx| {
                    let edits = Edits { title: |_, _, _, _, _| Ok(()), ..Edits::LIVE };
                    desk.allow_live_edits(account("alpha"), edits, drafts.clone(), cx);
                    desk.type_title("Half typed", w, cx);
                    desk.save_draft(w, cx);
                })
            });
            v.run_until_parked();
        }
        Ok(())
    });
    app.act(Action::Tasks);
    app.v.run_until_parked();
    assert!(seen.get());
    assert_eq!(saved_title(&mut app, "alpha", "TEAM-10").unwrap(), "Half typed");
}

/// TEAM-12 was under TEAM-11 until this account lost its access to that list.
fn lose_access() {
    answer(|_, root, rows| {
        if root == "TEAM-10" {
            rows.remove(2);
            rows[1]["childrenIncomplete"] = json!(true);
        }
        Ok(())
    });
}

#[gpui_kit::test]
fn a_branch_that_was_refused_goes_and_is_marked(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("r end");
    app.ask();
    let selected = |app: &mut App| {
        app.desk(|desk, _, _| {
            let page = desk.tree("TEAM-10").unwrap();
            (page.selected, page.lost())
        })
    };
    assert_eq!(selected(&mut app), (12, None));
    lose_access();
    app.ask();
    let shown = app.shown();
    assert!(shown.contains("TEAM-11 Children unavailable · Lantern"));
    // The same as for an issue that was deleted.
    let (now, lost) = selected(&mut app);
    assert_eq!(now, 10);
    assert!(lost.unwrap().contains("TEAM-12"));
    app.press("home");
    assert!(app.shown().contains("Some issues or links are unavailable"));
    // The copy on this computer says the same.
    let mark = |page: &crate::model::Page| page.gap(11);
    assert_eq!(mark(&app.tree_on_disk("TEAM-10")), Some("Children unavailable"));
    app.go_back();
    fail(OFFLINE);
    assert!(app.resume().contains("TEAM-11 Children unavailable · Lantern"));
    answer(|_, _, _| Ok(()));
    app.ask();
    app.shown();
    assert_eq!(app.desk(|desk, _, _| mark(desk.tree("TEAM-10").unwrap())), None);
}

#[gpui_kit::test]
fn trouble_that_may_pass_changes_neither_the_tree_nor_its_copy(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    lose_access();
    app.ask();
    app.shown();
    let files = |app: &App| {
        let accounts = std::fs::read_dir(app.profile.trees()).unwrap().flatten();
        let files = accounts.flat_map(|account| std::fs::read_dir(account.path()).unwrap().flatten());
        let all = files.map(|file| (file.path(), std::fs::read(file.path()).unwrap()));
        all.collect::<std::collections::BTreeMap<_, _>>()
    };
    let (before, saved) = (app.desk(|desk, _, _| desk.tree("TEAM-10").unwrap().clone()), files(&app));
    assert!(!saved.is_empty());
    for reason in [OFFLINE, EXPIRED, "Read limit reached. Try again later."] {
        fail(reason);
        app.ask();
        assert!(app.shown().contains("Refresh failed."), "{reason}");
        assert!(app.desk(|desk, _, _| desk.tree("TEAM-10").unwrap().shares_data(&before)));
        assert_eq!(files(&app), saved);
    }
}

#[gpui_kit::test]
fn leaving_a_tree_ends_its_reads_and_the_next_one_has_its_own(cx: &mut TestAppContext) {
    thread_local!(static STOPS: std::cell::RefCell<Vec<crate::pilot::Stop>> = const { std::cell::RefCell::new(vec![]) });
    let mut app = App::with_tree(cx);
    answer(|account, _, _| {
        STOPS.with_borrow_mut(|stops| stops.push(account.stop.clone()));
        Ok(())
    });
    let mut ends = |leave: Action| {
        app.go_back();
        app.act(Action::Select(0));
        app.resume();
        app.ask();
        app.shown();
        let stops = STOPS.take();
        assert!(!stops.is_empty() && stops.iter().all(|stop| !stop.is_over()));
        app.act(leave);
        assert!(stops.iter().all(|stop| stop.is_over()));
    };
    ends(Action::Cancel);
    ends(Action::Remove(0));
    ends(Action::Reconnect(0));
}
