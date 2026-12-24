//! Saving the tabs soon after they change.

use super::{BUSY, CHANGED, COPIED, SETTLED, Save, Store, Workspace};
use crate::{
    account_window::{
        Accounts, Action,
        harness::{ANSWER, App, account},
        importing::{Do, tests::{go, leave, look_now, theirs}},
        leaving::Leaving,
    },
    desk::position::Position,
    model::{Choice, Facet, SortBy},
    profile::Lock,
    settings::{Spacing, Theme, change, reload},
};
use gpui_kit::{App as Cx, TestAppContext};
use std::{os::unix::fs::{MetadataExt, PermissionsExt}, time::Duration};

impl App {
    fn wait(&mut self, time: Duration) {
        self.v.executor().advance_clock(time);
        self.v.run_until_parked();
    }
    /// Changes whenever the file is written, even with the same contents.
    fn file(&self) -> u64 {
        std::fs::metadata(self.profile.workspaces()).unwrap().ino()
    }
    /// What another copy of the app would find on disk.
    fn on_disk(&self) -> Workspace {
        let mut store = Store::new(&self.profile);
        store.refresh().unwrap();
        store.get(&account("alpha")).cloned().unwrap_or_default()
    }
    /// Checks that `keys` alone are saved, but not at once.
    fn saves(&mut self, keys: &str, on_disk: impl Fn(&Workspace) -> bool) {
        assert!(!on_disk(&self.on_disk()), "{keys} changes nothing");
        self.v.simulate_keystrokes(keys);
        self.v.run_until_parked();
        assert!(!on_disk(&self.on_disk()), "{keys} saved at once");
        self.wait(SETTLED);
        assert!(on_disk(&self.on_disk()), "{keys} not saved");
        assert_eq!(self.problem(), "");
    }
}

#[gpui_kit::test]
fn every_change_to_the_tabs_is_saved_by_itself(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.saves("r", |ws| ws.tabs[0].query.is_empty());
    app.saves("/ m e a", |ws| ws.tabs[0].query == "mea");
    app.saves("escape r d", |ws| ws.tabs[0].arrangement.hide_done);
    app.saves("d s", |ws| {
        ws.tabs[0].arrangement.filters.has(Facet::Status, &Choice::Name("Active".into()))
    });
    app.saves("s t down down space", |ws| ws.tabs[0].arrangement.sort.by != SortBy::Provider);
    app.press("escape");
    let folded = |ws: &Workspace| serde_json::to_value(&ws.tabs[0]).unwrap()["folded"] != serde_json::json!([]);
    app.saves("home left", folded);
    app.saves("right", |ws| !folded(ws));
    app.saves("g", |ws| serde_json::to_value(&ws.tabs[0]).unwrap()["graph"] == true);
    app.saves("secondary-2", |ws| ws.active == 1);
    app.saves("secondary-w", |ws| ws.tabs.len() == 1 && ws.closed.len() == 1);
    app.saves("secondary-shift-t", |ws| ws.tabs.len() == 2 && ws.closed.is_empty());
}

#[gpui_kit::test]
fn a_switch_between_tabs_that_look_the_same_is_saved(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("r");
    app.wait(SETTLED);
    app.saves("secondary-2", |ws| ws.active == 1);
}

#[gpui_kit::test]
fn a_root_that_is_open_again_no_longer_counts_as_closed(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.saves("secondary-2 secondary-w", |ws| ws.closed.len() == 1);
    // It is opened as a recent root, which leaves the list of closed tabs alone.
    app.act(Action::Recent(0));
    app.shown();
    app.wait(SETTLED);
    let ws = app.on_disk();
    assert_eq!((ws.tabs.len(), ws.closed.len()), (2, 0));
}

#[gpui_kit::test]
fn a_tab_that_could_not_be_opened_stays_in_the_file(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    ANSWER.set(Box::new(|_, root, _| {
        if root == "TEAM-20" { Err("Provider unavailable.") } else { Ok(()) }
    }));
    app.open_tabs();
    assert_eq!(app.roots(), ["TEAM-10"]);
    app.press("d");
    app.wait(SETTLED);
    let ws = app.on_disk();
    let roots: Vec<_> = ws.tabs.iter().map(|tab| tab.root.as_str()).collect();
    assert_eq!((roots, ws.active), (vec!["TEAM-10", "TEAM-20"], 0));
    assert!(ws.tabs[0].arrangement.hide_done);
}

#[gpui_kit::test]
fn typing_is_saved_once_it_stops(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("r /");
    app.wait(SETTLED);
    let before = app.saved();
    for key in ["h", "a", "r", "b", "o", "r"] {
        app.v.simulate_keystrokes(key);
        app.wait(SETTLED * 3 / 4);
        assert_eq!(app.saved(), before, "{key}");
    }
    app.wait(SETTLED);
    assert_eq!(app.on_disk().tabs[0].query, "harbor");
    // Looking around changes nothing that has to be saved.
    app.press("escape");
    let before = app.file();
    app.press("down up enter down");
    app.wait(SETTLED * 4);
    assert_eq!(app.file(), before);
}

#[gpui_kit::test]
fn opening_a_workspace_saves_it_only_once(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.act(Action::Resume);
    app.shown();
    // Opening saves the tabs itself.
    let before = app.file();
    app.press("down up");
    app.wait(SETTLED * 4);
    assert_eq!(app.file(), before);
}

#[gpui_kit::test]
fn a_crash_loses_only_the_last_moment(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("r d secondary-2");
    app.wait(SETTLED);
    // Nothing else is written from here on.
    app.press("s");
    let left = app.on_disk();
    assert_eq!((left.active, left.tabs.len()), (1, 2));
    assert!(left.tabs[0].arrangement.hide_done);
    assert_eq!(left.tabs[1].arrangement.filters.iter().count(), 0);
}

#[gpui_kit::test]
fn a_save_keeps_what_the_window_saved_before_and_after(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let views = app.on_disk().views.len();
    app.press("r");
    app.wait(SETTLED);
    app.press("d");
    app.wait(SETTLED);
    // The window saves this at once, on top of both saves.
    app.press("p");
    assert_eq!(app.problem(), "TEAM-10 pinned.");
    assert!(app.on_disk().tabs[0].arrangement.hide_done);
    app.press("d");
    app.wait(SETTLED);
    let after = app.on_disk();
    assert!(!after.tabs[0].arrangement.hide_done);
    assert_eq!((after.pinned, after.views.len()), (vec!["TEAM-10".into()], views));
    app.act(Action::Cancel);
    assert_eq!(app.problem(), "");
    assert!(app.place().is_none());
}

#[gpui_kit::test]
fn a_file_someone_else_changed_or_damaged_is_left_alone(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let path = app.profile.workspaces();
    let mut other = Store::new(&app.profile);
    other.refresh().unwrap();
    other.put(&account("beta"), None).unwrap();
    let newer = std::fs::read(&path).unwrap();
    let later = br#"{"version":4,"accounts":{}}"#.to_vec();
    for bytes in [newer, b"not json".to_vec(), later, vec![]] {
        std::fs::write(&path, &bytes).unwrap();
        app.update(|s, _, _| s.problem = None);
        app.press("d");
        app.wait(SETTLED * 3);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        // The person hears about it when it matters.
        assert_eq!(app.problem(), "");
        app.act(Action::Cancel);
        assert_ne!(app.problem(), "");
        assert!(app.place().is_some());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}

#[gpui_kit::test]
fn a_busy_file_is_tried_again(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let lock = Lock::take(&app.profile.workspaces().with_extension("lock")).unwrap();
    app.press("d");
    app.wait(SETTLED * 3);
    assert!(!app.on_disk().tabs[0].arrangement.hide_done);
    drop(lock);
    app.wait(SETTLED);
    assert!(app.on_disk().tabs[0].arrangement.hide_done);
    assert_eq!(app.problem(), "");
}

#[gpui_kit::test]
fn a_full_or_locked_folder_is_reported_when_leaving(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let folder = app.profile.workspaces().parent().unwrap().to_owned();
    let before = app.saved();
    let allow = |mode| {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    allow(0o500);
    app.press("d");
    app.wait(SETTLED * 3);
    let (kept, quiet) = (app.saved(), app.problem());
    app.act(Action::Cancel);
    let told = app.problem();
    allow(0o700);
    assert_eq!((kept, quiet), (before, ""));
    assert_eq!(told, super::FAILED);
    // The next change gets there.
    app.press("s");
    app.wait(SETTLED);
    let saved = app.on_disk();
    assert!(saved.tabs[0].arrangement.hide_done && saved.tabs[0].arrangement.filters.iter().count() == 1);
}

#[gpui_kit::test]
fn a_save_on_its_way_gives_way_to_the_window(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("d");
    let late = |app: &mut App| app.update(|s, _, cx| s.save(cx)).unwrap();
    // Disconnecting takes the account out of the file. The tabs must not come back.
    let save = late(&mut app);
    app.update(|s, _, _| s.store.put(&account("alpha"), None)).unwrap();
    let before = app.saved();
    assert_eq!(save.run(), Err(BUSY));
    assert_eq!(app.saved(), before);
    assert!(app.on_disk().tabs.is_empty());
    // Reading the file again calls it off too, such as after leaving without saving.
    let save = late(&mut app);
    app.update(|s, _, _| s.store.refresh()).unwrap();
    assert_eq!(save.run(), Err(BUSY));
    assert_eq!(app.saved(), before);
    // Two in a row build on each other without the window.
    let (first, second) = (late(&mut app), late(&mut app));
    assert_eq!((first.run(), second.run()), (Ok(()), Ok(())));
    assert_eq!(app.on_disk().tabs.len(), 2);
    app.act(Action::Cancel);
    assert_eq!(app.problem(), "");
}

#[gpui_kit::test]
fn nothing_is_saved_on_the_way_out_or_without_a_tree(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let before = app.saved();
    app.press("d");
    // As after choosing to quit without saving.
    app.update(|s, _, _| s.leaving = Some(Leaving::Approved));
    app.wait(SETTLED * 3);
    assert_eq!(app.saved(), before);
    app.update(|s, _, _| {
        s.leaving = None;
        s.tree = None;
    });
    app.wait(SETTLED * 3);
    assert_eq!(app.saved(), before);
}

#[gpui_kit::test]
fn a_session_only_account_saves_nothing(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.wait(SETTLED);
    let before = app.saved();
    app.update(|s, _, _| s.book.entries[0].temporary = true);
    app.press("d");
    app.wait(SETTLED * 3);
    assert_eq!(app.saved(), before);
}

#[gpui_kit::test]
fn workspaces_that_are_still_to_be_copied_come_first(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.press("d");
    let save = app.update(|s, _, cx| s.save(cx)).unwrap();
    let pilot = app.profile.pilot_workspaces().unwrap();
    std::fs::create_dir_all(pilot.parent().unwrap()).unwrap();
    std::fs::rename(app.profile.workspaces(), &pilot).unwrap();
    assert_eq!(save.run(), Err(COPIED));
    assert!(!app.profile.workspaces().exists());
    // Without them, a file that is gone counts as changed by someone else.
    std::fs::remove_file(pilot).unwrap();
    let save = app.update(|s, _, cx| s.save(cx)).unwrap();
    assert_eq!(save.run(), Err(CHANGED));
    assert!(!app.profile.workspaces().exists());
}

/// Saves that arrive when their tree has closed already. Each adds a tab for its root.
fn stragglers(app: &mut App) -> impl FnMut(&mut App, &str, &'static str) -> Save + use<> {
    let shown = |s: &Accounts, cx: &Cx| s.shown(s.tree.as_ref().unwrap().read(cx));
    let mut shown = app.update(|s, _, cx| [(); 4].map(|_| shown(s, cx))).into_iter();
    move |app, name, root| {
        let mut shown = shown.next().unwrap();
        shown.missing.push(Position::filtered(root.into(), String::new()));
        app.update(|s, _, _| Save { store: s.store.clone(), account: account(name), shown })
    }
}

#[gpui_kit::test]
fn an_import_and_its_undo_know_what_was_just_saved(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let mut straggler = stragglers(&mut app);
    leave(&app, &theirs());
    app.act(Action::Cancel);
    go(&mut app, Do::Look);
    // One lands behind the preview.
    straggler(&mut app, "alpha", "TEAM-71").run().unwrap();
    app.v.update(|_, cx| change(cx, |c| c.theme = Theme::Light));
    // One is for an account that has nothing to import, and one comes too late.
    straggler(&mut app, "beta", "TEAM-73").run().unwrap();
    let late = straggler(&mut app, "alpha", "TEAM-74");
    go(&mut app, Do::Import);
    assert_eq!(app.problem(), "");
    let saved = app.saved();
    for root in ["TEAM-71", "TEAM-73", "HARBOR-900"] {
        assert!(saved.contains(root), "{root}");
    }
    assert_eq!(late.run(), Err(BUSY));
    assert_eq!(app.saved(), saved);
}

#[gpui_kit::test]
fn a_preview_counts_what_was_saved_while_the_file_was_read(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let mut straggler = stragglers(&mut app);
    leave(&app, &theirs());
    app.act(Action::Cancel);
    app.act(Action::Import(Do::Look));
    straggler(&mut app, "alpha", "TEAM-71").run().unwrap();
    assert!(app.shown().contains("Import this workspace?"));
    go(&mut app, Do::Import);
    assert_eq!(app.problem(), "");
    assert!(app.saved().contains("TEAM-71") && app.saved().contains("HARBOR-900"));
}

#[gpui_kit::test]
fn undo_lists_what_was_just_saved(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let mut straggler = stragglers(&mut app);
    leave(&app, &theirs());
    app.act(Action::Cancel);
    go(&mut app, Do::Look);
    go(&mut app, Do::Import);
    let shown = go(&mut app, Do::AskUndo);
    assert!(!shown.contains("TEAM-71"), "{shown}");
    straggler(&mut app, "alpha", "TEAM-71").run().unwrap();
    app.v.update(|_, cx| change(cx, |c| c.theme = Theme::Light));
    let shown = app.shown();
    assert!(shown.contains("Tabs you opened: TEAM-71"), "{shown}");
    // What nobody agreed to lose stops it, and another account's tabs don't.
    straggler(&mut app, "alpha", "TEAM-72").run().unwrap();
    go(&mut app, Do::Undo);
    assert!(app.problem().contains("changed in the meantime"), "{}", app.problem());
    assert!(app.saved().contains("TEAM-72"));
    app.act(Action::Cancel);
    assert!(go(&mut app, Do::AskUndo).contains("Tabs you opened: TEAM-72"));
    straggler(&mut app, "beta", "TEAM-73").run().unwrap();
    let late = straggler(&mut app, "alpha", "TEAM-74");
    go(&mut app, Do::Undo);
    assert_eq!(app.problem(), "");
    let saved = app.saved();
    assert!(!saved.contains("TEAM-72") && !saved.contains("HARBOR-900") && saved.contains("TEAM-73"));
    assert_eq!(late.run(), Err(BUSY));
    assert_eq!(app.saved(), saved);
}

#[gpui_kit::test]
fn accounts_shows_what_was_saved_while_it_loaded(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let mut straggler = stragglers(&mut app);
    app.act(Action::Cancel);
    app.act(Action::Retry);
    straggler(&mut app, "alpha", "TEAM-71").run().unwrap();
    app.shown();
    let tabs = app.update(|s, _, _| s.store.get(&account("alpha")).unwrap().tabs.len());
    assert_eq!(tabs, 3);
}

/// What an import leaves behind while it runs: its record, and the settings it brings.
fn traces(app: &mut App) -> [Vec<u8>; 2] {
    leave(app, &theirs());
    go(app, Do::Look);
    go(app, Do::Import);
    let left = [app.profile.import(), app.profile.settings()];
    let left = left.map(|path| std::fs::read(path).unwrap());
    go(app, Do::AskUndo);
    go(app, Do::Undo);
    left
}

/// As if another copy of the app had died after it replaced the settings. Gives back the record.
fn stop_half_way(app: &mut App, [record, settings]: &[Vec<u8>; 2]) -> Vec<u8> {
    let mut record: serde_json::Value = serde_json::from_slice(record).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&app.saved()).unwrap();
    let name = account("alpha").name();
    record["accounts"][&name]["before"] = saved["accounts"][&name].clone();
    let record = serde_json::to_vec(&record).unwrap();
    std::fs::write(app.profile.next_import(), &record).unwrap();
    std::fs::write(app.profile.settings(), settings).unwrap();
    let profile = app.profile.clone();
    app.v.update(|_, cx| reload(&profile, cx));
    assert_eq!(look_now(app).theme, Theme::Dark);
    record
}

/// The import is taken back, and the window shows and keeps the settings from before it.
fn is_taken_back(app: &mut App) {
    let profile = app.profile.clone();
    assert!(!profile.next_import().exists() && !profile.settings().exists());
    assert_eq!(look_now(app).theme, Theme::System);
    app.v.update(|_, cx| change(cx, |c| c.spacing = Spacing::Compact));
    assert!(!std::fs::read_to_string(profile.settings()).unwrap().contains("theme"));
}

#[gpui_kit::test]
fn an_import_that_stopped_half_way_ends_only_with_the_window_watching(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let profile = app.profile.clone();
    let traces = traces(&mut app);
    app.open_tabs();
    app.wait(SETTLED);
    let record = stop_half_way(&mut app, &traces);
    let before = app.saved();
    app.press("d");
    app.wait(SETTLED * 3);
    assert_eq!((app.saved(), app.problem()), (before, ""));
    assert_eq!(std::fs::read(profile.next_import()).unwrap(), record);
    assert_eq!(std::fs::read(profile.settings()).unwrap(), traces[1]);
    assert_eq!(look_now(&mut app).theme, Theme::Dark);

    app.act(Action::Cancel);
    assert_eq!(app.problem(), "");
    assert!(app.on_disk().tabs[0].arrangement.hide_done);
    is_taken_back(&mut app);
}

#[gpui_kit::test]
fn opening_tabs_or_disconnecting_can_end_an_import_too(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let traces = traces(&mut app);
    stop_half_way(&mut app, &traces);
    app.open_tabs();
    assert_eq!(app.problem(), "");
    is_taken_back(&mut app);

    app.act(Action::Cancel);
    std::fs::remove_file(app.profile.settings()).unwrap();
    stop_half_way(&mut app, &traces);
    app.act(Action::Remove(0));
    app.act(Action::Confirm(0));
    app.shown();
    assert_eq!(app.problem(), "");
    is_taken_back(&mut app);
}

#[gpui_kit::test]
fn a_settings_file_that_cannot_be_read_is_named(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let traces = traces(&mut app);
    app.open_tabs();
    app.wait(SETTLED);
    stop_half_way(&mut app, &traces);
    let settings = app.profile.settings();
    std::fs::remove_file(&settings).unwrap();
    std::fs::create_dir(&settings).unwrap();
    app.press("d");
    app.act(Action::Cancel);
    let why = format!(
        "Canopy can't save, because it can't read its settings file {}. Check that you're allowed to read that file, then try again.",
        settings.display()
    );
    assert_eq!(app.problem(), why);
    std::fs::remove_dir(&settings).unwrap();
}

#[gpui_kit::test]
fn an_import_that_cannot_be_read_holds_up_no_save(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.wait(SETTLED);
    let path = app.profile.next_import();
    for record in ["damaged", r#"{"version":99}"#] {
        std::fs::write(&path, record).unwrap();
        let before = app.on_disk().tabs[0].arrangement.hide_done;
        app.press("d");
        app.wait(SETTLED * 3);
        assert_ne!(app.on_disk().tabs[0].arrangement.hide_done, before, "{record}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), record);
    }
}
