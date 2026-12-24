//! What Accounts and the window around a tree offer in the list of commands.

use super::{
    Action, Screen,
    harness::{App, OPENED, account},
    importing::{Do, tests::{go, leave, theirs, tour}},
    workspace::Workspace,
};
use crate::{commands::{Command, Group}, desk::position::Position};
use gpui_kit::TestAppContext;

impl App {
    /// Whether the list has something with exactly this name.
    fn has(&mut self, name: &str) -> bool {
        let found = self.find(name);
        self.press("escape");
        found.iter().any(|entry| {
            entry == name || entry.strip_prefix(name).is_some_and(|more| more.starts_with(", "))
        })
    }
    fn offers(&mut self, here: &[&str], elsewhere: &[&str]) {
        for name in here {
            assert!(self.has(name), "{name} is missing");
        }
        for name in elsewhere {
            assert!(!self.has(name), "{name} doesn't belong here");
        }
    }
}

const BETA: &str = "Jira  ·  Offline beta  ·  beta.atlassian.net";
const TEMPORARY: &str = "Use for this session";

#[gpui_kit::test]
fn each_screen_of_accounts_has_only_its_own_actions(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let list = ["+ GitHub", "Resume workspace", "meadow", BETA];
    app.offers(&list, &["Retry", "Cancel", "Save", "Connect", TEMPORARY, "Leave without saving"]);
    // While it waits, there is only a way to stop that.
    app.update(|s, _, _| s.pending = true);
    app.offers(&["Cancel", "Settings"], &list);
    app.update(|s, _, _| s.pending = false);

    app.act(Action::Add(true));
    app.offers(&["Connect", TEMPORARY, "Cancel"], &list);
    // Nothing can be stored, so a connection can only be for now.
    app.update(|s, _, _| s.writable = false);
    app.offers(&[TEMPORARY], &["Connect"]);
    app.act(Action::Cancel);
    app.offers(&["Retry"], &[]);
    app.update(|s, _, _| s.writable = true);

    // An account keeps to what it is when it is connected again.
    app.act(Action::Reconnect(0));
    app.offers(&["Reconnect"], &[TEMPORARY, "Connect"]);
    app.update(|s, _, _| s.book.entries[0].temporary = true);
    app.offers(&[TEMPORARY], &["Reconnect", "Connect"]);

    app.update(|s, _, _| s.screen = Screen::SaveFailed);
    app.offers(&["Reload accounts", "Cancel"], &[TEMPORARY]);
    app.update(|s, _, _| s.fallback = Some(account("new")));
    app.offers(&[TEMPORARY], &list);

    app.update(|s, _, _| {
        s.screen = Screen::List;
        s.book.entries[1].temporary = true;
    });
    app.offers(&["+ GitHub"], &["Next tasks"]);
}

#[gpui_kit::test]
fn a_tree_lists_each_root_once_and_no_accounts(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("p secondary-2 secondary-1");
    app.offers(&["Accounts", "Reconnect"], &[BETA, "Leave without saving", "Save", "Cancel"]);
    let roots = |app: &mut App, root: &str| {
        let found = app.find(root);
        app.press("escape");
        let named = |entry: &String| {
            let group = ["Tabs", "Pinned roots", "Recent roots"]
                .into_iter()
                .find(|group| entry.contains(&format!(", {group}")));
            group.filter(|_| entry.starts_with(root))
        };
        found.iter().filter_map(named).collect::<Vec<_>>()
    };
    assert_eq!(roots(&mut app, "TEAM-10"), ["Tabs"]);
    assert_eq!(roots(&mut app, "TEAM-20"), ["Tabs"]);
    // Both roots were shown before, and one is pinned.
    app.press("secondary-w");
    assert_eq!(roots(&mut app, "TEAM-10"), ["Pinned roots"]);
    app.press("p");
    app.act(Action::Pinned(0));
    app.shown();
    app.press("secondary-1 secondary-w");
    app.act_unpin(1);
    assert_eq!(roots(&mut app, "TEAM-20"), ["Recent roots"]);
}

#[gpui_kit::test]
fn a_recent_root_is_found_again_after_the_list_changed(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("secondary-2 secondary-w");
    app.find("TEAM-20");
    app.desk(|desk, _, _| desk.recent.insert(0, "TEAM-40".into()));
    app.press("enter");
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
}

#[gpui_kit::test]
fn a_view_of_an_open_root_reads_nothing(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.choose("meadow");
    assert_eq!(OPENED.take(), [""; 0]);
    assert_eq!(app.roots(), ["TEAM-10", "TEAM-20"]);
}

#[gpui_kit::test]
fn accounts_that_look_alike_are_told_apart(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    // The same person and site, connected with another account.
    app.update(|s, _, cx| {
        let mut twin = account("alpha");
        twin.id = "id-twin".into();
        let tabs = vec![Position::filtered("TEAM-10".into(), String::new())];
        s.store.put(&twin, Some(Workspace::sample(tabs, &[]))).unwrap();
        s.book.entries[1] = twin;
        cx.notify();
    });
    app.shown();
    let found = app.find("offline alpha");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].replace(", on", ""), found[1]);
    app.press("down");
    app.update(|_, _, cx| cx.notify());
    app.press("enter");
    assert_eq!(app.update(|s, _, _| s.selected), Some(1));

    app.act(Action::Tasks);
    app.shown();
    let found = app.find("team-10 lantern");
    assert!(found.len() == 2 && found[0] == found[1], "{found:?}");
    app.press("down");
    app.update(|_, _, cx| cx.notify());
    app.press("enter");
    assert_eq!(app.place().unwrap(), ("TEAM-10".into(), "TEAM-11".into()));
    assert_eq!(app.update(|s, _, _| s.selected), Some(1));
}

const IMPORT: &str = Command::Import.name();
const UNDO: &str = Command::UndoImport.name();

#[gpui_kit::test]
fn an_import_has_the_same_actions_as_its_buttons(cx: &mut TestAppContext) {
    let seen = std::cell::RefCell::new(vec![]);
    tour(&mut App::new(cx), &|app, name| {
        let on_list = app.update(|s, _, _| s.screen == Screen::List);
        let screen = app.screen();
        let mut buttons = screen.with_role("Button");
        buttons.retain(|name| if on_list { [IMPORT, UNDO].contains(name) } else { !["Commands", "Settings"].contains(name) });
        let mut listed = app.update(|s, _, cx| s.offers(cx)).unwrap().entries;
        listed.retain(|entry| if on_list { [IMPORT, UNDO].contains(&entry.name.as_str()) } else { entry.group == Group::Here });
        assert!(listed.iter().all(|entry| entry.blocked.is_none()));
        let mut listed: Vec<_> = listed.iter().map(|entry| entry.name.as_str()).collect();
        buttons.sort();
        listed.sort();
        assert_eq!(listed, buttons, "{name}");
        seen.borrow_mut().push(format!("{name}: {}", buttons.join(" ")));
    });
    let seen = seen.into_inner();
    for expected in [
        "import-no-file: Cancel Choose a file… Look again",
        "import-choosing: Cancel",
        "import-reading: Cancel",
        "import-damaged-file: Cancel Choose another file… Try again",
        "import-preview: Cancel Choose another file… Import",
        "import-already-here: Choose another file… Close",
        "import-undo: Cancel Undo import",
        "import-offer: Import from Canopy Electron…",
        "import-done: Import from Canopy Electron… Undo import…",
        "import-no-undo: Import from Canopy Electron…",
    ] {
        assert!(seen.iter().any(|seen| seen == expected), "{expected}: {seen:#?}");
    }
}

#[gpui_kit::test]
fn an_import_and_its_undo_work_from_the_list(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.choose(IMPORT);
    let path = leave(&app, "[");
    app.choose("Look again");
    std::fs::write(&path, theirs()).unwrap();
    app.choose("Try again");
    assert!(app.shown().contains("Import this workspace?"));
    app.choose("Import");
    assert_eq!(app.screen().focused(), IMPORT);
    assert!(app.saved().contains("HARBOR-900"));
    app.choose(UNDO);
    assert!(app.saved().contains("HARBOR-900"));
    app.choose("Undo import");
    assert_eq!(app.screen().focused(), IMPORT);
    assert!(!app.saved().contains("HARBOR-900"));
    // Escape closes the list and then the screen.
    app.choose(IMPORT);
    app.find("Import");
    assert_eq!(app.press("escape").focused(), "Import this workspace?");
    assert_eq!(app.press("escape").focused(), IMPORT);
    assert!(!app.saved().contains("HARBOR-900"));
}

#[gpui_kit::test]
fn the_list_waits_with_the_file_dialog(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let path = leave(&app, &theirs());
    let choices = ["Import", "Choose another file…", IMPORT, "+ GitHub", BETA];
    go(&mut app, Do::Look);
    app.choose("Choose another file…");
    app.offers(&["Cancel", "Settings"], &choices);
    app.find("Cancel");
    app.press("escape");
    assert!(app.update(|s, _, _| s.screen == Screen::Import && s.pending), "only the list closed");
    app.choose("Cancel");
    assert!(app.update(|s, _, _| s.screen == Screen::List && !s.pending));
    app.v.simulate_path_prompt_response(|_| None);

    // An answer that arrives behind the list changes what it offers.
    go(&mut app, Do::Look);
    app.act(Action::Import(Do::Choose));
    app.find("Choose another file…");
    app.v.simulate_path_prompt_response(|_| Some(vec![path]));
    app.shown();
    app.offers(&["Import", "Choose another file…"], &[IMPORT]);
    assert_eq!(app.screen().focused(), "Import this workspace?");

    // Leaving a preview with nothing in it cancels the dialog that opened over it.
    app.choose("Import");
    app.choose(IMPORT);
    app.screen().get("Button", "Close");
    app.choose("Choose another file…");
    app.screen().get("Button", "Cancel");
}
