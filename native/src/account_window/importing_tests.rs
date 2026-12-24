use super::*;
use crate::{
    account_window::{
        harness::{App, WORKSPACE, account, issue, read_workspace, said},
        leaving,
    },
    handoff::{self, LIFETIME, REFUSED},
    settings::{Choices, Settings, Theme},
};
use gpui_kit::TestAppContext;
use serde_json::json;
use std::{fs, prelude::v1::test};

const JIRA: &str = include_str!("../../fixtures/electron-jira.json");
const GITHUB: &str = include_str!("../../fixtures/electron-github.json");
const IMPORT: &str = Command::Import.name();
const UNDO: &str = Command::UndoImport.name();
const PREVIEW: &str = "Import this workspace?";

/// A large workspace of Canopy Electron that belongs to `alpha`.
pub(in crate::account_window) fn theirs() -> String {
    let owner = crate::electron::tests::jira().tabs[0].connection.clone();
    JIRA.replace(&owner, &handoff::connection(&account("alpha")))
}

/// Puts `contents` where Canopy Electron keeps its workspace.
pub(in crate::account_window) fn leave(app: &App, contents: &str) -> PathBuf {
    let folder = app.profile.electron().unwrap();
    fs::create_dir_all(folder).unwrap();
    let path = electron::usual(folder);
    fs::write(&path, contents).unwrap();
    path
}

pub(in crate::account_window) fn go(app: &mut App, what: Do) -> String {
    app.act(Action::Import(what));
    app.shown()
}

/// The app with a workspace of Canopy Electron, in Accounts.
fn ready(cx: &mut TestAppContext, contents: &str) -> App {
    let mut app = App::new(cx);
    leave(&app, contents);
    app.act(Action::Cancel);
    app.shown();
    app
}

fn files(app: &App) -> [Option<Vec<u8>>; 3] {
    let profile = &app.profile;
    [profile.workspaces(), profile.settings(), profile.import()].map(|path| fs::read(path).ok())
}

pub(in crate::account_window) fn look_now(app: &mut App) -> Choices {
    app.v.update(|_, cx| cx.global::<Settings>().choices)
}

pub(in crate::account_window) fn change(app: &mut App, to: impl FnOnce(&mut Choices)) {
    app.v.update(|_, cx| settings::change(cx, to));
}

fn screen(app: &mut App) -> Screen {
    app.update(|s, _, _| s.screen)
}

fn notice(app: &mut App) -> &'static str {
    app.update(|s, _, _| s.notice.unwrap_or_default())
}

/// Shows every screen of an import to `see`, by name, and leaves nothing behind.
pub(in crate::account_window) fn tour(app: &mut App, see: &impl Fn(&mut App, &str)) {
    go(app, Do::Look);
    see(app, "import-no-file");
    app.update(|s, _, _| (s.importing.choosing, s.pending) = (true, true));
    see(app, "import-choosing");
    app.update(|s, w, cx| s.chosen(Err(()), w, cx));
    see(app, "import-no-dialog");
    app.act(Action::Cancel);
    let path = leave(app, "[");
    app.act(Action::Cancel);
    see(app, "import-offer");
    app.update(|s, _, _| {
        s.screen = Screen::Import;
        s.importing.step = Step::Reading;
        s.pending = true;
    });
    see(app, "import-reading");
    app.act(Action::Cancel);
    go(app, Do::Look);
    see(app, "import-damaged-file");
    fs::write(&path, theirs()).unwrap();
    go(app, Do::Again);
    see(app, "import-preview");
    app.press("end");
    see(app, "import-preview-end");
    let lock = app.profile.workspaces().with_extension("lock");
    let held = app.profile.lock(&lock).unwrap();
    go(app, Do::Import);
    see(app, "import-problem");
    drop(held);
    go(app, Do::Import);
    see(app, "import-done");
    go(app, Do::Look);
    see(app, "import-already-here");
    app.act(Action::Cancel);
    go(app, Do::AskUndo);
    see(app, "import-undo");
    app.act(Action::Cancel);
    let own = app.update(|s, _, _| s.store.get(&s.book.entries[0]).unwrap().views.keys().position(|name| name == "both"));
    app.act(Action::Forget(own.unwrap()));
    assert!(go(app, Do::AskUndo).contains("Views you removed: “both”"));
    see(app, "import-undo-since");
    go(app, Do::Undo);
    see(app, "import-undone");
    leave(app, GITHUB);
    go(app, Do::Look);
    see(app, "import-other-accounts");
    app.act(Action::Cancel);
    fs::write(app.profile.import(), "damaged").unwrap();
    app.act(Action::Cancel);
    see(app, "import-no-undo");
    fs::remove_file(app.profile.import()).unwrap();
    fs::remove_file(&path).unwrap();
    app.act(Action::Cancel);
}

#[gpui_kit::test]
fn a_workspace_is_offered_and_nothing_is_read_before_the_person_asks(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let screen = app.screen();
    screen.get("Button", IMPORT);
    assert!(screen.named("Label", FOUND).is_none());
    assert!(screen.named("Button", UNDO).is_none());
    WORKSPACE.set(|_| panic!("nobody asked"));
    leave(&app, &theirs());
    app.act(Action::Cancel);
    app.screen().get("Label", FOUND);
}

#[gpui_kit::test]
fn an_import_and_its_undo_work_from_the_keyboard(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    change(&mut app, |c| c.palette = settings::Palette::Ocean);
    let path = leave(&app, &theirs());
    let before = files(&app);
    app.act(Action::Cancel);
    let mut pressed = 0;
    while app.screen().focused() != IMPORT {
        app.press("tab");
        pressed += 1;
        assert!(pressed < 20, "the import can't be reached");
    }
    let shown = app.press("enter");
    assert_eq!(shown.focused(), PREVIEW);
    shown.get("Label", SAFE);
    shown.get("Label", &format!("From {}", path.display()));
    for heading in ["What comes along", "Good to know", "Browser sign-ins", "What stays behind"] {
        shown.get("Heading", heading);
        shown.get("List", heading);
    }
    let lines = shown.with_role("ListItem");
    assert!(lines.contains(&"How Canopy looks. theme (Dark), text size (Large), row spacing (Compact)"));
    assert!(lines.contains(&"Your settings here stay. Not used: palette (Forest). You already chose these in Settings."));
    assert!(files(&app) == before);

    while app.screen().focused() != "Import" {
        app.press("tab");
    }
    let shown = app.press("enter");
    assert_eq!(shown.focused(), IMPORT);
    shown.get("Status", TABS);
    shown.get("Label", "Imported from Canopy Electron just now.");
    assert!(shown.named("Label", FOUND).is_none());
    assert!(app.saved().contains("HARBOR-900") && app.saved().contains("TEAM-20"));
    assert_eq!(fs::read_to_string(&path).unwrap(), theirs());
    let now = look_now(&mut app);
    assert!((now.theme, now.palette) == (Theme::Dark, settings::Palette::Ocean));
    // What Settings saves later must not bring back the look from before.
    change(&mut app, |c| c.spacing = settings::Spacing::Comfortable);
    let kept = settings::Kept::read(&app.profile);
    app.v.update(|_, cx| settings::start(kept, WindowAppearance::Light, cx));
    let now = look_now(&mut app);
    assert!((now.theme, now.text) == (Theme::Dark, settings::TextSize::Large));

    let mut app = app.started_again(cx);
    assert_eq!(look_now(&mut app).theme, Theme::Dark);
    while app.screen().focused() != UNDO {
        app.press("tab");
    }
    let shown = app.press("enter");
    assert_eq!(shown.focused(), "Undo the import?");
    shown.get("ListItem", "Changes you made in Settings. They go back to how they were before the import.");
    assert!(app.saved().contains("HARBOR-900"));
    while app.screen().focused() != "Undo import" {
        app.press("tab");
    }
    let shown = app.press("space");
    assert_eq!(shown.focused(), IMPORT);
    shown.get("Status", UNDONE);
    shown.get("Label", FOUND);
    assert!(shown.named("Button", UNDO).is_none());
    assert!(files(&app) == before);
    let now = look_now(&mut app);
    assert!((now.theme, now.palette) == (Theme::System, settings::Palette::Ocean));
    // The next thing the person does ends the good news.
    app.press("shift-tab");
    app.act(Action::Select(0));
    assert_eq!(notice(&mut app), "");
}

#[gpui_kit::test]
fn canceling_anywhere_changes_nothing(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    let before = files(&app);
    // While the file is read, and before the answer arrives.
    app.act(Action::Import(Do::Look));
    assert!(app.drawn().contains(READING));
    app.v.simulate_keystrokes("escape");
    app.shown();
    assert!(screen(&mut app) == Screen::List);
    // In the preview.
    assert!(go(&mut app, Do::Look).contains(PREVIEW));
    assert_eq!(app.press("escape").focused(), IMPORT);
    // While the file dialog is open. Its answer comes too late.
    app.act(Action::Import(Do::Look));
    app.shown();
    let shown = go(&mut app, Do::Choose);
    assert!(shown.contains(CHOOSING) && !shown.contains("What comes along"));
    app.press("escape");
    let path = electron::usual(app.profile.electron().unwrap());
    app.v.simulate_path_prompt_response(|_| Some(vec![path]));
    WORKSPACE.set(|_| panic!("nobody waits for this file"));
    app.shown();
    assert!(screen(&mut app) == Screen::List);
    assert!(app.update(|s, _, _| matches!(s.importing.step, Step::Missing)));
    WORKSPACE.set(read_workspace);
    // Before Undo.
    go(&mut app, Do::Look);
    go(&mut app, Do::Import);
    let after = files(&app);
    assert!(after != before);
    assert!(go(&mut app, Do::AskUndo).contains("Undo the import?"));
    assert_eq!(app.press("escape").focused(), IMPORT);
    assert!(files(&app) == after);
}

#[gpui_kit::test]
fn a_person_can_choose_another_file(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let shown = go(&mut app, Do::Look);
    let usual = electron::usual(app.profile.electron().unwrap());
    let missing = format!("Canopy found no workspace from Canopy Electron at {}.", usual.display());
    assert!(shown.contains(&missing) && shown.contains(HOW_TO_EXPORT));
    let backup = app.home.path().join("backup.json");
    fs::write(&backup, theirs()).unwrap();
    app.act(Action::Import(Do::Choose));
    app.v.simulate_path_prompt_response(|asked| {
        assert!(asked.files && !asked.directories && !asked.multiple);
        None
    });
    let shown = app.shown();
    assert!(shown.contains(&missing) && !shown.contains(CHOOSING));
    app.act(Action::Import(Do::Choose));
    let chosen = backup.clone();
    app.v.simulate_path_prompt_response(|_| Some(vec![chosen]));
    let shown = app.shown();
    assert!(shown.contains(PREVIEW) && shown.contains(&backup.display().to_string()));

    // Closing the dialog keeps the preview, and so does a desktop without one.
    app.act(Action::Import(Do::Choose));
    app.v.simulate_path_prompt_response(|_| None);
    assert!(app.shown().contains(PREVIEW));
    app.update(|s, w, cx| s.chosen(Err(()), w, cx));
    assert!(app.shown().contains(PREVIEW));
    app.screen().get("Alert", NO_CHOOSER);
    go(&mut app, Do::Import);
    app.act(Action::Import(Do::AskUndo));
    assert!(app.shown().contains(&backup.display().to_string()));

    // It appears later.
    app.act(Action::Cancel);
    fs::write(&backup, "[").unwrap();
    app.act(Action::Import(Do::Look));
    app.update(|s, w, cx| s.chosen(Ok(Some(vec![backup.clone()])), w, cx));
    let shown = app.shown();
    assert!(shown.contains(&Problem::Damaged.explain(&backup)));
    fs::write(&backup, theirs()).unwrap();
    assert!(go(&mut app, Do::Again).contains(&backup.display().to_string()));
}

#[gpui_kit::test]
fn a_separate_profile_only_takes_a_file_the_person_chooses(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    let separate = app.home.isolated("separate");
    app.update(|s, _, _| s.profile = separate);
    app.act(Action::Cancel);
    assert!(!app.shown().contains(FOUND));
    let shown = go(&mut app, Do::Look);
    assert!(shown.contains(SEPARATE) && !shown.contains("Look again"));
}

#[gpui_kit::test]
fn a_file_that_cannot_be_used_says_why_and_can_be_tried_again(cx: &mut TestAppContext) {
    let mut app = ready(cx, "[");
    let path = electron::usual(app.profile.electron().unwrap());
    let before = files(&app);
    app.act(Action::Import(Do::Look));
    app.screen().get("Alert", &Problem::Damaged.explain(&path));
    app.screen().get("Button", "Try again");
    WORKSPACE.set(|_| Err("no reader"));
    let shown = go(&mut app, Do::Again);
    assert!(shown.contains("Canopy couldn't start the part of the app"), "{shown}");
    WORKSPACE.set(|_| panic!("a reader that crashed"));
    let shown = go(&mut app, Do::Again);
    assert!(shown.contains("Canopy couldn't start the part of the app"), "{shown}");
    fs::remove_file(&path).unwrap();
    app.act(Action::Import(Do::Again));
    app.screen().get("Alert", &Problem::Missing.explain(&path));
    // Only a file that is there now is offered.
    app.act(Action::Cancel);
    assert!(!app.shown().contains(FOUND));
    assert!(files(&app) == before);
}

#[gpui_kit::test]
fn a_damaged_workspace_here_stops_the_import_before_the_file_is_read(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    WORKSPACE.set(|_| panic!("too late to read"));
    let saved = app.saved();
    fs::write(app.profile.workspaces(), "damaged").unwrap();
    app.act(Action::Import(Do::Look));
    let shown = app.shown();
    assert!(shown.contains("is damaged. The file was left unchanged.") && shown.contains(NOTHING));
    assert_eq!(app.saved(), "damaged");
    go(&mut app, Do::Again);
    assert_eq!(app.saved(), "damaged");
    fs::write(app.profile.workspaces(), saved).unwrap();
    WORKSPACE.set(read_workspace);
    assert!(go(&mut app, Do::Again).contains(PREVIEW));
}

#[gpui_kit::test]
fn an_import_that_fails_keeps_the_preview_and_says_why(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    let before = files(&app);
    go(&mut app, Do::Look);
    let lock = app.profile.workspaces().with_extension("lock");
    let held = app.profile.lock(&lock).unwrap();
    app.act(Action::Import(Do::Import));
    let busy = "Another copy of Canopy is saving. Wait a moment, then try again.";
    app.screen().get("Alert", &format!("{busy} Nothing was imported."));
    assert!(app.shown().contains(PREVIEW));
    assert!(files(&app) == before);
    drop(held);
    go(&mut app, Do::Import);
    assert_eq!(notice(&mut app), TABS);

    let after = files(&app);
    go(&mut app, Do::AskUndo);
    let held = app.profile.lock(&lock).unwrap();
    app.act(Action::Import(Do::Undo));
    app.screen().get("Alert", &format!("{busy} Nothing was undone."));
    assert!(app.shown().contains("Undo the import?"));
    assert!(files(&app) == after);
    drop(held);
    go(&mut app, Do::Undo);
    assert!(files(&app) == before);
}

#[gpui_kit::test]
fn a_settings_file_that_goes_back_is_shown_again(cx: &mut TestAppContext) {
    // The app ended after it saved the settings and before it saved the workspace.
    let mut app = ready(cx, &theirs());
    let before = files(&app);
    go(&mut app, Do::Look);
    go(&mut app, Do::Import);
    fs::rename(app.profile.import(), app.profile.next_import()).unwrap();
    fs::write(app.profile.workspaces(), before[0].as_ref().unwrap()).unwrap();
    let mut app = app.started_again(cx);
    assert!(files(&app) == before);
    assert_eq!(look_now(&mut app), Choices::default());
    app.screen().get("Label", FOUND);
}

#[gpui_kit::test]
fn the_preview_says_why_there_is_nothing_to_import(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    go(&mut app, Do::Look);
    go(&mut app, Do::Import);
    let nothing = |app: &mut App, why: &str| {
        let shown = go(app, Do::Look);
        assert!(shown.contains("Nothing to import") && shown.contains(why), "{shown}");
        let screen = app.screen();
        screen.get("Button", "Close");
        assert!(screen.named("Button", "Import").is_none());
        let before = files(app);
        app.act(Action::Import(Do::Import));
        assert!(app.shown().contains("Nothing to import"));
        assert!(files(app) == before);
        app.act(Action::Cancel);
    };
    nothing(&mut app, "Everything that can come along from this file is already here.");
    leave(&app, GITHUB);
    nothing(&mut app, "because the accounts below aren't ready");
    let mut empty: serde_json::Value = serde_json::from_str(&theirs()).unwrap();
    for part in ["tabs", "closed", "pinned", "recent", "views"] {
        empty[part] = json!([]);
    }
    empty["active"] = json!(null);
    leave(&app, &empty.to_string());
    nothing(&mut app, "This file has nothing that can come along.");
}

#[gpui_kit::test]
fn the_end_says_what_to_do_next(cx: &mut TestAppContext) {
    let mut app = ready(cx, GITHUB);
    go(&mut app, Do::Look);
    let shown = go(&mut app, Do::Import);
    assert!(shown.contains(&format!("{LOOKS} {MORE}")), "{shown}");
    app.act(Action::Select(1));
    leave(&app, &theirs());
    go(&mut app, Do::Look);
    go(&mut app, Do::Import);
    assert_eq!(notice(&mut app), TABS);
    // The account that got something is the one on screen.
    assert_eq!(app.update(|s, _, _| s.selected), Some(0));
}

#[gpui_kit::test]
fn settings_beside_a_preview_changes_what_it_says(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    let shown = go(&mut app, Do::Look);
    assert!(shown.contains("theme (Dark), palette (Forest)"));
    let shown = app.press("secondary-,");
    shown.get("Dialog", "Settings");
    change(&mut app, |c| c.theme = Theme::Light);
    let shown = app.press("escape");
    assert!(shown.named("Dialog", "Settings").is_none());
    assert_eq!(shown.focused(), PREVIEW);
    let shown = app.shown();
    assert!(shown.contains("Not used: theme (Dark)") && shown.contains("How Canopy looks. palette (Forest)"));
    go(&mut app, Do::Import);
    assert_eq!(notice(&mut app), TABS);
    let now = look_now(&mut app);
    assert!((now.theme, now.palette) == (Theme::Light, settings::Palette::Forest));

    let since = "Changes you made in Settings";
    assert!(!go(&mut app, Do::AskUndo).contains(since));
    change(&mut app, |c| c.theme = Theme::Dark);
    assert!(app.shown().contains(since));
    go(&mut app, Do::Undo);
    assert_eq!(notice(&mut app), UNDONE);
    assert_eq!(look_now(&mut app).theme, Theme::Light);
}

#[gpui_kit::test]
fn quitting_during_a_preview_imports_nothing_and_asks_nothing(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    let before = files(&app);
    go(&mut app, Do::Look);
    app.v.simulate_keystrokes("secondary-q");
    app.v.run_until_parked();
    assert_eq!(leaving::tests::QUITS.get(), 1);
    assert!(files(&app) == before);
}

#[gpui_kit::test]
fn quitting_while_the_file_is_read_imports_nothing(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    let before = files(&app);
    app.act(Action::Import(Do::Look));
    assert!(app.v.simulate_close());
    app.v.run_until_parked();
    assert!(files(&app) == before);
}

#[gpui_kit::test]
fn a_command_waits_until_the_import_screen_closes(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    go(&mut app, Do::Look);
    let command = issue("alpha", "TEAM-20", "TEAM-22");
    assert_eq!(app.command(&command), "shown");
    assert!(app.shown().contains(PREVIEW));
    assert_eq!(app.place(), None);
    go(&mut app, Do::Import);
    assert_eq!(app.place(), Some(("TEAM-20".into(), "TEAM-22".into())));
    assert!(app.roots().contains(&"HARBOR-900".to_owned()) || app.saved().contains("HARBOR-900"));

    // It may also take too long.
    app.act(Action::Cancel);
    go(&mut app, Do::AskUndo);
    let launch = app.launch(&[handoff::SWITCH, &command]);
    app.shown();
    assert_eq!(said(launch), "shown");
    app.v.executor().advance_clock(LIFETIME);
    app.screen().get("Alert", REFUSED);
    assert!(app.shown().contains("Undo the import?"));
    app.act(Action::Cancel);
    app.shown();
    assert_eq!(app.place(), None);
}

#[gpui_kit::test]
fn the_buttons_stay_in_view_while_a_long_preview_scrolls(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    app.small();
    go(&mut app, Do::Look);
    let offset = |app: &mut App| app.update(|s, _, _| -s.importing.scroll.offset().y);
    let most = app.update(|s, _, _| s.importing.scroll.max_offset().y);
    assert!(most > px(500.), "{most:?}");
    app.press("down");
    assert_eq!(offset(&mut app), px(LINES));
    app.press("up up");
    assert_eq!(offset(&mut app), px(0.));
    app.press("pagedown");
    let page = offset(&mut app);
    assert!(page > px(LINES), "{page:?}");
    app.press("pageup");
    assert_eq!(offset(&mut app), px(0.));
    app.press("end pagedown");
    assert_eq!(offset(&mut app), most);
    let (bottom, window) = app.update(|s, w, _| {
        (s.importing.scroll.bounds().bottom(), w.viewport_size().height)
    });
    assert!(window - bottom > px(40.), "{bottom:?} leaves no room for the buttons");
    app.press("home");
    assert_eq!(offset(&mut app), px(0.));
}

#[gpui_kit::test]
fn disconnecting_an_account_ends_its_undo(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    change(&mut app, |c| c.theme = Theme::Light);
    for choice in [settings::Palette::Ocean, settings::Palette::Default] {
        change(&mut app, |c| c.palette = choice);
    }
    change(&mut app, |c| c.text = settings::TextSize::Small);
    change(&mut app, |c| c.spacing = settings::Spacing::Compact);
    go(&mut app, Do::Look);
    assert!(go(&mut app, Do::Import).contains(UNDO));
    app.act(Action::Remove(0));
    app.act(Action::Confirm(0));
    assert!(!app.shown().contains(UNDO));
    assert!(!app.profile.import().exists());
}

#[gpui_kit::test]
fn a_damaged_undo_record_says_so_in_accounts(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    fs::write(app.profile.import(), "damaged").unwrap();
    app.act(Action::Cancel);
    let shown = app.shown();
    assert!(shown.contains("Canopy can't undo the last import") && !shown.contains(UNDO));
}

#[gpui_kit::test]
fn enter_opens_the_typed_issue_and_nothing_from_a_button(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.update(|s, w, cx| {
        s.root.update(cx, |input, cx| {
            input.set_value("TEAM-50", w, cx);
            input.focus(w, cx);
        })
    });
    while app.screen().focused() != "Settings" {
        app.press("shift-tab");
    }
    app.press("enter").get("Dialog", "Settings");
    app.press("escape");
    assert_eq!(app.place(), None);
    app.update(|s, w, cx| s.root.update(cx, |input, cx| input.focus(w, cx)));
    app.press("enter");
    assert_eq!(app.place().unwrap().0, "TEAM-50");
}

#[gpui_kit::test]
fn a_choice_that_was_not_saved_stays(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    let settings = app.profile.settings();
    let tmp = settings.with_extension("tmp");
    fs::create_dir(&tmp).unwrap();
    fs::write(tmp.join("full"), "").unwrap();
    change(&mut app, |c| c.theme = Theme::Light);
    assert!(!settings.exists());
    let shown = go(&mut app, Do::Look);
    assert!(shown.contains("Not used: theme (Dark)") && !shown.contains("How Canopy looks. theme"), "{shown}");
    fs::remove_dir_all(&tmp).unwrap();
    go(&mut app, Do::Import);
    let now = look_now(&mut app);
    assert_eq!((now.theme, now.palette), (Theme::Light, settings::Palette::Forest));
    let saved = fs::read_to_string(&settings).unwrap();
    assert!(saved.contains("light") && saved.contains("forest"), "{saved}");
    let shown = go(&mut app, Do::AskUndo);
    assert!(!shown.contains("Changes you made in Settings"), "{shown}");
    go(&mut app, Do::Undo);
    let now = look_now(&mut app);
    assert_eq!((now.theme, now.palette), (Theme::Light, settings::Palette::Default));
    assert_eq!(fs::read_to_string(&settings).unwrap(), r#"{"theme":"light"}"#);
}

#[gpui_kit::test]
fn a_choice_that_was_not_saved_does_not_hide_that_the_file_changed(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    let settings = app.profile.settings();
    let tmp = settings.with_extension("tmp");
    fs::create_dir(&tmp).unwrap();
    fs::write(tmp.join("full"), "").unwrap();
    change(&mut app, |c| c.theme = Theme::Light);
    go(&mut app, Do::Look);
    fs::remove_dir_all(&tmp).unwrap();
    let others = r#"{"palette":"ocean"}"#;
    fs::write(&settings, others).unwrap();
    let before = files(&app);
    app.act(Action::Import(Do::Import));
    assert!(app.problem().contains(NOTHING), "{}", app.problem());
    assert!(files(&app)[0] == before[0] && files(&app)[2].is_none());
}

#[gpui_kit::test]
fn a_separate_profile_does_not_open_what_electron_keeps(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    let usual = electron::usual(app.profile.electron().unwrap());
    let private = usual.with_file_name("cache.json");
    let sign_ins = usual.with_file_name("credentials.json");
    let link = app.home.path().join("backup.json");
    fs::write(&private, theirs()).unwrap();
    fs::write(&sign_ins, theirs()).unwrap();
    fs::hard_link(&sign_ins, &link).unwrap();
    let separate = app.home.isolated("separate");
    app.update(|s, _, _| s.profile = separate);
    app.act(Action::Cancel);
    for path in [private, link] {
        go(&mut app, Do::Look);
        app.update(|s, w, cx| s.chosen(Ok(Some(vec![path.clone()])), w, cx));
        app.shown();
        app.screen().get("Alert", &Problem::Private.explain(&path));
    }
    app.update(|s, w, cx| s.chosen(Ok(Some(vec![usual])), w, cx));
    assert!(app.shown().contains("From "));
}

#[gpui_kit::test]
fn accounts_that_cannot_be_read_are_not_taken_for_disconnected(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    go(&mut app, Do::Look);
    go(&mut app, Do::Import);
    let after = files(&app);
    let load = app.update(|s, _, _| std::mem::replace(&mut s.services.load, |_| Err("no list")));
    app.act(Action::Retry);
    let shown = app.shown();
    assert!(!shown.contains(UNDO), "{shown}");
    assert!(files(&app) == after);
    let shown = go(&mut app, Do::Look);
    assert!(shown.contains("can't read your accounts") && shown.contains(NOTHING), "{shown}");
    app.act(Action::Cancel);
    app.shown();
    assert!(files(&app) == after);
    app.update(|s, _, _| s.services.load = load);
    app.act(Action::Retry);
    assert!(app.shown().contains(UNDO));
    assert!(files(&app) == after);
}

#[gpui_kit::test]
fn a_disconnected_account_does_not_stay_in_the_undo_record(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    go(&mut app, Do::Look);
    go(&mut app, Do::Import);
    // Its tabs can't be removed while something else is saving.
    let held = app.profile.lock(&app.profile.workspaces().with_extension("lock")).unwrap();
    app.act(Action::Remove(0));
    app.act(Action::Confirm(0));
    assert!(app.shown().contains("were not removed"));
    drop(held);
    app.act(Action::Cancel);
    assert!(app.shown().contains(UNDO), "the look can still be undone");
    assert!(app.saved().contains("HARBOR-900"));
    assert!(!fs::read_to_string(app.profile.import()).unwrap().contains("HARBOR-"));
    go(&mut app, Do::AskUndo);
    go(&mut app, Do::Undo);
    assert_eq!(notice(&mut app), UNDONE);
    assert!(app.saved().contains("HARBOR-900"), "nothing comes back for the account");
}

#[gpui_kit::test]
fn saving_after_a_change_that_stopped_half_way_shows_the_look_that_is_back(cx: &mut TestAppContext) {
    let mut app = ready(cx, &theirs());
    let before = files(&app);
    go(&mut app, Do::Look);
    go(&mut app, Do::Import);
    let [_, settings, record] = files(&app);
    go(&mut app, Do::AskUndo);
    go(&mut app, Do::Undo);
    let profile = app.profile.clone();
    fs::write(profile.next_import(), record.unwrap()).unwrap();
    fs::write(profile.settings(), settings.unwrap()).unwrap();
    app.v.update(|_, cx| settings::reload(&profile, cx));
    assert_eq!(look_now(&mut app).theme, Theme::Dark);
    app.act(Action::Forget(0));
    assert!(app.saved().as_bytes() != before[0].as_deref().unwrap());
    assert_eq!(look_now(&mut app), Choices::default());
    assert!(files(&app)[1..] == before[1..] && !profile.next_import().exists());
}
