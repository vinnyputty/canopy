use crate::{
    account_window::harness::{ANSWER, App, OPENED, REPLY, WRITTEN},
    palette::{ICON, current, is_open},
    desk::position::Goal,
    settings,
};
use gpui_kit::{
    AppContext as _, AssetSource as _, TestAppContext, VisualTestContext, Window, WindowAppearance, assets::Assets, base::Root,
    component::WindowExt as _, px, size,
};
use serde_json::{Value, json};

/// What a screen reader says for each result, in order.
fn results(v: &mut VisualTestContext) -> Vec<String> {
    v.update(|_, cx| {
        let list = current(cx).expect("the list is closed");
        let list = list.read(cx);
        list.found.iter().map(|found| list.line(*found).spoken()).collect()
    })
}

impl App {
    fn open_list(&mut self) {
        assert!(!self.v.update(|_, cx| is_open(cx)));
        self.press("secondary-k");
        assert!(self.v.update(|_, cx| is_open(cx)));
    }
    fn results(&mut self) -> Vec<String> {
        results(&mut self.v)
    }
    /// The results for `text`, opening the list if needed.
    pub(crate) fn find(&mut self, text: &str) -> Vec<String> {
        if self.v.update(|_, cx| is_open(cx)) {
            self.press("secondary-a backspace");
        } else {
            self.open_list();
        }
        self.v.simulate_input(text);
        self.shown();
        self.results()
    }
    /// Finds `text`, checks that the first result starts with it, and chooses that.
    pub(crate) fn choose(&mut self, text: &str) {
        let results = self.find(text);
        let first = results.first().unwrap_or_else(|| panic!("nothing for {text}"));
        assert!(first.starts_with(text), "{text}: {results:?}");
        self.press("enter");
    }
    fn status(&mut self) -> String {
        self.v.update(|_, cx| current(cx).unwrap().read(cx).summary())
    }
    /// Opens alpha's tabs, which can only finish after `over`.
    fn resume_behind(&mut self, over: impl FnOnce(&mut Window, &mut gpui_kit::App)) {
        self.v.update(|w, cx| self.view.update(cx, |s, cx| s.resume_for_test(w, cx)));
        self.v.update(over);
    }
    fn value(&mut self, role: &str, label: &str) -> String {
        self.screen().get(role, label)["value"].as_str().unwrap().to_owned()
    }
}

/// Opens and closes the list with each way of closing it. The focus must not move.
fn comes_back(app: &mut App, place: &str) {
    let before = app.screen().focused().to_owned();
    for close in ["escape", "secondary-k", "down down escape", "d escape"] {
        app.open_list();
        assert_eq!(app.screen().focused(), "Find a command, issue or root", "{place}");
        app.press(close);
        assert!(app.screen().named("Dialog", "Commands").is_none(), "{place}");
        assert_eq!(app.screen().focused(), before, "{place}, {close}");
    }
}

#[gpui_kit::test]
fn it_opens_over_every_screen_and_gives_the_focus_back(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    comes_back(&mut app, "accounts");
    app.open_tabs();
    comes_back(&mut app, "tree");
    for (keys, place) in [
        ("r home enter", "details"),
        ("g", "graph"),
        ("g f", "filters"),
        ("escape t down", "sort"),
        ("escape b", "roots"),
        ("escape /", "search"),
        ("escape n down", "tasks"),
        ("n h", "help"),
        ("h secondary-,", "nothing"),
    ] {
        app.press(keys);
        if place != "nothing" {
            comes_back(&mut app, place);
        }
    }
}

#[gpui_kit::test]
fn an_unfinished_edit_keeps_its_text_cursor_and_selection(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
    app.press("end left left");
    comes_back(&mut app, "edit");
    app.v.simulate_input("X");
    assert_eq!(app.value("TextInput", "Summary"), "Half typXed");
    app.press("shift-left shift-left shift-left");
    comes_back(&mut app, "edit");
    app.v.simulate_input("-");
    assert_eq!(app.value("TextInput", "Summary"), "Half t-ed");
}

#[gpui_kit::test]
fn the_tree_waits_until_an_edit_is_finished(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    WRITTEN.take();
    app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
    let place = app.place();
    for (text, reason) in [
        ("Graph", "Finish editing first."),
        ("Close tab", "Finish editing first."),
        ("TEAM-20", "Finish editing first."),
        ("TEAM-12", "Finish editing first."),
        ("Hide done", "Finish editing first."),
        ("Help", "Finish editing first."),
        ("Status: Active", "Finish editing first."),
        ("Pin TEAM-10", "Finish editing before leaving this tree."),
        ("later", "Finish editing before leaving this tree."),
        ("Accounts", "Finish editing before leaving this tree."),
    ] {
        let first = app.find(text).remove(0);
        assert!(first.starts_with(text) && first.ends_with(reason), "{first}");
        app.press("enter");
        assert!(app.status().contains(reason), "{text}: {}", app.status());
    }
    // How the app looks has nothing to do with the edit.
    app.choose("Theme: Dark");
    assert!(app.find("Theme: Dark")[0].starts_with("Theme: Dark, on"));
    app.press("escape");
    assert_eq!(app.value("TextInput", "Summary"), "Half typed");
    assert_eq!(app.place(), place);
    // Its own answers run as their buttons do.
    app.choose("Save");
    assert_eq!(WRITTEN.take(), ["Half typed"]);
}

#[gpui_kit::test]
fn choosing_does_what_the_button_does(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let hidden = |app: &mut App| app.desk(|desk, _, _| desk.capture().0[0].arrangement.hide_done);
    app.choose("Hide done");
    assert!(hidden(&mut app));
    let first = app.find("Hide done").remove(0);
    assert!(first.starts_with("Hide done, on"), "{first}");
    app.press("enter");
    assert!(!hidden(&mut app));
    app.choose("Reset filters");
    assert_eq!(app.desk(|desk, _, _| desk.capture().0[0].query.clone()), "");
    app.choose("Status: Active");
    app.choose("Sort by Title");
    let (tabs, _) = app.desk(|desk, _, _| desk.capture());
    let now = serde_json::to_string(&tabs[0].arrangement).unwrap();
    assert!(now.contains("Active") && now.to_lowercase().contains("title"), "{now}");
    app.choose("Graph");
    assert!(app.screen().named("Tree", "Issue graph").is_some());
    app.choose("Outline");
    assert!(app.screen().named("Tree", "Issue graph").is_none());
    app.choose("Pin TEAM-10");
    assert_eq!(app.problem(), "TEAM-10 pinned.");
    app.choose("Unpin TEAM-10");
    assert_eq!(app.problem(), "TEAM-10 unpinned.");
    app.choose("Find issues or people");
    assert_eq!(app.screen().focused(), "Find issues or people");
    app.press("escape");
    app.choose("Save view");
    assert_eq!(app.screen().focused(), "View name");
    app.v.simulate_input("mine");
    app.choose("Save");
    assert_eq!(app.problem(), "View saved.");
    app.choose("Close tab");
    assert_eq!(app.roots(), ["TEAM-20"]);
    let last = app.find("Close tab").remove(0);
    assert!(last.ends_with("unavailable. Keep one tab open."), "{last}");
    app.press("escape");
    let forward = app.find("Forward").remove(0);
    assert!(forward.ends_with("unavailable. There’s nothing to go forward to."), "{forward}");
    app.press("escape");
    app.choose("Reopen TEAM-10");
    assert_eq!(app.roots(), ["TEAM-20", "TEAM-10"]);
    app.choose("Accounts");
    assert!(app.place().is_none());
}

#[gpui_kit::test]
fn a_blocked_action_says_why_and_does_nothing(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let before = app.place();
    let back = app.find("Back").remove(0);
    assert!(back.ends_with("unavailable. There’s nothing to go back to."), "{back}");
    assert_eq!(app.status(), "1 result");
    app.press("enter");
    let said = "Back isn’t available now. There’s nothing to go back to.";
    assert!(app.screen().named("Alert", said).is_some());
    assert_eq!(app.place(), before);
    // The message goes when the person moves on, even to something else that can't run.
    app.press("backspace");
    assert!(app.results()[0].starts_with("Back"));
    assert!(app.screen().named("Alert", said).is_none());
    app.find("Back");
    app.press("enter");
    app.v.simulate_input("x");
    assert_eq!(app.status(), "Nothing matches “Backx”.");
    // There is no list to go to.
    for key in ["down", "pagedown", "enter", "tab"] {
        assert_eq!(app.press(key).focused(), "Find a command, issue or root", "{key}");
    }
    app.press("end escape");
    assert_eq!(app.place(), before);
}

#[gpui_kit::test]
fn nothing_is_read_until_something_is_chosen(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("p");
    app.find("team");
    app.press("down down end home escape");
    assert_eq!(OPENED.take(), [""; 0]);
    app.choose("later");
    assert!(OPENED.take().contains(&"TEAM-30".to_owned()));
    let shown = |app: &mut App| app.desk(|desk, _, _| {
        let (mut tabs, active) = desk.capture();
        let tab = tabs.swap_remove(active);
        (tab.root, tab.query, tab.arrangement)
    });
    assert_eq!(shown(&mut app), ("TEAM-30".into(), "harbor".into(), Default::default()));
    // So does a view that also filters and sorts.
    for name in ["Status: Active", "Sort by Title", "Hide done", "Save view"] {
        app.choose(name);
    }
    app.v.simulate_input("mine");
    app.choose("Save");
    let saved = shown(&mut app);
    assert!(saved.2 != Default::default());
    app.choose("Close tab");
    OPENED.take();
    app.choose("mine");
    assert!(OPENED.take().contains(&"TEAM-30".to_owned()));
    assert_eq!(shown(&mut app), saved);
}

fn beside(titles: &'static [(&'static str, &'static str)]) {
    ANSWER.set(Box::new(move |_, _, rows: &mut Vec<Value>| {
        for (key, title) in titles {
            for row in rows.iter_mut().filter(|row| row["key"] == *key) {
                row["title"] = json!(title);
            }
        }
        Ok(())
    }));
}

#[gpui_kit::test]
fn issues_of_every_open_tab_can_be_found(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    beside(&[("TEAM-22", "Überfällige Prüfung"), ("TEAM-12", "Harbor lights")]);
    app.open_tabs();
    OPENED.take();
    let found = app.find("prufung uber");
    assert_eq!(found, ["TEAM-22  Überfällige Prüfung, Active  ·  in TEAM-20"]);
    app.press("enter");
    assert_eq!(app.place().unwrap(), ("TEAM-20".into(), "TEAM-22".into()));
    // The search of the first tab hides this one. It shows anyway, and the search stays.
    app.choose("TEAM-12");
    assert_eq!(app.place().unwrap(), ("TEAM-10".into(), "TEAM-12".into()));
    assert_eq!(app.desk(|desk, _, _| desk.capture().0[0].query.clone()), "lantern");
    // The same goes for the tab on screen.
    app.choose("TEAM-10  Harbor");
    app.press("home");
    app.press("/ secondary-a");
    app.v.simulate_input("meadow");
    app.press("escape");
    app.choose("TEAM-11");
    assert_eq!(app.place().unwrap().1, "TEAM-11");
    assert_eq!(app.desk(|desk, _, _| desk.capture().0[0].query.clone()), "meadow");
    app.choose("Back");
    // Back returns to the tab and issue before.
    app.choose("Back");
    assert_eq!(app.place().unwrap(), ("TEAM-20".into(), "TEAM-22".into()));
    assert_eq!(OPENED.take(), [""; 0]);
}

#[gpui_kit::test]
fn roots_and_views_open_from_the_tree_and_from_accounts(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("p");
    app.choose("TEAM-20");
    app.press("p secondary-w");
    app.choose("Accounts");
    let pinned = app.find("TEAM-20");
    assert!(pinned[0].starts_with("TEAM-20, Pinned roots"), "{pinned:?}");
    assert!(pinned.iter().any(|name| name.starts_with("Unpin TEAM-20")));
    app.press("enter");
    assert_eq!(app.place().unwrap().0, "TEAM-20");
    // A view is opened with its search in a tab that is there already.
    app.choose("meadow");
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    assert_eq!(app.desk(|desk, _, _| {
        let (tabs, active) = desk.capture();
        tabs[active].query.clone()
    }), "meadow");
    app.choose("Accounts");
    app.choose("Remove view meadow");
    let gone = app.find("meadow");
    assert_eq!(gone, [""; 0]);
    app.press("escape");
    app.choose("Resume workspace");
    assert!(app.place().is_some());
}

#[gpui_kit::test]
fn accounts_has_its_own_actions(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let all = app.find("");
    let has = |all: &[String], name: &str| all.iter().any(|entry| entry.starts_with(name));
    for name in [
        "Open, unavailable. Type an issue key or URL first.",
        "Resume workspace, 2 tabs",
        "+ GitHub",
        "+ Jira Cloud",
        "Next tasks",
        "Reconnect",
        "Disconnect",
        "Jira  ·  Offline alpha  ·  alpha.atlassian.net, on",
        "Jira  ·  Offline beta",
        "Settings",
        "Quit Canopy Pilot",
    ] {
        assert!(has(&all, name) || name.starts_with("Open") && all.iter().any(|entry| {
            entry.starts_with("Open") && entry.ends_with("Type an issue key or URL first.")
        }), "{name}: {all:?}");
    }
    for name in ["Hide done", "Graph", "Help", "Close tab"] {
        assert!(!has(&all, name), "{name}");
    }
    app.press("escape");
    app.choose("Jira  ·  Offline beta");
    let all = app.find("");
    assert!(has(&all, "Resume workspace, 1 tab,") || all.contains(&"Resume workspace, 1 tab".into()));
    app.press("escape");
    app.choose("+ GitHub");
    let all = app.find("");
    assert!(has(&all, "Connect") && has(&all, "Use for this session") && has(&all, "Cancel"));
    assert!(!has(&all, "Reconnect") && !has(&all, "Resume"));
    app.press("escape");
    app.choose("Cancel");
    app.choose("Disconnect");
    app.find("Disconnect");
    app.press("escape");
    app.choose("Cancel");
    app.choose("Next tasks");
    // Tasks are there once something is typed.
    let all = app.find("");
    assert!(!all.iter().any(|entry| entry.contains("TEAM-12")), "{all:?}");
    let task = app.find("TEAM-12");
    assert!(task[0].contains("TEAM-12"), "{task:?}");
    app.press("enter");
    assert_eq!(app.place().unwrap().1, "TEAM-12");
}

#[gpui_kit::test]
fn the_arrow_keys_move_the_focus_and_typing_goes_back(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let all = app.find("");
    let row = |screen: &crate::account_window::harness::Screen| {
        let row = screen.nodes().find(|node| node["selected"] == true && node["role"] == "ListBoxOption");
        let row = row.unwrap();
        (row["label"].as_str().unwrap().to_owned(), row["position_in_set"].as_u64().unwrap())
    };
    // While the person types, Enter would choose the first one.
    let screen = app.screen();
    assert_eq!(screen.focused(), "Find a command, issue or root");
    assert_eq!(row(&screen), (all[0].clone(), 1));
    assert_eq!(screen.get("ListBoxOption", &all[0])["size_of_set"], all.len());
    for (keys, ix) in [
        ("down", 1),
        ("down down", 3),
        ("up", 2),
        ("end", all.len() - 1),
        ("down", all.len() - 1),
        ("pageup", all.len() - 9),
        ("pagedown pagedown", all.len() - 1),
        ("home", 0),
    ] {
        let screen = app.press(keys);
        // The row itself has the focus, which is what VoiceOver follows.
        assert_eq!(screen.focused(), all[ix], "{keys}");
        assert_eq!(row(&screen), (all[ix].clone(), ix as u64 + 1), "{keys}");
    }
    assert_eq!(app.press("up").focused(), "Find a command, issue or root");
    assert_eq!(app.press("tab").focused(), all[0]);
    assert_eq!(app.press("tab").focused(), "Find a command, issue or root");
    // A letter in the list goes on with the text.
    app.press("down down");
    app.v.simulate_input("gr");
    assert_eq!(app.screen().focused(), "Find a command, issue or root");
    assert_eq!(app.value("TextInput", "Find a command, issue or root"), "gr");
    assert!(app.results()[0].starts_with("Graph"));
    app.press("down backspace");
    assert_eq!(app.value("TextInput", "Find a command, issue or root"), "g");
    // Other results start at the first one again.
    app.press("down down");
    assert_eq!(row(&app.screen()).1, 3);
    // With another key held, they are not the keys of the list.
    for key in ["secondary-end", "alt-home", "secondary-up"] {
        assert_eq!(row(&app.press(key)).1, 3, "{key}");
    }
    app.press("r");
    assert_eq!(row(&app.screen()).1, 1);
    // Spaces alone are nothing to look for.
    assert_eq!(app.find("   "), all);
}

#[gpui_kit::test]
fn letters_are_only_text_while_typing(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("r");
    let state = |app: &mut App| {
        let mark = app.desk(|desk, _, _| {
            let (tabs, active) = desk.capture();
            (tabs.len(), tabs[active].arrangement.hide_done)
        });
        let graph = app.screen().named("Tree", "Issue graph").is_some();
        (mark, graph, app.place(), app.problem())
    };
    let before = state(&mut app);
    app.open_list();
    app.v.simulate_input("dgpbntfhlse");
    app.press("escape");
    assert_eq!(state(&mut app), before);
    app.press("/");
    app.v.simulate_input("dgpb");
    assert_eq!(app.screen().focused(), "Find issues or people");
    app.press("secondary-a backspace escape");
    assert_eq!(state(&mut app), before);
    // The tree's own shortcuts don't reach it from the list either.
    app.open_list();
    app.press("secondary-w secondary-2 secondary-r down secondary-w escape");
    assert_eq!(state(&mut app), before);
}

#[gpui_kit::test]
fn settings_and_the_list_take_turns(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("/");
    let sheet = |app: &mut App| app.v.update(|w, cx| w.has_active_sheet(cx));
    app.press("secondary-,");
    assert!(sheet(&mut app));
    app.open_list();
    assert!(!sheet(&mut app));
    app.press("secondary-,");
    assert!(sheet(&mut app) && !app.v.update(|_, cx| is_open(cx)));
    app.press("escape");
    assert_eq!(app.screen().focused(), "Find issues or people");
    app.choose("Settings");
    assert!(sheet(&mut app));
    app.press("escape");
    assert_eq!(app.screen().focused(), "Find issues or people");
}

#[gpui_kit::test]
fn it_goes_away_when_something_else_needs_the_window(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    // A question before quitting.
    app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
    app.choose("Quit Canopy Pilot");
    assert!(app.screen().named("Alert", "You changed a title or summary and haven't saved it.").is_some());
    // The question has to be answered first.
    app.press("secondary-k");
    assert!(!app.v.update(|_, cx| is_open(cx)));
    app.press("escape");
    assert_eq!(app.screen().focused(), "Summary");
    app.open_list();
    app.press("secondary-q");
    assert!(!app.v.update(|_, cx| is_open(cx)));
    assert!(app.screen().named("Alert", "You changed a title or summary and haven't saved it.").is_some());
    app.press("escape");
    // Another launch asks for the window.
    app.open_list();
    let _launch = app.launch(&[]);
    app.shown();
    assert!(!app.v.update(|_, cx| is_open(cx)));
    assert_eq!(app.screen().focused(), "Summary");
}

#[gpui_kit::test]
fn a_save_that_ends_leaves_the_list_open_and_lets_go_of_the_tree(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    REPLY.set(|| Ok(()));
    app.desk(|desk, w, cx| {
        desk.type_title("New title", w, cx);
        desk.save_draft(w, cx);
    });
    // The save is on its way until the window has time for it.
    app.v.update(|w, cx| super::toggle(w, cx));
    assert!(app.v.update(|_, cx| is_open(cx)));
    let waits = "Wait until the save has finished.";
    let save = app.results().into_iter().find(|entry| entry.starts_with("Graph")).unwrap();
    assert!(save.ends_with(waits), "{save}");
    let answers = app.results().into_iter().filter(|entry| entry.contains("This screen") || entry.starts_with("Save,") || entry.starts_with("Cancel,"));
    let answers: Vec<_> = answers.collect();
    assert!(answers.len() == 2 && answers.iter().all(|entry| entry.ends_with(waits)), "{answers:?}");
    assert_eq!(app.screen().focused(), "Find a command, issue or root");
    let graph = app.results().into_iter().find(|entry| entry.starts_with("Graph")).unwrap();
    assert!(!graph.contains("unavailable"), "{graph}");
    assert_eq!(app.press("escape").focused().split(' ').next(), Some("TEAM-10"));
}

#[gpui_kit::test]
fn a_change_under_way_blocks_the_window_actions(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.update(|s, _, _| s.wait_for_test(true));
    for name in ["Save view", "Pin TEAM-10", "both", "Reconnect", "TEAM-30"] {
        let Some(first) = app.find(name).into_iter().find(|entry| entry.starts_with(name)) else {
            assert_eq!(name, "TEAM-30");
            continue;
        };
        assert!(first.ends_with("Wait until this has finished, or cancel it."), "{first}");
    }
    // Leaving is how to cancel it.
    app.choose("Accounts");
    assert!(app.place().is_none());
    app.update(|s, _, _| s.wait_for_test(false));
    assert!(app.find("Resume workspace")[0].starts_with("Resume workspace"));
}

#[gpui_kit::test]
fn a_tree_that_is_out_of_date_cannot_be_edited(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("r");
    app.desk(|desk, w, cx| {
        desk.type_title("x", w, cx);
        desk.stop_typing(w, cx);
    });
    assert!(!app.find("Edit")[0].contains("unavailable"));
    app.press("escape");
    ANSWER.set(Box::new(|_, _, _| Err(crate::accounts::OFFLINE)));
    app.press("secondary-r");
    let edit = app.find("Edit").remove(0);
    assert!(edit.ends_with("Editing is off until this tree updates."), "{edit}");
}

#[gpui_kit::test]
fn a_long_list_says_there_is_more(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    ANSWER.set(Box::new(|_, root, rows| {
        if root == "TEAM-10" {
            rows.extend((100..170).map(|n| {
                json!({
                    "id": n.to_string(), "key": format!("TEAM-{n}"), "parent": "TEAM-10",
                    "title": "Crane", "status": "Active", "done": false, "who": "Sam",
                    "priority": null, "body": null,
                })
            }));
        }
        Ok(())
    }));
    app.open_tabs();
    assert_eq!(app.find("crane").len(), 50);
    let more = "First 50 of 70 results. Type more to narrow them down.";
    assert_eq!(app.status(), more);
    assert!(app.screen().named("Status", more).is_some());
    app.find("crane 169");
    assert_eq!(app.status(), "1 result");
}

/// Every button on screen is in the list under the same name, and does the same there.
#[gpui_kit::test]
fn it_has_every_button_by_its_name(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.v.simulate_resize(size(px(1000.), px(650.)));
    app.press("r home enter");
    // Each row has a fold of its own. The list has the one of the selected issue.
    let own = ["Commands", "Close Harbor", "Close  ×"];
    let screen = app.screen();
    let buttons = screen.with_role("Button").into_iter().filter(|name| {
        !own.contains(name) && !name.starts_with("Toggle children of")
    });
    // Some buttons go on to say what is chosen.
    let name = |label: &str| label.trim_start_matches("‹ ").split([',', ':']).next().unwrap().to_owned();
    let buttons: Vec<_> = buttons.map(name).collect();
    assert!(buttons.len() > 12, "{buttons:?}");
    let all = app.find("");
    for button in buttons {
        assert!(all.iter().any(|entry| entry.starts_with(&button)), "{button}: {all:?}");
    }
}

#[gpui_kit::test]
fn a_blocked_action_chosen_from_the_list_keeps_its_place(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.open_list();
    let screen = app.press("down down down enter");
    assert!(screen.focused().starts_with("Back"), "{}", screen.focused());
    let said = "Back isn’t available now. There’s nothing to go back to.";
    assert!(screen.named("Alert", said).is_some(), "{:?}", screen.labels());
    // Forward can't run either, but nobody asked for it.
    let screen = app.press("down");
    assert!(screen.focused().starts_with("Forward"), "{}", screen.focused());
    assert!(screen.with_role("Alert").is_empty());
}

#[test]
fn the_button_of_a_narrow_window_has_a_picture() {
    assert!(Assets.load(ICON).unwrap().is_some());
}

/// The app as it starts without the pilot.
fn sample(cx: &mut TestAppContext) -> VisualTestContext {
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        super::offer(cx);
        settings::offer(cx);
        settings::start(Default::default(), WindowAppearance::Light, cx);
    });
    let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
        let desk = cx.new(|cx| crate::desk::Desk::new(w, cx));
        Root::new(desk, w, cx)
    });
    let mut v = VisualTestContext::from_window(window.into(), cx);
    v.simulate_accessibility_activation();
    v.update(|w, _| w.activate_window());
    v
}

#[gpui_kit::test]
fn the_sample_has_a_list_too(cx: &mut TestAppContext) {
    let mut v = sample(cx);
    let mut choose = |text: &str, name: &str| {
        v.simulate_keystrokes("secondary-k");
        v.simulate_input(text);
        v.run_until_parked();
        let first = results(&mut v).into_iter().next().unwrap_or_default();
        assert!(first.starts_with(name), "{text}: {first}");
        v.simulate_keystrokes("enter");
        v.run_until_parked();
        assert!(!v.update(|_, cx| is_open(cx)));
        v.simulate_keystrokes("secondary-k");
        v.run_until_parked();
        let all = results(&mut v);
        v.simulate_keystrokes("escape");
        move |name: &str| all.iter().any(|entry| entry.starts_with(name))
    };
    let has = choose("linked", "Linked issues, on");
    assert!(has("Linked issues") && !has("Linked issues, on"));
    // Accounts, pins and quitting belong to the pilot.
    for name in ["Pin", "Roots", "Quit", "Accounts", "Refresh", "Edit", "Reconnect"] {
        assert!(!has(name), "{name}");
    }
    let has = choose("github trial", "GitHub trial");
    assert!(has("Connect") && has("Cancel") && !has("GitHub trial") && !has("Disconnect"));
    let has = choose("cancel", "Cancel, This screen, Escape");
    assert!(has("GitHub trial") && !has("Connect"));
    let _ = choose("jira trial", "Jira trial");
    let has = choose("connect", "Connect, This screen, Enter");
    assert!(has("Disconnect") && has("Refresh") && !has("Jira trial"));
    let has = choose("disconnect", "Disconnect");
    assert!(has("Jira trial") && !has("Disconnect"));
}

#[gpui_kit::test]
fn a_command_of_the_tree_leaves_help_and_next_tasks(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let panel = |app: &mut App| {
        let screen = app.screen();
        let help = screen.named("Dialog", "Canopy Study help").is_some();
        (help, screen.named("ListBox", "Next tasks").is_some() || screen.named("List", "Next tasks").is_some())
    };
    app.press("r h");
    assert!(panel(&mut app).0);
    // Their shortcuts wouldn't work here, so none are shown.
    assert_eq!(app.find("TEAM-20")[0], "TEAM-20  Harbor, Tabs");
    assert_eq!(app.find("Hide done")[0], "Hide done, Find and filter");
    app.press("enter");
    assert!(!panel(&mut app).0);
    assert!(app.find("Hide done")[0].starts_with("Hide done, on"));
    app.press("escape h");
    app.choose("Back to the tree");
    assert!(!panel(&mut app).0);
    for name in ["TEAM-12", "TEAM-20  Harbor", "Sort by Title"] {
        app.press("h");
        app.choose(name);
        assert!(!panel(&mut app).0, "{name}");
    }
    app.press("n down");
    let task = app.screen().focused().to_owned();
    app.choose("Show in Outline");
    let key = app.place().unwrap().1;
    assert!(task.contains(&key), "{task}: {key}");
    app.choose("Help");
    app.choose("Next tasks");
    assert!(!panel(&mut app).0);
    // Help lies over Next tasks here, and both go.
    app.choose("Help");
    assert!(panel(&mut app).0);
    app.choose("Show in Outline");
    assert_eq!(panel(&mut app), (false, false));
    assert_eq!(app.place().unwrap().1, key);
}

#[gpui_kit::test]
fn switching_to_another_app_and_back_changes_nothing(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.find("harbor");
    app.press("down");
    let before = (app.results(), app.screen().focused().to_owned());
    app.v.deactivate_window();
    app.shown();
    assert!(app.v.update(|_, cx| is_open(cx)));
    app.v.update(|w, _| w.activate_window());
    assert_eq!((app.results(), app.screen().focused().to_owned()), before);
}

#[gpui_kit::test]
fn something_that_is_gone_by_then_does_nothing(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("p secondary-2 p");
    let place = app.place();
    let names = app.find("Unpin TEAM-10");
    assert!(names[0].starts_with("Unpin TEAM-10"));
    app.act_unpin(0);
    app.press("enter");
    // The other pin has its place now and must stay.
    assert!(app.find("Unpin TEAM-10").is_empty());
    assert!(!app.find("Unpin TEAM-20").is_empty());
    assert_eq!(app.place(), place);
}

fn pinned(app: &mut App) -> Vec<String> {
    let all = app.find("unpin team");
    app.press("escape");
    let pins = all.iter().filter(|entry| entry.contains("Pinned roots"));
    pins.map(|entry| entry[..13].to_owned()).collect()
}

#[gpui_kit::test]
fn what_takes_the_place_of_the_chosen_one_is_not_chosen(cx: &mut TestAppContext) {
    let picked = |app: &mut App| {
        let screen = app.screen();
        let row = screen.nodes().find(|node| node["role"] == "ListBoxOption" && node["selected"] == true);
        (row.map(|row| row["label"].as_str().unwrap().to_owned()), screen.focused().to_owned())
    };
    let field = "Find a command, issue or root";
    // With the focus in the text, and in the list.
    for keys in ["", "down up", "down down", "end"] {
        let mut app = App::with_tree(cx);
        app.press("p secondary-2 p secondary-1");
        app.find("unpin team");
        if !keys.is_empty() {
            app.press(keys);
        }
        let (row, focused) = picked(&mut app);
        let (gone, stays) = match row.unwrap() {
            row if row.starts_with("Unpin TEAM-10") => (0, "Unpin TEAM-20"),
            _ => (1, "Unpin TEAM-10"),
        };
        app.act_unpin(gone);
        // Nothing has been drawn since, so the person can't have seen it.
        app.press("enter");
        let none = if focused == field { field } else { "Results" };
        assert_eq!(picked(&mut app), (None, none.to_owned()), "{keys}");
        assert_eq!(app.press("enter").focused(), none, "{keys}");
        // The next key picks the first one again.
        assert!(app.press("down").focused().starts_with("Unpin TEAM"), "{keys}");
        assert_eq!(picked(&mut app).0, Some(app.results()[0].clone()), "{keys}");
        app.press("escape");
        assert_eq!(pinned(&mut app), [stays], "{keys}");
    }
    let mut app = App::with_tree(cx);
    app.press("secondary-2 p secondary-1");
    for (key, focused) in [("up", field), ("pagedown", ""), ("pageup", ""), ("t", field)] {
        app.press("p");
        app.find("unpin team");
        assert!(app.press("down up").focused().starts_with("Unpin TEAM-10"));
        app.act_unpin(1);
        assert_eq!(app.screen().focused(), "Results");
        let screen = app.press(key);
        if focused.is_empty() {
            assert_eq!(screen.focused(), app.results()[0], "{key}");
        } else {
            assert_eq!(screen.focused(), focused, "{key}");
        }
        app.press("escape");
        assert_eq!(pinned(&mut app), ["Unpin TEAM-20"], "{key}");
    }
}

#[gpui_kit::test]
fn every_reason_is_the_right_one(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let reason = |app: &mut App, name: &str| {
        let first = app.find(name).into_iter().next().unwrap_or_default();
        app.press("escape");
        assert!(first.starts_with(name), "{name}: {first}");
        first.split_once("unavailable. ").map(|(_, why)| why.to_owned()).unwrap_or_default()
    };
    assert_eq!(reason(&mut app, "Fold children"), "Folding is off while a search or filter is on.");
    assert_eq!(reason(&mut app, "Reopen closed tab"), "No closed tab to reopen.");
    app.press("r");
    assert_eq!(reason(&mut app, "Reset filters"), "No search or filter is on.");
    assert_eq!(reason(&mut app, "Fold children"), "");
    assert_eq!(reason(&mut app, "Follow"), "The selected issue has no link to follow.");
    assert_eq!(reason(&mut app, "Sort direction"), "Choose what to sort by first.");
    app.press("end");
    let leaf = "The selected issue has no children in this tree.";
    assert_eq!(reason(&mut app, "Fold children"), leaf);
    assert_eq!(reason(&mut app, "Enable edits"), "");
    ANSWER.set(Box::new(|_, _, rows| {
        rows.truncate(2);
        Ok(())
    }));
    app.press("secondary-r");
    assert!(app.shown().contains("Choose another issue."));
    assert_eq!(reason(&mut app, "Enable edits"), "The selected issue can’t be edited here.");
    app.press("/");
    app.v.simulate_input("zzz");
    app.press("escape");
    for name in ["Open details", "Fold children", "Follow", "Filter by status", "Enable edits"] {
        assert_eq!(reason(&mut app, name), "Select an issue first.", "{name}");
    }
    app.update(|s, _, _| s.last_only_this_session());
    assert_eq!(reason(&mut app, "Pin"), "Session-only accounts don't keep pinned roots.");
    assert!(app.find("Save view").iter().all(|entry| !entry.starts_with("Save view")));
}

#[gpui_kit::test]
fn a_tree_that_arrives_leaves_the_list_the_keyboard(cx: &mut TestAppContext) {
    for close in ["escape", "secondary-k", "down escape"] {
        let mut app = App::new(cx);
        app.resume_behind(|w, cx| super::toggle(w, cx));
        assert!(!app.results().iter().any(|entry| entry.starts_with("Graph")));
        let screen = app.press("s d n e");
        assert_eq!(screen.focused(), "Find a command, issue or root");
        assert_eq!(app.value("TextInput", "Find a command, issue or root"), "sdne");
        let ws = app.desk(|desk, _, _| desk.capture().0);
        assert_eq!((ws[0].query.as_str(), ws[0].arrangement.hide_done), ("lantern", false));
        // What the tree has can be chosen now, and what Accounts had can't.
        assert!(app.find("Graph")[0].starts_with("Graph"));
        assert!(!app.find("GitHub").iter().any(|entry| entry.starts_with("+ GitHub")));
        app.press(close);
        assert!(!app.v.update(|_, cx| is_open(cx)));
        let top = app.place();
        app.press("r home");
        assert!(app.screen().focused().starts_with("TEAM-10"), "{close}");
        assert_ne!(app.press("down").focused(), "", "{close}");
        assert_ne!(app.place(), top, "{close}");
    }
}

#[gpui_kit::test]
fn settings_and_the_list_hand_the_keyboard_on(cx: &mut TestAppContext) {
    // The tree arrives behind either, before or after the other one takes its place.
    for (first, then) in [("secondary-,", "secondary-k"), ("secondary-k", "secondary-,")] {
        for late in [false, true] {
            let mut app = App::new(cx);
            app.resume_behind(|w, cx| {
                for keys in [first, then].into_iter().take(if late { 2 } else { 1 }) {
                    if keys == "secondary-k" {
                        w.dispatch_action(Box::new(super::OpenCommands), cx);
                    } else {
                        w.dispatch_action(Box::new(settings::OpenSettings), cx);
                    }
                }
            });
            if !late {
                app.press(then);
            }
            let list = then == "secondary-k";
            let place = format!("{first} {then} {late}");
            let screen = app.screen();
            assert_eq!(screen.named("Dialog", "Commands").is_some(), list, "{place}");
            assert_eq!(screen.named("Dialog", "Settings").is_some(), !list, "{place}");
            let own = if list { "Find a command, issue or root" } else { "System" };
            assert_eq!(screen.focused(), own, "{place}");
            app.press("escape");
            assert!(app.screen().focused().starts_with("TEAM-10"), "{place}: {}", app.screen().focused());
        }
    }
}

#[gpui_kit::test]
fn what_asks_for_the_focus_meanwhile_gets_it_afterwards(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("/");
    app.find("harbor");
    app.press("down");
    let chosen = app.screen().focused().to_owned();
    // As when a root that was being read arrives.
    app.desk(|desk, w, cx| desk.switch_to("TEAM-20", w, cx));
    assert_eq!(app.screen().focused(), chosen.replace("Tabs, on", "Tabs"));
    app.press("escape");
    assert!(app.screen().focused().starts_with("TEAM-20"), "{}", app.screen().focused());
}

#[gpui_kit::test]
fn the_list_follows_what_changes_under_it(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("p secondary-2 p");
    app.choose("later");
    app.press("p");
    // The current root's own command comes first.
    app.find("unpin team");
    app.press("down down");
    assert!(app.screen().focused().starts_with("Unpin TEAM-20"));
    // The chosen one stays chosen when the one above it goes.
    app.act_unpin(0);
    assert!(app.screen().focused().starts_with("Unpin TEAM-20"));
    assert_eq!(app.status(), "3 results");
    // A refusal goes with what was refused.
    app.update(|s, _, cx| {
        s.wait_for_test(true);
        cx.notify();
    });
    app.press("enter");
    assert!(app.status().starts_with("Unpin TEAM-20 isn’t available now."), "{}", app.status());
    app.update(|s, _, _| s.wait_for_test(false));
    app.act_unpin(0);
    app.update(|s, _, cx| {
        s.wait_for_test(true);
        cx.notify();
    });
    assert!(app.screen().with_role("Alert").is_empty());
    assert_eq!(app.status(), "2 results");
    app.update(|s, _, _| s.wait_for_test(false));
    // Without any result the text has the focus.
    app.act_unpin(0);
    assert_eq!(app.screen().focused(), "Find a command, issue or root");
    assert!(app.status().starts_with("Nothing matches"));

    // It stays until its reason is gone.
    app.press("escape r");
    app.find("Reset filters");
    app.press("enter");
    assert!(app.status().contains("isn’t available now."), "{}", app.status());
    app.desk(|_, _, cx| cx.notify());
    app.shown();
    assert!(app.status().contains("isn’t available now."));
    app.desk(|desk, w, cx| desk.show("TEAM-30", &Goal::View("meadow".into(), Default::default()), None, w, cx));
    app.shown();
    assert_eq!(app.status(), "1 result");
}

#[gpui_kit::test]
fn a_filter_that_cannot_be_checked_can_only_be_taken_off(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("r");
    // These answers don't say who has which issue.
    let me = app.find("Assigned to me").remove(0);
    assert!(me.contains("unavailable. This copy of the tree doesn't identify the assignees."), "{me}");
    app.press("escape");
    ANSWER.set(Box::new(|_, _, rows| {
        rows.iter_mut().for_each(|row| row["whoId"] = json!("id-sam"));
        Ok(())
    }));
    app.press("secondary-r");
    app.choose("Assigned to me");
    ANSWER.set(Box::new(|_, _, _| Ok(())));
    app.press("secondary-r");
    let on = |app: &mut App| app.desk(|desk, _, _| desk.capture().0[0].arrangement.filters.iter().count());
    assert_eq!(on(&mut app), 1);
    assert!(app.find("Assigned to me")[0].starts_with("Assigned to me, on"));
    app.press("enter");
    assert_eq!(on(&mut app), 0);
}

/// The menus over a tree that are open.
fn menus(app: &mut App) -> Vec<&'static str> {
    let screen = app.screen();
    let mut open = vec![];
    for (name, role, label) in [
        ("Roots", "Group", "Roots"),
        ("Filters", "TextInput", "Find a filter"),
        ("Sort", "Group", "Sort issues under each parent"),
    ] {
        open.extend(screen.named(role, label).map(|_| name));
    }
    open
}

#[gpui_kit::test]
fn a_command_closes_the_menu_it_was_called_over(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    for (key, menu) in [("b", "Roots"), ("f", "Filters"), ("t", "Sort")] {
        for (command, focused) in [
            ("Graph", "TEAM-10"),
            ("Outline", "TEAM-10"),
            ("Hide done", "TEAM-10"),
            ("Theme: Dark", "TEAM-10"),
            ("Pin", "TEAM-10"),
            ("Unpin", "TEAM-10"),
            ("TEAM-11", "TEAM-11"),
            ("Find issues or people", "Find issues or people"),
        ] {
            app.press(key);
            assert_eq!(menus(&mut app), [menu], "{command}");
            app.choose(command);
            assert_eq!(menus(&mut app), [""; 0], "{menu}, {command}");
            let now = app.screen().focused().to_owned();
            assert!(now.starts_with(focused), "{menu}, {command}: {now}");
            app.press("escape home");
        }
        // The list opens the menus too, the one that is open already included.
        for command in ["Roots", "Filters", "Sort"] {
            app.press(key);
            app.choose(command);
            assert_eq!(menus(&mut app), [command], "{menu}");
            assert!(!app.screen().focused().starts_with("TEAM-1"), "{menu}, {command}");
            assert!(app.press("escape").focused().starts_with("TEAM-10"), "{menu}, {command}");
            assert_eq!(menus(&mut app), [""; 0], "{menu}, {command}");
        }
        // Something that can't run closes nothing.
        app.press(key);
        app.choose("Forward");
        assert!(app.status().starts_with("Forward isn’t available now."));
        app.press("escape");
        assert_eq!(menus(&mut app), [menu]);
        app.press("escape");
    }
}

fn screen(v: &mut VisualTestContext) -> String {
    v.run_until_parked();
    v.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
        w.debug_a11y_tree_json().unwrap()
    })
}

#[gpui_kit::test]
fn a_command_of_the_sample_closes_a_menu(cx: &mut TestAppContext) {
    let mut v = sample(cx);
    screen(&mut v);
    v.simulate_keystrokes("f");
    screen(&mut v);
    assert!(screen(&mut v).contains("Find a filter"));
    v.simulate_keystrokes("secondary-k");
    v.simulate_input("hide closed");
    screen(&mut v);
    v.simulate_keystrokes("enter");
    assert!(!screen(&mut v).contains("Find a filter"));
}

#[gpui_kit::test]
fn closing_the_window_of_the_sample_asks_in_place_of_the_list(cx: &mut TestAppContext) {
    let mut v = sample(cx);
    v.simulate_keystrokes("secondary-shift-g enter");
    screen(&mut v);
    v.simulate_keystrokes("e enter");
    screen(&mut v);
    v.simulate_keystrokes("e");
    screen(&mut v);
    v.simulate_input("Half typed");
    for keys in ["secondary-k", "secondary-,"] {
        v.simulate_keystrokes(keys);
        let over = screen(&mut v);
        assert!(over.contains("Results") || over.contains("Theme"), "{keys}");
        assert!(!v.simulate_close());
        let asked = screen(&mut v);
        assert!(!v.update(|_, cx| is_open(cx)));
        assert!(!v.update(|w, cx| w.has_active_sheet(cx) || w.has_active_dialog(cx)), "{keys}");
        assert!(asked.contains("Discard changes and close?"), "{keys}");
        v.simulate_keystrokes("escape");
        assert!(screen(&mut v).contains("Half typed"), "{keys}");
    }
}

/// Where result `ix` is in the window, if the results have no headings.
fn row_at(app: &mut App, ix: usize) -> gpui_kit::Point<gpui_kit::Pixels> {
    app.v.update(|_, cx| {
        let list = current(cx).unwrap();
        let list = list.read(cx);
        list.scroll.bounds_for_item(ix).unwrap().center()
    })
}

#[gpui_kit::test]
fn a_click_only_chooses_what_it_was_aimed_at(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("p secondary-2 p");
    let first = app.find("unpin team").remove(0);
    assert!(first.starts_with("Unpin TEAM-20") && !first.contains("Pinned roots"), "{first}");
    // It's already gone, but the window hasn't shown that yet.
    let view = app.view.clone();
    app.v.update(|w, cx| {
        view.update(cx, |s, cx| s.unpin_for_test(1, w, cx));
        let list = current(cx).unwrap();
        list.update(cx, |list, cx| {
            list.stale = true;
            list.choose(w, cx)
        });
    });
    assert_eq!(pinned(&mut app), ["Unpin TEAM-10"]);

    // It goes between pressing the button and letting go.
    app.press("p");
    app.find("unpin team");
    let (at, left) = (row_at(&mut app, 1), gpui_kit::MouseButton::Left);
    app.v.simulate_mouse_down(at, left, Default::default());
    app.act_unpin(0);
    app.shown();
    assert_eq!(app.results().len(), 2);
    app.v.simulate_mouse_up(at, left, Default::default());
    app.press("escape");
    assert_eq!(pinned(&mut app), ["Unpin TEAM-20"]);
    // An ordinary click works.
    app.find("unpin team");
    let at = row_at(&mut app, 1);
    app.v.simulate_click(at, Default::default());
    app.shown();
    assert!(!app.v.update(|_, cx| is_open(cx)));
    assert_eq!(pinned(&mut app), [""; 0]);
}

#[gpui_kit::test]
fn two_people_with_one_name_are_told_apart(cx: &mut TestAppContext) {
    let mut app = App::answered(cx, Box::new(|_, _, rows| {
        for (row, id) in rows.iter_mut().zip(["id-1", "id-2", "id-2"]) {
            row["whoId"] = json!(id);
        }
        Ok(())
    }));
    app.press("r");
    let both = app.find("assignee: sam");
    assert!(both.len() == 2 && both[0] == both[1], "{both:?}");
    let marks = app.v.update(|_, cx| {
        let list = current(cx).unwrap();
        let list = list.read(cx);
        let entries = (0..list.contents.entries.len()).map(super::Found::Entry);
        entries.map(|found| list.mark(found)).collect::<Vec<_>>()
    });
    let single: std::collections::BTreeSet<_> = marks.iter().collect();
    assert_eq!(single.len(), marks.len(), "{marks:?}");
    app.press("down");
    app.desk(|_, _, cx| cx.notify());
    app.press("enter");
    let kept = app.desk(|desk, _, _| serde_json::to_string(&desk.capture().0[0].arrangement).unwrap());
    assert!(kept.contains("id-2") && !kept.contains("id-1"), "{kept}");
}
