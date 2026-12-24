//! Comments and descriptions in a saved account.

use super::*;
use crate::{
    account_window::harness::{
        ANSWER, App, COMMENTED, DESCRIBED, DESCRIPTION, ONLINE, OPENED, TEXTS, account, clock,
    },
    accounts::{DENIED, OFFLINE, text::Arrival},
    drafts::{self, Drafts, NOT_SAVED, OUTDATED, SENT},
    saved_trees::Turn,
};
use gpui_kit::TestAppContext;
use serde_json::json;
use std::{os::unix::fs::PermissionsExt, path::PathBuf, prelude::v1::test};

const COMMENT: Action = Action::Write(Kind::Comment);
const DESCRIBE: Action = Action::Write(Kind::Description);
const KINDS: [Kind; 2] = [Kind::Comment, Kind::Description];

/// What the provider makes of a text.
fn reply(result: impl Fn(&str) -> Result<(), TextProblem> + Clone + 'static) {
    let add = result.clone();
    COMMENTED.set(Box::new(move |text| match text {
        Some(text) => add(text).map(|()| Arrival::Added(text.into())),
        None => panic!("nothing should be checked"),
    }));
    DESCRIBED.set(Box::new(move |_, text, _| result(text).map(|()| text.into())));
}

fn fail(problem: impl Fn() -> TextProblem + Clone + 'static) {
    reply(move |_| Err(problem()));
}

/// What a check finds.
fn check(found: impl Fn() -> Result<Arrival, TextProblem> + Clone + 'static) {
    let look = found.clone();
    COMMENTED.set(Box::new(move |text| {
        assert_eq!(text, None, "a check must not send");
        look()
    }));
    DESCRIBED.set(Box::new(move |_, text, check_only| {
        assert!(check_only, "a check must not send");
        match found()? {
            Arrival::Added(_) => Ok(text.into()),
            Arrival::NotAdded => Err(TextProblem::Retry),
            Arrival::Another => Err(TextProblem::Unknown),
        }
    }));
}

fn sent() -> Vec<(String, bool)> {
    TEXTS.take()
}

/// `TEAM-11` is in the trees of both `TEAM-10`, which is on screen, and `TEAM-20`.
fn prepare(mut app: App) -> App {
    ANSWER.set(Box::new(|_, root, rows| {
        if root == "TEAM-20" {
            (rows[1]["id"], rows[1]["key"]) = (json!("11"), json!("TEAM-11"));
            rows[2]["parent"] = json!("TEAM-11");
        }
        for row in rows {
            (row["body"], row["comments"]) = (json!("As it was"), json!(["Sam: First"]));
        }
        Ok(())
    }));
    DESCRIPTION.set(|| Ok(Some("As it was".into())));
    reply(|_| Ok(()));
    app.open_tabs();
    app.press("r home down");
    app.desk(|s, _, _| {
        assert_eq!(s.page.issue(s.page.selected).key, "TEAM-11");
        s.trial.edits.enabled = true;
    });
    sent();
    app
}

fn started(cx: &mut TestAppContext) -> App {
    prepare(App::new(cx))
}

fn act(app: &mut App, action: Action) -> String {
    app.desk(|s, w, cx| s.edit_action(action, w, cx));
    app.shown()
}

/// Opens the card and replaces what is in it, without waiting for the draft to be saved.
fn write(app: &mut App, kind: Kind, text: &str) {
    if !app.desk(|s, _, _| s.editing()) {
        act(app, Action::Write(kind));
    }
    app.press("secondary-a backspace");
    app.v.simulate_input(text);
}

fn wait(app: &mut App) -> String {
    app.v.executor().advance_clock(PAUSE);
    app.shown()
}

fn text(app: &mut App) -> String {
    app.desk(|s, _, cx| s.sheet_mut().unwrap().input.read(cx).value().to_string())
}

fn is_open(app: &mut App) -> bool {
    app.desk(|s, _, _| s.editor.is_some())
}

fn issue(app: &mut App) -> Issue {
    app.desk(|s, _, _| s.page.issue(s.page.selected))
}

/// `TEAM-11` in any tree.
fn known(page: &Page) -> Issue {
    let (issues, ..) = page.contents();
    issues.into_iter().find(|issue| issue.key == "TEAM-11").unwrap().clone()
}

fn body(issue: &Issue) -> &str {
    match &issue.body {
        Description::Text(text) => text,
        _ => panic!("no description"),
    }
}

/// The draft on the disk.
fn draft(app: &mut App, kind: Kind) -> Option<Kept> {
    let issue = issue(app);
    let drafts = Drafts::new(&app.profile);
    let permit = drafts.permit(&account("alpha")).unwrap();
    drafts.get(&permit, &issue, kind).unwrap().map(Kept::from)
}

/// The only draft file.
fn file(app: &App) -> PathBuf {
    let folder = app.profile.drafts().read_dir().unwrap().next().unwrap().unwrap().path();
    let mut files = folder.read_dir().unwrap().map(|file| file.unwrap().path());
    files.find(|file| file.extension().is_some_and(|e| e == "json")).unwrap()
}

/// Makes the disk refuse new drafts, or take them again.
fn block(app: &App, blocked: bool) {
    let folder = app.profile.drafts();
    std::fs::create_dir_all(&folder).unwrap();
    let mode = if blocked { 0o500 } else { 0o700 };
    let folders = folder.read_dir().unwrap().map(|entry| entry.unwrap().path());
    for folder in folders.collect::<Vec<_>>().into_iter().chain([folder]) {
        std::fs::set_permissions(folder, PermissionsExt::from_mode(mode)).unwrap();
    }
}

#[gpui_kit::test]
fn a_saved_text_shows_wherever_the_issue_does(cx: &mut TestAppContext) {
    for (kind, notice) in
        [(Kind::Comment, "Comment added"), (Kind::Description, "Saved and verified")]
    {
        let mut app = started(cx);
        write(&mut app, kind, "Hello");
        app.press("secondary-enter");
        assert!(app.shown().contains(notice));
        assert!(!is_open(&mut app));
        assert_eq!(sent(), [("Hello".into(), false)]);
        assert_eq!(draft(&mut app, kind), None);
        app.pass(1);
        let here = issue(&mut app);
        let there = app.desk(|s, _, _| known(s.tree("TEAM-20").unwrap()));
        for issue in [&here, &there] {
            match kind {
                Kind::Comment => {
                    assert_eq!(issue.comments, ["Sam: First", "Offline alpha\nHello"])
                }
                Kind::Description => assert_eq!(body(issue), "Hello"),
            }
        }
        app.desk(|s, w, cx| {
            if s.page.opened != Some(s.page.selected) {
                s.do_it(DeskAction::Toggle(s.page.selected), w, cx)
            }
        });
        assert!(app.shown().contains("Hello"));
    }
}

#[gpui_kit::test]
fn an_unchanged_description_is_not_sent(cx: &mut TestAppContext) {
    let mut app = started(cx);
    write(&mut app, Kind::Description, "As it was");
    app.press("secondary-enter");
    assert!(!is_open(&mut app) && !app.shown().contains("Saved and verified"));
    assert_eq!((sent(), draft(&mut app, Kind::Description)), (vec![], None));
}

#[gpui_kit::test]
fn what_the_provider_made_of_a_description_is_shown(cx: &mut TestAppContext) {
    let mut app = started(cx);
    DESCRIBED.set(Box::new(|_, text, _| Ok(format!("{text}\r\n"))));
    write(&mut app, Kind::Description, "New");
    app.press("secondary-enter");
    assert_eq!(body(&issue(&mut app)), "New\r\n");
}

#[gpui_kit::test]
fn a_draft_is_saved_after_a_pause(cx: &mut TestAppContext) {
    for kind in KINDS {
        let mut app = started(cx);
        write(&mut app, kind, "Hel");
        app.v.executor().advance_clock(PAUSE - Duration::from_millis(100));
        assert!(!app.shown().contains("Draft saved"));
        // Typing goes on, so the pause starts again.
        app.v.simulate_input("lo");
        app.v.executor().advance_clock(PAUSE - Duration::from_millis(100));
        app.shown();
        assert_eq!(draft(&mut app, kind), None);
        app.v.executor().advance_clock(Duration::from_millis(100));
        assert!(app.shown().contains("Draft saved on this computer."));
        let base = if kind == Kind::Comment { "" } else { "As it was" };
        let kept = Kept { text: "Hello".into(), base: base.into(), sent: false };
        assert_eq!(draft(&mut app, kind), Some(kept));
        app.v.simulate_input("!");
        assert!(!app.shown().contains("Draft saved"));
        assert_eq!(sent(), []);
    }
}

#[gpui_kit::test]
fn escape_keeps_a_draft_for_the_next_start(cx: &mut TestAppContext) {
    for (kind, more) in
        [(Kind::Comment, "Continue comment"), (Kind::Description, "Continue description")]
    {
        let mut app = started(cx);
        write(&mut app, kind, "Half typed");
        app.press("escape");
        assert!(!is_open(&mut app));
        let details = |app: &mut App| {
            app.desk(|s, w, cx| {
                if s.page.opened != Some(s.page.selected) {
                    s.do_it(DeskAction::Toggle(s.page.selected), w, cx)
                }
            });
            app.shown()
        };
        assert!(details(&mut app).contains(more));
        let mut app = prepare(app.started_again(cx));
        assert!(details(&mut app).contains(more));
        let other = if kind == Kind::Comment { "Edit description" } else { "Add comment" };
        assert!(details(&mut app).contains(other));
        // The provider isn't asked for a description that the draft already has.
        DESCRIPTION.set(|| panic!("a draft needs no other text"));
        let said = act(&mut app, Action::Write(kind));
        assert!(said.contains("Draft saved on this computer."), "{said}");
        assert_eq!(text(&mut app), "Half typed");
        // Taking everything back removes the draft.
        write(&mut app, kind, if kind == Kind::Comment { "" } else { "As it was" });
        app.press("escape");
        assert!(!details(&mut app).contains(more));
        assert_eq!(draft(&mut app, kind), None);
        assert_eq!(sent(), []);
    }
}

#[gpui_kit::test]
fn a_draft_that_cannot_be_saved_says_so_and_leaving_asks(cx: &mut TestAppContext) {
    for kind in KINDS {
        let mut app = started(cx);
        block(&app, true);
        write(&mut app, kind, "Half typed");
        let said = wait(&mut app);
        assert!(said.contains(NOT_SAVED) && !said.contains("Draft saved"), "{said}");
        app.press("escape");
        let said = app.shown();
        assert!(said.contains("Discard this draft?") && said.contains(NOT_SAVED), "{said}");
        app.press("escape");
        app.v.simulate_input("!");
        assert_eq!(text(&mut app), "Half typed!");

        for _ in 0..2 {
            assert!(!app.v.simulate_close());
            let said = app.shown();
            assert!(said.contains("Quit without your draft?"), "{said}");
            assert!(!said.contains("Save and quit"));
            app.press("escape");
            assert_eq!(text(&mut app), "Half typed!");
        }
        // The next try can work, and then nothing is asked.
        block(&app, false);
        assert!(!app.v.simulate_close());
        assert!(!app.shown().contains("Quit without your draft?"));
        assert_eq!(draft(&mut app, kind).unwrap().text, "Half typed!");
        assert!(app.v.simulate_close());
    }
}

/// How long the disk is stuck, and how long the app waits for it in these tests.
const LONG: Duration = Duration::from_millis(1200);
const SHORT: Duration = Duration::from_millis(300);

/// The drafts of the account on screen, for an app that gives up on the disk early.
fn hurried(app: &mut App) -> Drafts {
    app.desk(|s, _, _| {
        let shelf = s.trial.edits.shelf.as_mut().unwrap();
        shelf.drafts = shelf.drafts.clone().hurried(SHORT);
        shelf.drafts.clone()
    })
}

#[gpui_kit::test]
fn a_disk_that_never_answers_counts_as_a_failure(cx: &mut TestAppContext) {
    let mut app = started(cx);
    let drafts = hurried(&mut app);
    write(&mut app, Kind::Comment, "Half typed");
    let stuck = drafts.hold(LONG);
    app.press("escape");
    let said = app.shown();
    stuck.join().unwrap();
    assert!(said.contains("Discard this draft?") && said.contains(NOT_SAVED), "{said}");
}

#[gpui_kit::test]
fn a_discard_that_takes_too_long_names_the_file(cx: &mut TestAppContext) {
    let mut app = started(cx);
    let drafts = hurried(&mut app);
    write(&mut app, Kind::Comment, "Hello");
    wait(&mut app);
    let path = file(&app);
    act(&mut app, Action::Discard);
    let stuck = drafts.hold(LONG);
    act(&mut app, Action::Discard);
    let said = app.shown();
    stuck.join().unwrap();
    let left = format!(
        "The draft may still be on this computer, because the disk takes too long to answer. If so, delete the file {}.",
        path.display()
    );
    assert!(said.contains(&left) && !said.contains(NOT_SAVED), "{said}");
    assert!(!is_open(&mut app));
}

#[gpui_kit::test]
fn nothing_is_sent_while_the_disk_is_stuck(cx: &mut TestAppContext) {
    for kind in KINDS {
        let mut app = started(cx);
        let drafts = hurried(&mut app);
        write(&mut app, kind, "Hello");
        let stuck = drafts.hold(LONG);
        app.press("secondary-enter");
        let said = app.shown();
        stuck.join().unwrap();
        assert!(said.contains(&format!("was not sent. {NOT_SAVED}")), "{said}");
        assert_eq!((text(&mut app).as_str(), sent()), ("Hello", vec![]));
        app.press("secondary-enter");
        assert_eq!((is_open(&mut app), sent().len()), (false, 1));
    }
}

#[gpui_kit::test]
fn a_disk_that_gets_stuck_after_a_send_does_not_hide_the_outcome(cx: &mut TestAppContext) {
    for kind in KINDS {
        let mut app = started(cx);
        let drafts = hurried(&mut app);
        reply(move |_| {
            drafts.hold(LONG);
            Ok(())
        });
        write(&mut app, kind, "Hello");
        app.press("secondary-enter");
        let said = app.shown();
        let done = if kind == Kind::Comment { "Comment added" } else { "Saved and verified" };
        let left = format!("{done}. The draft may still be on this computer");
        assert!(said.contains(&left) && !is_open(&mut app), "{said}");
    }
    let mut app = started(cx);
    let drafts = hurried(&mut app);
    fail(move || {
        drafts.hold(LONG);
        TextProblem::Refused
    });
    write(&mut app, Kind::Comment, "Hello");
    app.press("secondary-enter");
    let said = app.shown();
    assert!(said.contains("Jira refused this comment.") && said.contains(OUTDATED), "{said}");
    assert!(!said.contains("Draft saved"), "{said}");
}

/// Refuses a comment whose note then stays on the disk, and types a newer text.
fn refused_with_note(cx: &mut TestAppContext) -> App {
    let mut app = started(cx);
    write(&mut app, Kind::Comment, "Hello");
    wait(&mut app);
    let folder = file(&app).parent().unwrap().to_owned();
    let allow = |folder: &PathBuf, mode| {
        std::fs::set_permissions(folder, PermissionsExt::from_mode(mode)).unwrap()
    };
    let there = folder.clone();
    fail(move || {
        allow(&there, 0o500);
        TextProblem::Refused
    });
    app.press("secondary-enter");
    let said = app.shown();
    allow(&folder, 0o700);
    assert!(said.contains(NOT_SAVED) && !said.contains("Draft saved"), "{said}");
    sent();
    write(&mut app, Kind::Comment, "Newer");
    let said = wait(&mut app);
    assert!(said.contains(SENT) && !said.contains("Draft saved"), "{said}");
    app.press("secondary-enter");
    let said = app.shown();
    assert!(said.contains("This comment may have been added already."), "{said}");
    assert!(said.contains(SENT) && said.contains("\"Check\""), "{said}");
    assert!(!said.contains("Draft saved"), "{said}");
    assert_eq!(sent(), []);
    app
}

#[gpui_kit::test]
fn a_text_newer_than_the_one_that_was_sent_is_not_lost(cx: &mut TestAppContext) {
    let mut app = refused_with_note(cx);
    app.press("escape");
    let said = app.shown();
    assert!(said.contains("and your latest text is lost."), "{said}");
    app.press("escape");
    check(|| Err(TextProblem::Unchecked(DENIED)));
    act(&mut app, Action::Check);
    let said = app.shown();
    assert!(said.contains(SENT) && !said.contains("Draft saved"), "{said}");
    check(|| Ok(Arrival::NotAdded));
    act(&mut app, Action::Check);
    assert!(app.shown().contains("Comment was not added. You can retry."));
    assert!(app.shown().contains("Draft saved"));
    assert_eq!((text(&mut app).as_str()), "Newer");
    assert_eq!(draft(&mut app, Kind::Comment).unwrap().text, "Newer");

    let mut app = refused_with_note(cx);
    check(|| Ok(Arrival::Added(String::new())));
    act(&mut app, Action::Check);
    let said = app.shown();
    assert!(said.contains("Your comment was added as it was before your last changes."), "{said}");
    assert_eq!(issue(&mut app).comments.last().unwrap(), "Offline alpha\nHello");
    assert_eq!(text(&mut app), "Newer");
    let kept = draft(&mut app, Kind::Comment).unwrap();
    assert_eq!((kept.text.as_str(), kept.sent), ("Newer", false));
    sent();
    reply(|_| Ok(()));
    app.press("secondary-enter");
    assert_eq!(sent(), [("Newer".into(), false)]);

    // The old draft can't be removed, and the newer text would go to the same file.
    let mut app = refused_with_note(cx);
    let folder = file(&app).parent().unwrap().to_owned();
    let there = folder.clone();
    check(move || {
        std::fs::set_permissions(&there, PermissionsExt::from_mode(0o500)).unwrap();
        Ok(Arrival::Added(String::new()))
    });
    act(&mut app, Action::Check);
    let said = app.shown();
    std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o700)).unwrap();
    assert!(said.contains(NOT_SAVED) && !said.contains("elete the file"), "{said}");
    assert_eq!(text(&mut app), "Newer");
}

#[gpui_kit::test]
fn another_comment_since_leaves_the_outcome_open(cx: &mut TestAppContext) {
    let mut app = started(cx);
    fail(|| TextProblem::Unknown);
    write(&mut app, Kind::Comment, "Hello");
    app.press("secondary-enter");
    check(|| Ok(Arrival::Another));
    app.press("enter");
    let said = app.shown();
    let told = "This comment may have been added already. You added another comment since, and Canopy can't tell whether it's this one. Look at the issue in Jira.";
    assert!(said.contains(told) && said.contains("Open in Jira"), "{said}");
    assert!(said.contains("can’t be changed now"), "{said}");
    assert!(draft(&mut app, Kind::Comment).unwrap().sent);
    app.press("shift-tab");
    let locked = app.desk(|s, _, _| s.sheet_mut().unwrap().locked.clone().unwrap());
    app.v.update(|w, cx| locked.update(cx, |locked, cx| locked.focus(w, cx)));
    app.press("secondary-a secondary-c");
    let copied = app.v.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("Hello"));
    sent();
    act(&mut app, Action::Save);
    assert_eq!(sent(), []);
    act(&mut app, Action::Discard);
    act(&mut app, Action::Discard);
    assert_eq!((is_open(&mut app), draft(&mut app, Kind::Comment)), (false, None));
}

#[gpui_kit::test]
fn a_comment_whose_draft_stays_is_shown_once(cx: &mut TestAppContext) {
    let mut app = started(cx);
    write(&mut app, Kind::Comment, "Hello");
    wait(&mut app);
    let folder = file(&app).parent().unwrap().to_owned();
    let allow = |folder: &PathBuf, mode| {
        std::fs::set_permissions(folder, PermissionsExt::from_mode(mode)).unwrap()
    };
    let there = folder.clone();
    reply(move |_| {
        allow(&there, 0o500);
        Ok(())
    });
    app.press("secondary-enter");
    let said = app.shown();
    assert!(said.contains("Comment added. The draft was not removed"), "{said}");
    let shown = ["Sam: First", "Offline alpha\nHello"];
    assert_eq!(issue(&mut app).comments, shown);

    check(|| Ok(Arrival::Added(String::new())));
    act(&mut app, COMMENT);
    act(&mut app, Action::Check);
    let said = app.shown();
    assert!(said.contains("Comment added. The draft was not removed"), "{said}");
    assert_eq!(issue(&mut app).comments, shown);
    allow(&folder, 0o700);
    // The tree has the time of a comment, once it was read again.
    let read = "Offline alpha · 2026-12-23T10:00:00.000+0000\nHello";
    app.desk(|s, _, _| {
        let identity = s.page.issue(s.page.selected).identity;
        let changed = s.page.with_issue(&identity, |i| i.comments = vec![read.into()]);
        s.page = changed.unwrap();
    });
    act(&mut app, COMMENT);
    act(&mut app, Action::Check);
    assert_eq!(issue(&mut app).comments, [read]);
    assert_eq!(draft(&mut app, Kind::Comment), None);
    // The same words again are another comment.
    reply(|_| Ok(()));
    write(&mut app, Kind::Comment, "Hello");
    app.press("secondary-enter");
    assert_eq!(issue(&mut app).comments.len(), 2);
}

#[gpui_kit::test]
fn every_way_out_keeps_what_was_just_typed(cx: &mut TestAppContext) {
    let ways: [fn(&mut App); 4] = [
        |app| assert!(!app.v.simulate_close()),
        |app| app.terminate(),
        // The window goes away without a question.
        |app| app.v.update(|w, _| w.remove_window()),
        // The same during a save.
        |app| {
            app.desk(|s, w, cx| {
                s.flush_draft(w, cx);
                w.remove_window();
            })
        },
    ];
    for (n, leave) in ways.into_iter().enumerate() {
        for kind in KINDS {
            let mut app = started(cx);
            write(&mut app, kind, "Just typed");
            leave(&mut app);
            if n < 2 {
                let said = app.shown();
                assert!(!said.contains("Quit without") && !said.contains("Save changes"));
            }
            let profile = app.profile.clone();
            let App { home: _home, view, .. } = app;
            drop(view);
            cx.update(|_| {});
            let folder = profile.drafts().read_dir().unwrap().next().unwrap().unwrap().path();
            let files = folder.read_dir().unwrap().map(|file| file.unwrap().path());
            let kept = files.map(|file| std::fs::read_to_string(file).unwrap());
            assert!(kept.collect::<String>().contains("Just typed"), "{n} {kind:?}");
            assert_eq!(sent(), []);
        }
    }
}

#[gpui_kit::test]
fn a_running_save_holds_up_everything(cx: &mut TestAppContext) {
    for kind in KINDS {
        let mut app = started(cx);
        write(&mut app, kind, "Hello");
        app.desk(|s, w, cx| {
            for _ in 0..3 {
                s.edit_action(Action::Save, w, cx);
            }
            s.edit_action(Action::Cancel, w, cx);
            s.edit_action(Action::Discard, w, cx);
            assert!(s.saving() && s.holds_tree());
        });
        let said = app.drawn();
        assert!(said.contains("Saving or checking…") && said.contains("can’t be changed now"));
        assert!(!app.v.simulate_close());
        assert!(app.drawn().contains("Canopy Pilot will quit when this is done."));
        app.shown();
        assert_eq!(sent(), [("Hello".into(), false)]);
        // A failure brings the person back to the text.
        let mut app = started(cx);
        write(&mut app, kind, "Hello");
        fail(|| TextProblem::Refused);
        app.desk(|s, w, cx| s.edit_action(Action::Save, w, cx));
        assert!(!app.v.simulate_close());
        let said = app.shown();
        assert!(said.contains("Jira refused this"), "{said}");
        assert_eq!(text(&mut app), "Hello");
        // It has been seen now, and the draft is safe.
        app.v.simulate_close();
        assert!(!app.shown().contains("Jira refused this"));
    }
}

#[gpui_kit::test]
fn each_refusal_says_what_to_do_and_keeps_the_draft(cx: &mut TestAppContext) {
    type Case = (fn() -> TextProblem, &'static str, &'static str, Option<&'static str>);
    let cases: [Case; 6] = [
        (
            || TextProblem::Invalid,
            "Write something first. If you did, the text has characters that can’t be sent.",
            "The text has characters that can’t be sent.",
            None,
        ),
        (
            || TextProblem::Denied,
            "Edit access unavailable. Close this and reconnect. Your draft stays.",
            "Edit access unavailable. Close this and reconnect. Your draft stays.",
            None,
        ),
        (
            || TextProblem::Unavailable,
            "Jira doesn’t offer this for the issue now.",
            "Jira doesn’t offer this for the issue now.",
            None,
        ),
        (
            || TextProblem::Refused,
            "Jira refused this comment. Look at the issue in Jira.",
            "Jira refused this description. Look at the issue in Jira.",
            None,
        ),
        (
            || TextProblem::Held(OFFLINE),
            "Comment was not sent. Provider unavailable.",
            "Description was not sent. Provider unavailable.",
            Some("Retry"),
        ),
        (
            || TextProblem::Retry,
            "Comment was not added. You can retry.",
            "Change was not saved. You can retry.",
            Some("Retry"),
        ),
    ];
    for (problem, comment, description, button) in cases {
        for (kind, message) in [(Kind::Comment, comment), (Kind::Description, description)] {
            let mut app = started(cx);
            fail(problem);
            write(&mut app, kind, "Hello");
            app.press("secondary-enter");
            let said = app.shown();
            assert!(said.contains(message), "{message} {said}");
            let own = if kind == Kind::Comment { "Add comment" } else { "Save" };
            assert!(said.contains(&format!("\"{}\"", button.unwrap_or(own))), "{message}");
            assert!(said.contains("Open in Jira"));
            assert_eq!(sent().len(), 1);
            assert_eq!(draft(&mut app, kind).unwrap().text, "Hello");
            // It is sent again only when the person asks for that.
            app.pass(70);
            assert_eq!(sent(), []);
            reply(|_| Ok(()));
            app.press("secondary-enter");
            assert!(!is_open(&mut app));
            assert_eq!(sent().len(), 1);
        }
    }
}

#[gpui_kit::test]
fn a_comment_of_unknown_fate_is_only_checked_even_after_a_restart(cx: &mut TestAppContext) {
    let unsure = "This comment may have been added already. Check before you add it again.";
    let mut app = started(cx);
    fail(|| TextProblem::Unknown);
    write(&mut app, Kind::Comment, "Hello");
    app.press("secondary-enter");
    assert!(app.shown().contains(unsure));
    assert_eq!(sent(), [("Hello".into(), false)]);
    // The draft is safe, so quitting doesn't ask.
    let mut app = prepare(app.started_again(cx));
    let said = act(&mut app, COMMENT);
    assert!(said.contains(unsure) && said.contains("can’t be changed now"), "{said}");
    app.v.simulate_input("x");
    for action in [Action::Save, Action::Overwrite, Action::Keep] {
        act(&mut app, action);
    }
    assert_eq!((text(&mut app).as_str(), sent().len()), ("Hello", 0));

    check(|| Err(TextProblem::Unchecked(DENIED)));
    app.press("enter");
    let said = app.shown();
    let reason = format!(
        "This comment may have been added already, and Canopy can't check it right now. {DENIED} Try Check again later, or look at the issue in Jira."
    );
    assert!(said.contains(&reason), "{said}");
    app.press("escape");
    assert!(act(&mut app, COMMENT).contains(unsure));

    check(|| Ok(Arrival::NotAdded));
    app.press("enter");
    assert!(app.shown().contains("Comment was not added. You can retry."));
    assert_eq!(sent().len(), 2);
    app.v.simulate_input("!");
    reply(|_| Ok(()));
    app.press("secondary-enter");
    assert!(app.shown().contains("Comment added"));
    assert_eq!(sent(), [("Hello!".into(), false)]);

    fail(|| TextProblem::Unknown);
    write(&mut app, Kind::Comment, "Again");
    app.press("secondary-enter");
    sent();
    check(|| Ok(Arrival::Added(String::new())));
    app.press("enter");
    assert!(app.shown().contains("Comment added") && !is_open(&mut app));
    assert_eq!(issue(&mut app).comments.last().unwrap(), "Offline alpha\nAgain");
    assert_eq!(draft(&mut app, Kind::Comment), None);
}

#[gpui_kit::test]
fn a_description_of_unknown_fate_is_only_checked(cx: &mut TestAppContext) {
    let mut app = started(cx);
    fail(|| TextProblem::Unknown);
    write(&mut app, Kind::Description, "New");
    app.press("secondary-enter");
    assert!(app.shown().contains("Save unconfirmed. Check before retrying."));
    app.press("escape");
    let said = act(&mut app, DESCRIBE);
    assert!(said.contains("Save unconfirmed. Check before retrying."), "{said}");
    sent();
    act(&mut app, Action::Save);
    assert_eq!(sent(), []);
    check(|| Err(TextProblem::Unchecked(DENIED)));
    app.press("enter");
    let said = app.shown();
    assert!(said.contains(&format!("Canopy can't check it right now. {DENIED}")), "{said}");
    check(|| Ok(Arrival::Added(String::new())));
    app.press("enter");
    assert!(app.shown().contains("Saved and verified"));
    assert_eq!(body(&issue(&mut app)), "New");
    assert_eq!(draft(&mut app, Kind::Description), None);
    write(&mut app, Kind::Description, "Later");
    app.press("escape");
    assert!(!act(&mut app, DESCRIBE).contains("Save unconfirmed"));

    // Discarding the draft settles it too.
    fail(|| TextProblem::Unknown);
    write(&mut app, Kind::Description, "Newer");
    app.press("secondary-enter");
    act(&mut app, Action::Discard);
    app.press("enter");
    assert!(!is_open(&mut app));
    write(&mut app, Kind::Description, "Newest");
    app.press("escape");
    assert!(!act(&mut app, DESCRIBE).contains("Save unconfirmed"));
}

#[gpui_kit::test]
fn a_description_that_changed_is_replaced_only_as_it_was_seen(cx: &mut TestAppContext) {
    let mut app = started(cx);
    DESCRIBED.set(Box::new(|base, text, _| match base {
        "Theirs" => Ok(text.into()),
        _ => Err(TextProblem::Conflict("Theirs".into())),
    }));
    write(&mut app, Kind::Description, "Mine");
    app.press("secondary-enter");
    let said = app.shown();
    assert!(said.contains("Now in Jira") && said.contains("Theirs"), "{said}");
    assert_eq!(body(&issue(&mut app)), "Theirs");
    app.small();
    assert!(app.shown().contains("Use my draft anyway"));
    sent();
    act(&mut app, Action::Overwrite);
    assert!(app.shown().contains("Saved and verified"));
    assert_eq!(sent(), [("Mine".into(), false)]);
    assert_eq!(body(&issue(&mut app)), "Mine");
}

#[gpui_kit::test]
fn an_unusable_draft_is_left_alone_until_it_is_discarded(cx: &mut TestAppContext) {
    for (contents, newer) in [("{", false), (r#"{"version": 99}"#, true)] {
        for kind in KINDS {
            let mut app = started(cx);
            write(&mut app, kind, "Hello");
            app.press("escape");
            let file = file(&app);
            std::fs::write(&file, contents).unwrap();
            let said = act(&mut app, Action::Write(kind));
            if newer {
                assert!(said.contains(drafts::NEWER), "{said}");
            } else {
                assert!(said.contains("Canopy can't read the draft saved for this issue"));
            }
            assert_eq!(said.contains("\"Discard draft\""), !newer);
            app.press("enter");
            act(&mut app, Action::Discard);
            if newer {
                app.press("escape");
                assert!(!is_open(&mut app));
                assert_eq!(std::fs::read_to_string(&file).unwrap(), contents);
                continue;
            }
            assert!(app.shown().contains("The file with the draft will be deleted."));
            assert!(file.exists());
            app.press("enter");
            assert!(!is_open(&mut app) && !file.exists());
            write(&mut app, kind, "Hello again");
            app.press("secondary-enter");
            assert!(!is_open(&mut app));
        }
    }
}

#[gpui_kit::test]
fn a_draft_that_cannot_be_deleted_says_so(cx: &mut TestAppContext) {
    let mut app = started(cx);
    write(&mut app, Kind::Comment, "Hello");
    wait(&mut app);
    block(&app, true);
    act(&mut app, Action::Discard);
    app.press("enter");
    let said = app.shown();
    block(&app, false);
    assert!(said.contains("The draft was not removed from this computer."), "{said}");
    assert!(!is_open(&mut app));
}

#[gpui_kit::test]
fn offline_a_person_can_write_but_not_send(cx: &mut TestAppContext) {
    let states: [(fn(&mut App), fn(&mut App), &str); 3] = [
        (|_| ONLINE.set(false), |_| ONLINE.set(true), "You're offline."),
        (
            |app| app.limit().refused(clock(), Some(Duration::from_secs(300))),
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
        let mut app = started(cx);
        start(&mut app);
        app.pass(1);
        DESCRIPTION.set(|| panic!("asked while that can't work"));
        let said = act(&mut app, DESCRIBE);
        assert!(said.contains("and that needs a connection."), "{said}");
        assert!(said.contains(reason), "{said}");
        app.press("enter");
        app.press("escape");

        write(&mut app, Kind::Comment, "Hello");
        app.press("secondary-enter");
        let said = app.shown();
        assert!(said.contains(&format!("Comment was not sent. {reason}")), "{said}");
        assert_eq!(draft(&mut app, Kind::Comment), None);
        wait(&mut app);
        assert_eq!(draft(&mut app, Kind::Comment).unwrap().text, "Hello");
        assert_eq!(sent(), []);
        end(&mut app);
        app.pass(1);
        // The card is still open, and the tree behind it is up to date again.
        app.press("secondary-enter");
        assert!(app.shown().contains("Comment added"), "{reason}");
        assert_eq!(sent().len(), 1);
        DESCRIPTION.set(|| Ok(Some("As it was".into())));
        act(&mut app, DESCRIBE);
        assert_eq!(text(&mut app), "As it was");
    }
}

#[gpui_kit::test]
fn an_unknown_comment_waits_for_a_connection(cx: &mut TestAppContext) {
    let mut app = started(cx);
    fail(|| TextProblem::Unknown);
    write(&mut app, Kind::Comment, "Hello");
    app.press("secondary-enter");
    sent();
    ONLINE.set(false);
    app.pass(1);
    app.press("enter");
    let said = app.shown();
    assert!(said.contains("Canopy can't check it right now. You're offline."), "{said}");
    assert_eq!(sent(), []);
}

#[gpui_kit::test]
fn a_description_is_read_when_it_is_edited(cx: &mut TestAppContext) {
    let mut app = started(cx);
    // The tree has a readable form of it. What is edited is the text itself.
    DESCRIPTION.set(|| Ok(Some("**As it was**".into())));
    app.desk(|s, w, cx| s.edit_action(DESCRIBE, w, cx));
    assert!(app.drawn().contains("Loading…"));
    app.shown();
    assert_eq!(text(&mut app), "**As it was**");
    app.press("escape");

    DESCRIPTION.set(|| Ok(None));
    let said = act(&mut app, DESCRIBE);
    assert!(said.contains("formatting that Canopy can't keep. Edit it in Jira."));
    assert!(said.contains("Open in Jira"));
    app.press("escape");

    DESCRIPTION.set(|| Err(OFFLINE));
    assert!(act(&mut app, DESCRIBE).contains(OFFLINE));
    DESCRIPTION.set(|| Ok(Some(String::new())));
    app.press("enter");
    assert_eq!(text(&mut app), "");
}

#[gpui_kit::test]
fn a_late_description_is_dropped(cx: &mut TestAppContext) {
    let mut app = started(cx);
    app.desk(|s, w, cx| {
        s.edit_action(DESCRIBE, w, cx);
        s.edit_action(Action::Cancel, w, cx);
        s.edit_action(COMMENT, w, cx);
    });
    app.shown();
    assert_eq!(text(&mut app), "");
    assert!(app.desk(|s, _, _| s.writing().unwrap().kind == Kind::Comment));
}

#[gpui_kit::test]
fn the_tree_is_read_while_a_person_writes(cx: &mut TestAppContext) {
    let mut app = started(cx);
    write(&mut app, Kind::Comment, "Hello");
    assert_eq!(app.reads(60)[0].1, "TEAM-10");
    assert_eq!(text(&mut app), "Hello");
    // The issue may be gone by then. Its draft is not.
    ANSWER.set(Box::new(|_, _, rows| {
        rows.truncate(1);
        Ok(())
    }));
    app.pass(70);
    assert_eq!(text(&mut app), "Hello");
    app.press("secondary-enter");
    let said = app.shown();
    assert!(said.contains("Comment was not sent. The issue isn’t selected"), "{said}");
    assert_eq!(sent(), []);
    app.press("escape");
    assert!(!is_open(&mut app));
}

#[gpui_kit::test]
fn a_draft_changed_elsewhere_is_not_sent_twice(cx: &mut TestAppContext) {
    let mut app = started(cx);
    write(&mut app, Kind::Comment, "Hello");
    wait(&mut app);
    // The other window of this profile sent it.
    let selected = issue(&mut app);
    let drafts = Drafts::new(&app.profile);
    let permit = drafts.permit(&account("alpha")).unwrap();
    let mark = drafts::Mark { time: 1, seen: vec![] };
    drafts.begin(&permit, &selected, "Hello", &mark, Turn::next()).unwrap();
    app.press("secondary-enter");
    let said = app.shown();
    assert!(said.contains("This comment may have been added already."), "{said}");
    assert_eq!(sent(), []);
}

#[gpui_kit::test]
fn a_comment_that_the_tree_cannot_hold_is_read(cx: &mut TestAppContext) {
    for kind in KINDS {
        let mut app = started(cx);
        write(&mut app, kind, "Hello");
        app.desk(|s, _, _| {
            let identity = s.page.issue(s.page.selected).identity;
            let without = s.page.with_issue(&identity, |i| i.body = Description::NotSaved);
            s.page = without.unwrap();
        });
        assert_eq!(app.reads(1), []);
        let answer = ANSWER.replace(Box::new(|_, _, _| Err(OFFLINE)));
        OPENED.take();
        app.press("secondary-enter");
        assert!(!is_open(&mut app));
        assert_eq!(OPENED.take(), ["TEAM-10"]);
        // Until the tree has all of them, one comment alone would look like the only one.
        assert_eq!(issue(&mut app).comments, ["Sam: First"]);
        assert!(matches!(issue(&mut app).body, Description::NotSaved));
        ANSWER.set(answer);
        app.pass(30);
        assert!(!matches!(issue(&mut app).body, Description::NotSaved));
    }
}

#[gpui_kit::test]
fn leaving_does_not_wait_for_a_stopped_disk_twice(cx: &mut TestAppContext) {
    let mut app = started(cx);
    block(&app, true);
    write(&mut app, Kind::Comment, "Half typed");
    app.terminate();
    app.shown();
    let approved = app.v.simulate_close();
    block(&app, false);
    assert!(approved);
}

#[gpui_kit::test]
fn a_draft_that_outlives_its_text_is_named(cx: &mut TestAppContext) {
    let mut app = started(cx);
    write(&mut app, Kind::Description, "New");
    wait(&mut app);
    let folder = file(&app).parent().unwrap().to_owned();
    let allow = |folder: &PathBuf, mode| {
        std::fs::set_permissions(folder, PermissionsExt::from_mode(mode)).unwrap()
    };
    let there = folder.clone();
    DESCRIBED.set(Box::new(move |_, text, _| {
        allow(&there, 0o500);
        Ok(text.into())
    }));
    app.press("secondary-enter");
    let said = app.shown();
    allow(&folder, 0o700);
    assert!(said.contains("Saved and verified. The draft was not removed"), "{said}");
    assert!(!is_open(&mut app));
}

#[gpui_kit::test]
fn a_comment_that_cannot_be_noted_is_not_sent(cx: &mut TestAppContext) {
    let mut app = started(cx);
    block(&app, true);
    write(&mut app, Kind::Comment, "Hello");
    app.press("secondary-enter");
    let said = app.shown();
    let message = format!("Comment was not sent. {NOT_SAVED}");
    assert!(said.contains(&message), "{said}");
    assert_eq!(said.matches(NOT_SAVED).count(), 1);
    assert_eq!(sent(), []);
    app.press("escape");
    assert!(app.shown().contains("Discard this draft?"));
    block(&app, false);
}

#[gpui_kit::test]
fn typing_on_after_escape_keeps_the_card(cx: &mut TestAppContext) {
    let mut app = started(cx);
    write(&mut app, Kind::Comment, "Hello");
    app.desk(|s, w, cx| {
        s.edit_action(Action::Cancel, w, cx);
        assert!(s.saving());
        let input = s.sheet_mut().unwrap().input.clone();
        input.update(cx, |input, cx| input.insert("!", w, cx));
    });
    app.shown();
    assert!(is_open(&mut app));
    app.press("escape");
    assert!(draft(&mut app, Kind::Comment).unwrap().text.contains('!'));
}

#[gpui_kit::test]
fn a_draft_is_discarded_once(cx: &mut TestAppContext) {
    let mut app = started(cx);
    write(&mut app, Kind::Comment, "Hello");
    wait(&mut app);
    app.desk(|s, w, cx| {
        s.edit_action(Action::Check, w, cx);
        s.edit_action(Action::Discard, w, cx);
        s.edit_action(Action::Discard, w, cx);
        assert!(s.saving());
        for action in [Action::Cancel, Action::Discard, Action::Save, Action::Check] {
            s.edit_action(action, w, cx);
        }
        assert!(s.editor.is_some());
    });
    assert!(app.drawn().contains("Discarding…"));
    app.shown();
    assert!(!is_open(&mut app));
    assert_eq!((draft(&mut app, Kind::Comment), sent()), (None, vec![]));
}

#[gpui_kit::test]
fn a_github_text_is_shown_as_the_tree_reads_it(cx: &mut TestAppContext) {
    use crate::{accounts::Edits, pilot::Session, profile::tests::Home};
    use gpui_kit::{VisualTestContext, base, px, size};
    cx.update(gpui_kit::init);
    let home = Home::new();
    let drafts = Drafts::new(&home.default());
    let mut desk = None;
    let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
        let session = Session::new(|| panic!("unexpected provider request"));
        let view = cx.new(|cx| Desk::pilot(w, cx, (session, Provider::Github, Page::new(419))));
        desk = Some(view.clone());
        base::Root::new(view, w, cx)
    });
    let mut v = VisualTestContext::from_window(window.into(), cx);
    let text = "## Plan\n\n**Now** <!-- hidden -->";
    let shown = crate::live::readable_markdown(text);
    assert_ne!(shown, text);
    v.update(|_, cx| {
        desk.unwrap().update(cx, |s, cx| {
            s.allow_live_edits(account("alpha"), Edits::LIVE, drafts, cx);
            let identity = s.page.issue(419).identity;
            s.show_description(&identity, text, cx);
            s.show_comment(&identity, text, false, cx);
            let issue = s.page.issue(419);
            assert_eq!(body(&issue), shown);
            let comment = crate::live::readable_markdown(&format!("@Offline alpha: {text}"));
            assert_eq!(issue.comments.last(), Some(&comment));
        })
    });
}
