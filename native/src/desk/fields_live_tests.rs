//! Changing fields in a saved account.

use super::*;
use crate::{
    accounts::DENIED,
    account_window::harness::{ANSWER, ASKED, App, LIST, ONLINE, SAVED, SENT, account, clock},
    fields::{Priority, Status, Transition},
    model::SortBy,
};
use gpui_kit::TestAppContext;
use serde_json::json;
use std::prelude::v1::test;

fn person(name: &str) -> Person {
    Person { id: format!("id-{name}"), name: name.into() }
}

fn status(name: &str) -> Current {
    Current::Status(Status { id: name.into(), name: name.into(), done: name == "Done" })
}

fn priority(id: &str) -> Current {
    let name = if id == "1" { "Highest" } else { "Low" };
    Current::Priority(Some(Priority { id: id.into(), name: name.into() }))
}

fn labels(names: &[&str]) -> Current {
    Current::Labels(names.iter().map(|name| (*name).into()).collect())
}

/// What the provider offers when the tree is up to date, two people at a time.
fn offers(field: Facet, query: &str, start: u32) -> Choices {
    let choice = |id: &str, name: &str| Offered {
        id: id.into(),
        name: name.into(),
        done: None,
        transition: None,
    };
    let step = |name: &str| Offered {
        done: Some(name == "Done"),
        transition: Some(Transition {
            id: format!("to {name}"),
            name: name.into(),
            needs_fields: false,
        }),
        ..choice(name, name)
    };
    let (current, choices) = match field {
        Facet::Status => (status("Active"), vec![step("Waiting"), step("Done")]),
        Facet::Priority => {
            (Current::Priority(None), vec![choice("1", "Highest"), choice("4", "Low")])
        }
        Facet::Assignee => {
            let people = ["Ada", "Jo", "Sam", "Zoe"];
            let people = people.map(|name| choice(&format!("id-{name}"), name));
            (Current::Assignees(vec![person("Sam")]), people.into())
        }
        Facet::Label => (labels(&["backend"]), vec![choice("docs", "docs"), choice("ui", "ui")]),
    };
    if field != Facet::Assignee {
        return Choices { current, choices, next: None };
    }
    let found = choices.into_iter().filter(|c| c.name.to_lowercase().contains(query));
    let found: Vec<_> = found.skip(start as usize).collect();
    let next = (found.len() > 2).then_some(start + 2);
    Choices { current, choices: found.into_iter().take(2).collect(), next }
}

fn list(answer: impl Fn(Facet, &str, u32) -> Result<Choices, &'static str> + 'static) {
    LIST.set(Box::new(move |_, field, query, start| answer(field, query, start)));
}

/// The list as it is once the provider has something else.
fn list_with(current: Current) {
    list(move |field, query, start| {
        Ok(Choices { current: current.clone(), ..offers(field, query, start) })
    });
}

fn reply(answer: impl Fn(&Change) -> Result<Current, FieldProblem> + 'static) {
    SAVED.set(Box::new(answer));
}

fn fail(problem: impl Fn() -> FieldProblem + 'static) {
    reply(move |_| Err(problem()));
}

/// What the issue has once a change arrived.
fn after(change: &Change) -> Current {
    match change {
        Change::Status { value, .. } => status(value),
        Change::Priority { value, .. } => priority(value),
        Change::Assignee { value, .. } => Current::Assignees(value.iter().cloned().collect()),
        Change::Labels { value, .. } => Current::Labels(value.clone()),
    }
}

/// `TEAM-11` is in the trees of both `TEAM-10`, which is on screen, and `TEAM-20`.
fn started(cx: &mut TestAppContext) -> App {
    let mut app = App::new(cx);
    ANSWER.set(Box::new(|_, root, rows| {
        if root == "TEAM-20" {
            (rows[1]["id"], rows[1]["key"]) = (json!("11"), json!("TEAM-11"));
            rows[2]["parent"] = json!("TEAM-11");
        }
        for row in rows {
            (row["statusId"], row["whoId"]) = (json!("Active"), json!("id-Sam"));
            row["labels"] = json!(["backend"]);
        }
        Ok(())
    }));
    list(|field, query, start| Ok(offers(field, query, start)));
    reply(|change| Ok(after(change)));
    app.open_tabs();
    app.press("r home down");
    app.desk(|s, _, _| {
        assert_eq!(s.page.issue(s.page.selected).key, "TEAM-11");
        s.trial.edits.enabled = true;
    });
    ASKED.take();
    SENT.take();
    app
}

fn act(app: &mut App, action: Action) -> String {
    app.desk(|s, w, cx| s.edit_action(action, w, cx));
    app.shown()
}

fn change(app: &mut App, field: Facet) -> String {
    act(app, Action::Pick(Ask::Change(field)))
}

fn choose(app: &mut App, mark: &str) -> String {
    app.desk(|s, w, cx| s.choose_item(mark, w, cx));
    app.shown()
}

fn find(app: &mut App, query: &str) {
    app.desk(|s, w, cx| s.find_choice(query.into(), w, cx));
}

/// `TEAM-11` in any tree.
fn known(page: &Page) -> Issue {
    let (issues, ..) = page.contents();
    issues.into_iter().find(|issue| issue.key == "TEAM-11").unwrap().clone()
}

/// Lets the window work until something was asked or sent.
fn until(app: &mut App, done: impl Fn() -> bool) {
    while !done() {
        assert!(app.v.executor().tick());
    }
}

fn issue(app: &mut App) -> Issue {
    app.desk(|s, _, _| s.page.issue(s.page.selected))
}

/// A row to choose for each field, and what is sent then.
fn cases() -> [(Facet, &'static str, Change, &'static str); 4] {
    [
        (
            Facet::Status,
            "Waiting/to Waiting",
            Change::Status {
                original: "Active".into(),
                value: "Waiting".into(),
                transition: Some("to Waiting".into()),
            },
            "Waiting",
        ),
        (
            Facet::Priority,
            "1",
            Change::Priority { original: None, value: "1".into() },
            "Highest",
        ),
        (
            Facet::Assignee,
            "id-Ada",
            Change::Assignee { original: Some("id-Sam".into()), value: Some(person("Ada")) },
            "Ada",
        ),
        (
            Facet::Label,
            "docs",
            Change::Labels {
                original: vec!["backend".into()],
                value: vec!["backend".into(), "docs".into()],
            },
            "backend, docs",
        ),
    ]
}

/// Opens the list, chooses the row and saves it.
fn save(app: &mut App, field: Facet, mark: &str) -> String {
    change(app, field);
    let said = choose(app, mark);
    if field == Facet::Label { act(app, Action::Save) } else { said }
}

#[gpui_kit::test]
fn a_saved_field_shows_wherever_the_issue_does(cx: &mut TestAppContext) {
    for (field, mark, sent, words) in cases() {
        let mut app = started(cx);
        // Back and Forward keep trees of their own, and so does the other tab.
        app.press("secondary-2 secondary-1 up down");
        let said = save(&mut app, field, mark);
        assert!(said.contains("Saved and verified"), "{field:?} {said}");
        assert_eq!(SENT.take(), [(sent, false)]);
        app.desk(|s, _, _| {
            assert!(!s.editing());
            let views = s.history.iter().chain(&s.forward).chain(s.saved.values());
            let pages: Vec<_> = views.map(|view| &view.page).chain([&s.page]).collect();
            assert!(pages.len() > 2);
            for page in pages {
                assert_eq!(shown(&known(page), field), words, "{field:?}");
            }
        });
        for root in ["TEAM-10", "TEAM-20"] {
            assert_eq!(shown(&known(&app.tree_on_disk(root)), field), words, "{root} {field:?}");
        }
    }
}

#[gpui_kit::test]
fn what_the_issue_has_already_is_not_sent(cx: &mut TestAppContext) {
    let mut app = started(cx);
    list(|_, _, _| {
        let all = offers(Facet::Assignee, "", 0).choices;
        let rest = offers(Facet::Assignee, "", 2).choices;
        let choices = all.into_iter().chain(rest).collect();
        Ok(Choices { choices, next: None, ..offers(Facet::Assignee, "", 0) })
    });
    change(&mut app, Facet::Assignee);
    assert_eq!(app.desk(|s, _, _| s.pick().unwrap().items().len()), 5);
    choose(&mut app, "id-Sam");
    assert!(!app.desk(|s, _, _| s.editing()));
    assert_eq!(SENT.take(), []);
}

#[gpui_kit::test]
fn a_change_starts_from_what_the_list_said(cx: &mut TestAppContext) {
    let news = "Changed since this tree was read. The tree shows: ";
    let theirs = [
        status("Review"),
        priority("4"),
        Current::Assignees(vec![person("Zoe")]),
        labels(&["ops"]),
    ];
    for ((field, mark, _, _), theirs) in cases().into_iter().zip(theirs) {
        let mut app = started(cx);
        let before = shown(&issue(&mut app), field);
        assert!(!change(&mut app, field).contains(news), "{field:?}");
        act(&mut app, Action::Cancel);

        let words = theirs.words();
        list_with(theirs.clone());
        let said = change(&mut app, field);
        assert!(said.contains(&format!("{news}{before}")), "{field:?} {said}");
        assert!(said.contains(&format!("Now: {words}")));
        // Closing it changes nothing, but the tree shows what is known by now.
        act(&mut app, Action::Cancel);
        assert_eq!(shown(&issue(&mut app), field), words);
        assert_eq!(shown(&known(&app.tree_on_disk("TEAM-20")), field), words);
        assert_eq!(SENT.take(), []);

        save(&mut app, field, mark);
        let sent = SENT.take();
        let [(sent, false)] = &sent[..] else { panic!("{sent:?}") };
        let original = match (sent, theirs) {
            (Change::Status { original, .. }, Current::Status(now)) => *original == now.id,
            (Change::Priority { original, .. }, Current::Priority(now)) => {
                *original == now.map(|now| now.id)
            }
            (Change::Assignee { original, .. }, Current::Assignees(now)) => {
                *original == now.first().map(|now| now.id.clone())
            }
            (Change::Labels { original, value }, Current::Labels(now)) => {
                *original == now && *value == ["ops", "docs"]
            }
            _ => false,
        };
        assert!(original, "{sent:?}");
    }
}

#[gpui_kit::test]
fn a_list_says_that_it_is_loading_and_what_went_wrong(cx: &mut TestAppContext) {
    let mut app = started(cx);
    app.desk(|s, w, cx| {
        let ask = Action::Pick(Ask::Change(Facet::Status));
        s.edit_action(ask, w, cx);
        assert!(s.editing() && !s.saving());
    });
    let said = app.drawn();
    assert!(said.contains("Loading…") && said.contains("Now: Active") && !said.contains("Done"));
    assert!(!app.shown().contains("Loading…"));
    act(&mut app, Action::Cancel);

    let refused = "Jira refused access. Check this account's permissions.";
    list(move |_, _, _| Err(refused));
    let said = change(&mut app, Facet::Status);
    assert!(said.contains(refused) && said.contains("Try again") && !said.contains("Done"));
    list(|field, query, start| Ok(offers(field, query, start)));
    ASKED.take();
    app.press("tab enter");
    assert_eq!(ASKED.take(), [(Facet::Status, String::new(), 0)]);
    let said = app.shown();
    assert!(said.contains("Done, ") || said.contains("\"Done\""), "{said}");
    app.desk(|s, w, cx| {
        let find = s.pick().unwrap().find.clone();
        assert!(find.focus_handle(cx).is_focused(w));
    });
}

#[gpui_kit::test]
fn a_late_list_is_dropped(cx: &mut TestAppContext) {
    let mut app = started(cx);
    let begin = |app: &mut App, field| {
        app.desk(|s, w, cx| s.edit_action(Action::Pick(Ask::Change(field)), w, cx));
        until(app, || ASKED.with_borrow(|asked| !asked.is_empty()));
        assert_eq!(ASKED.take().len(), 1);
    };
    list_with(status("Review"));
    begin(&mut app, Facet::Status);
    app.desk(|s, w, cx| s.edit_action(Action::Cancel, w, cx));
    assert!(!app.shown().contains("Review"));
    assert_eq!(issue(&mut app).status, "Active");

    // It doesn't get into the next list either, or into one for another issue.
    begin(&mut app, Facet::Status);
    app.desk(|s, w, cx| {
        s.edit_action(Action::Cancel, w, cx);
        s.do_it(DeskAction::Move(s.page.root), w, cx);
        s.edit_action(Action::Pick(Ask::Change(Facet::Status)), w, cx);
        assert!(s.pick().unwrap().current.is_none());
    });
    list(|_, _, _| Err("Provider unavailable."));
    let said = app.shown();
    assert!(said.contains("TEAM-10") && said.contains("Provider unavailable."), "{said}");
    assert!(!said.contains("Review"));
    act(&mut app, Action::Cancel);

    // Nor back into a tree that was closed.
    list_with(status("Review"));
    ASKED.take();
    begin(&mut app, Facet::Status);
    let tree = app.close_tree();
    app.shown();
    assert!(tree.upgrade().is_none());
    assert_eq!(known(&app.tree_on_disk("TEAM-10")).status, "Active");
}

#[gpui_kit::test]
fn a_search_waits_for_a_pause_and_ignores_overtaken_answers(cx: &mut TestAppContext) {
    let mut app = started(cx);
    let asked = || ASKED.take().into_iter().map(|(_, query, _)| query).collect::<Vec<_>>();
    let wait = |app: &mut App, time| {
        app.v.executor().advance_clock(time);
        app.v.run_until_parked();
    };
    let moment = Duration::from_millis(1);
    change(&mut app, Facet::Assignee);
    assert_eq!(asked(), [""]);
    app.v.simulate_input("j");
    wait(&mut app, PAUSE - moment);
    app.v.simulate_input("o");
    wait(&mut app, PAUSE - moment);
    assert!(asked().is_empty());
    assert!(app.shown().contains("Searching…"));
    wait(&mut app, moment);
    assert_eq!(asked(), ["jo"]);
    let said = app.shown();
    assert!(said.contains("1 result") && said.contains("\"Jo\"") && !said.contains("\"Ada\""));

    // More people are on their way when the person types something else.
    act(&mut app, Action::Cancel);
    change(&mut app, Facet::Assignee);
    asked();
    app.desk(|s, w, cx| s.show_more(w, cx));
    until(&mut app, || ASKED.with_borrow(|asked| !asked.is_empty()));
    find(&mut app, "zoe");
    app.v.run_until_parked();
    let names = |app: &mut App| {
        app.desk(|s, _, _| {
            let choices = &s.pick().unwrap().choices;
            choices.iter().map(|c| c.name.clone()).collect::<Vec<_>>()
        })
    };
    assert_eq!(names(&mut app), ["Ada", "Jo"]);
    wait(&mut app, PAUSE);
    assert_eq!(names(&mut app), ["Zoe"]);
    assert_eq!(asked(), ["", "zoe"]);

    // The provider can find someone by more than the name, and spaces ask for nothing new.
    list(|_, _, _| Ok(offers(Facet::Assignee, "zoe", 0)));
    find(&mut app, "mail");
    wait(&mut app, PAUSE);
    assert!(app.shown().contains("\"Zoe\""));
    asked();
    find(&mut app, "mail");
    wait(&mut app, PAUSE);
    assert!(asked().is_empty());
    list(|field, query, start| Ok(offers(field, query, start)));

    // A list that is complete is searched without asking.
    act(&mut app, Action::Cancel);
    change(&mut app, Facet::Priority);
    asked();
    app.v.simulate_input("hi");
    wait(&mut app, PAUSE * 2);
    assert!(asked().is_empty());
    assert!(app.shown().contains("1 result"));
}

#[gpui_kit::test]
fn more_choices_are_read_when_asked_for(cx: &mut TestAppContext) {
    let mut app = started(cx);
    let said = change(&mut app, Facet::Assignee);
    assert!(said.contains("Show more") && !said.contains("\"Zoe\""), "{said}");
    list(|_, _, _| Err("Provider unavailable."));
    ASKED.take();
    app.press("tab enter");
    let said = app.shown();
    assert!(said.contains("Provider unavailable.") && said.contains("\"Ada\""));
    assert!(!said.contains("Show more"));
    // Someone who is in both parts is there once.
    list(|field, query, start| {
        let mut part = offers(field, query, start);
        part.choices.extend(offers(field, query, 0).choices);
        Ok(part)
    });
    app.press("shift-tab enter");
    let said = app.shown();
    let part = (Facet::Assignee, String::new(), 2);
    assert_eq!(ASKED.take(), [part.clone(), part]);
    for name in ["Ada", "Jo", "Sam, on", "Zoe"] {
        assert!(said.contains(&format!("\"{name}\"")), "{name}");
    }
    assert!(!said.contains("Show more"));
    assert_eq!(app.desk(|s, _, _| s.pick().unwrap().items().len()), 5);
}

#[gpui_kit::test]
fn a_list_from_before_a_change_is_not_waited_for(cx: &mut TestAppContext) {
    let mut app = started(cx);
    change(&mut app, Facet::Assignee);
    ASKED.take();
    fail(|| FieldProblem::Retry);
    find(&mut app, "a");
    assert!(choose(&mut app, "id-Ada").contains("Change was not saved."));
    app.pass(1);
    assert_eq!(ASKED.take(), []);
    // The main answer still comes first after thinking about it.
    app.press("escape");
    app.press("escape");
    SENT.take();
    app.press("enter");
    assert_eq!(SENT.take().len(), 1);
}

#[gpui_kit::test]
fn a_change_is_sent_once(cx: &mut TestAppContext) {
    for (field, mark, sent, words) in cases() {
        let mut app = started(cx);
        change(&mut app, field);
        app.desk(|s, w, cx| {
            s.choose_item(mark, w, cx);
            if field == Facet::Label {
                s.edit_action(Action::Save, w, cx);
            }
            assert!(s.saving() && s.editing(), "{field:?}");
            for action in [Action::Save, Action::Cancel, Action::Discard] {
                s.edit_action(action, w, cx);
            }
            s.choose_item(mark, w, cx);
            s.edit_action(Action::Pick(Ask::Change(Facet::Status)), w, cx);
            // Nothing else happens before the answer.
            let before = s.page.selected;
            s.do_it(DeskAction::Move(s.page.root), w, cx);
            assert_eq!(s.page.selected, before);
            assert!(!s.request_close(w, cx));
        });
        assert!(app.drawn().contains("Saving or checking…"));
        assert!(app.shown().contains("Saved and verified"), "{field:?}");
        assert_eq!(SENT.take(), [(sent, false)]);
        assert_eq!(shown(&issue(&mut app), field), words);
    }
}

#[gpui_kit::test]
fn nothing_is_read_while_a_list_is_open(cx: &mut TestAppContext) {
    let mut app = started(cx);
    change(&mut app, Facet::Label);
    assert_eq!(app.reads(300), []);
    act(&mut app, Action::Cancel);
    assert_eq!(app.reads(60)[0].1, "TEAM-10");
}

// The order in which the save and the read end differs from run to run.
#[gpui_kit::test(iterations = 20)]
fn a_tree_from_before_a_save_is_not_shown(cx: &mut TestAppContext) {
    let mut app = started(cx);
    change(&mut app, Facet::Status);
    act(&mut app, Action::Cancel);
    app.ask();
    app.desk(|s, w, cx| s.edit_action(Action::Pick(Ask::Change(Facet::Status)), w, cx));
    until(&mut app, || ASKED.with_borrow(|asked| asked.len() > 1));
    while app.desk(|s, _, _| s.pick().unwrap().current.is_none()) {
        assert!(app.v.executor().tick());
    }
    app.desk(|s, w, cx| s.choose_item("Done/to Done", w, cx));
    until(&mut app, || SENT.with_borrow(|sent| !sent.is_empty()));
    ANSWER.set(Box::new(|_, _, rows| {
        rows[1]["status"] = json!("Done");
        Ok(())
    }));
    app.v.run_until_parked();
    assert_eq!(issue(&mut app).status, "Done");
}

#[gpui_kit::test]
fn each_refusal_says_what_to_do(cx: &mut TestAppContext) {
    type Case = (fn() -> FieldProblem, &'static str, bool);
    let cases: [Case; 6] = [
        (|| FieldProblem::Invalid, "This can’t be saved. Choose something else.", false),
        (|| FieldProblem::Denied, "Edit access unavailable. Cancel and reconnect.", false),
        (|| FieldProblem::NeedsFields, "Needs more information. Open in Jira.", false),
        (
            || FieldProblem::Refused,
            "Jira refused this change. Look at the issue in Jira.",
            false,
        ),
        (
            || FieldProblem::Unavailable,
            "Jira doesn’t offer this for the issue now. Choose something else.",
            true,
        ),
        (
            || FieldProblem::Conflict(status("Review")),
            "Changed during editing. Current value: Review",
            true,
        ),
    ];
    for (problem, message, listed_again) in cases {
        let mut app = started(cx);
        fail(problem);
        change(&mut app, Facet::Status);
        ASKED.take();
        if message.contains("Review") {
            list_with(status("Review"));
        }
        let said = choose(&mut app, "Done/to Done");
        assert!(said.contains(message), "{message} {said}");
        assert_eq!(ASKED.take().len(), usize::from(listed_again), "{message}");
        assert!(!said.contains("Retry") && !said.contains("New: "), "{message}");
        assert!(said.contains("Open in Jira"), "{message}");
        assert_eq!(SENT.take().len(), 1);
        // Another choice can be made at once.
        reply(|change| Ok(after(change)));
        assert!(choose(&mut app, "Waiting/to Waiting").contains("Saved and verified"));
        assert_eq!(issue(&mut app).status, "Waiting");
    }
}

#[gpui_kit::test]
fn a_change_that_did_not_arrive_can_be_sent_again(cx: &mut TestAppContext) {
    for (field, mark, sent, _) in cases() {
        let mut app = started(cx);
        fail(|| FieldProblem::Retry);
        let said = save(&mut app, field, mark);
        assert!(said.contains("Change was not saved. You can retry."), "{field:?}");
        assert!(said.contains("New: "));
        reply(|change| Ok(after(change)));
        app.desk(|s, w, cx| s.edit_action(Action::Save, w, cx));
        let said = app.drawn();
        assert!(said.contains("Saving or checking…") && !said.contains("Change was not saved."));
        assert!(app.shown().contains("Saved and verified"), "{field:?}");
        assert_eq!(SENT.take(), [(sent.clone(), false), (sent, false)]);
    }
}

#[gpui_kit::test]
fn an_unconfirmed_change_is_only_checked(cx: &mut TestAppContext) {
    for (field, mark, sent, _) in cases() {
        let mut app = started(cx);
        fail(|| FieldProblem::Unknown);
        let said = save(&mut app, field, mark);
        assert!(said.contains("Save unconfirmed. Check before retrying."), "{field:?}");
        assert!(!said.contains("ListBoxOption") && !said.contains("Retry"));
        SENT.take();
        act(&mut app, Action::Save);
        choose(&mut app, mark);
        assert_eq!(SENT.take(), []);
        app.press("enter");
        assert_eq!(SENT.take(), [(sent.clone(), true)]);

        // Offline it can't be checked either.
        ONLINE.set(false);
        app.pass(1);
        app.press("enter");
        let said = app.shown();
        assert!(said.contains(
            "Save unconfirmed, and Canopy can't check it right now. You're offline."
        ));
        assert!(said.contains("Try Check again later, or look at the issue in Jira."));
        assert_eq!(SENT.take(), []);
        ONLINE.set(true);
        app.pass(1);
        // The provider can refuse the check too.
        fail(|| FieldProblem::Unchecked(DENIED));
        app.press("enter");
        let said = app.shown();
        assert!(said.contains(&format!("Canopy can't check it right now. {DENIED}")), "{said}");
        assert_eq!(SENT.take(), [(sent.clone(), true)]);
        // The check can find that nothing arrived.
        fail(|| FieldProblem::Retry);
        app.press("enter");
        assert!(app.shown().contains("Change was not saved. You can retry."));
        reply(|change| Ok(after(change)));
        app.press("enter");
        assert!(app.shown().contains("Saved and verified"));
        assert_eq!(SENT.take(), [(sent.clone(), true), (sent, false)]);
    }
}

#[gpui_kit::test]
fn nothing_is_sent_while_it_could_not_arrive(cx: &mut TestAppContext) {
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
        change(&mut app, Facet::Status);
        start(&mut app);
        app.pass(1);
        let said = choose(&mut app, "Done/to Done");
        assert!(said.contains(&format!("Change was not sent. {reason}")), "{said}");
        assert!(said.contains("New: Done") && said.contains("Retry"));
        assert_eq!(SENT.take(), []);
        end(&mut app);
        app.pass(1);
        app.press("enter");
        assert!(app.shown().contains("Saved and verified"), "{reason}");
        assert_eq!(SENT.take().len(), 1);

        start(&mut app);
        app.pass(1);
        assert!(!app.shown().contains("Change status"));
        change(&mut app, Facet::Status);
        assert!(!app.desk(|s, _, _| s.editing()));
        end(&mut app);
        app.pass(1);
    }
}

#[gpui_kit::test]
fn half_saved_labels_say_so_and_keep_the_choice(cx: &mut TestAppContext) {
    let mut app = started(cx);
    change(&mut app, Facet::Label);
    for label in ["docs", "backend", "ui"] {
        choose(&mut app, label);
    }
    fail(|| FieldProblem::Conflict(labels(&["backend", "docs"])));
    let said = act(&mut app, Action::Save);
    assert!(said.contains("Only part of this was saved. Current value: backend, docs"), "{said}");
    assert!(said.contains("Now: backend, docs") && said.contains("New: docs, ui"));
    // Someone else's change is no part of it.
    fail(|| FieldProblem::Conflict(labels(&["backend", "docs", "ops"])));
    let said = act(&mut app, Action::Save);
    let told = "Changed during editing. Current value: backend, docs, ops";
    assert!(said.contains(told), "{said}");
    reply(|change| Ok(after(change)));
    act(&mut app, Action::Save);
    let (sent, _) = SENT.take().pop().unwrap();
    // One label less is a part of it too.
    let mut other = started(cx);
    change(&mut other, Facet::Label);
    choose(&mut other, "docs");
    choose(&mut other, "backend");
    fail(|| FieldProblem::Conflict(labels(&[])));
    let said = act(&mut other, Action::Save);
    assert!(said.contains("Only part of this was saved. Current value: No labels"), "{said}");
    let wanted = Change::Labels {
        original: vec!["backend".into(), "docs".into(), "ops".into()],
        value: vec!["docs".into(), "ops".into(), "ui".into()],
    };
    assert_eq!(sent, wanted);
    assert_eq!(issue(&mut app).labels, ["docs", "ops", "ui"]);
}

#[gpui_kit::test]
fn an_issue_is_assigned_to_the_account_itself(cx: &mut TestAppContext) {
    let mut app = started(cx);
    let plan = |app: &mut App| {
        app.desk(|s, _, _| s.field_plan(Command::AssignToMe).map(|plan| plan.blocked))
    };
    assert_eq!(plan(&mut app), Some(None));
    let me = Person { id: account("alpha").id, name: account("alpha").label };
    let wanted = Change::Assignee { original: Some("id-Sam".into()), value: Some(me.clone()) };
    // It turns into the list if someone was faster.
    fail(|| FieldProblem::Conflict(Current::Assignees(vec![person("Zoe")])));
    list_with(Current::Assignees(vec![person("Zoe")]));
    let said = act(&mut app, Action::Pick(Ask::AssignToMe));
    assert_eq!(SENT.take(), [(wanted, false)]);
    assert!(said.contains("Changed during editing. Current value: Zoe"));
    assert!(said.contains("\"Ada\""));
    act(&mut app, Action::Cancel);

    reply(|change| Ok(after(change)));
    act(&mut app, Action::Pick(Ask::AssignToMe));
    let wanted = Change::Assignee { original: Some("id-Zoe".into()), value: Some(me) };
    assert_eq!(SENT.take(), [(wanted, false)]);
    assert_eq!(issue(&mut app).who, account("alpha").label);
    assert_eq!(plan(&mut app), None);

    // An older copy of a tree has only names, and two people can share one.
    ANSWER.set(Box::new(|_, _, _| Ok(())));
    app.press("secondary-r");
    assert_eq!(plan(&mut app), Some(Some(UNIDENTIFIED)));
    act(&mut app, Action::Pick(Ask::AssignToMe));
    assert!(!app.desk(|s, _, _| s.editing()));
    assert_eq!(SENT.take(), []);
}

#[gpui_kit::test]
fn several_assignees_are_left_alone(cx: &mut TestAppContext) {
    let mut app = started(cx);
    let two = || vec![person("Ada"), person("Jo")];
    fail(move || FieldProblem::SeveralAssignees(two()));
    let said = save(&mut app, Facet::Assignee, "id-Ada");
    assert!(said.contains(SEVERAL) && said.contains("Now: Ada, Jo"), "{said}");
    assert!(!said.contains("ListBoxOption") && !said.contains("New: "));
    app.press("escape");
    assert!(!app.desk(|s, _, _| s.editing()));
    assert_eq!(issue(&mut app).who, "Ada, Jo");
}

#[gpui_kit::test]
fn a_half_done_assignee_says_what_is_left_to_do(cx: &mut TestAppContext) {
    let half = || FieldProblem::OldAssigneeLeft { old: person("Sam"), new: person("Ada") };
    for unknown_first in [false, true] {
        let mut app = started(cx);
        if unknown_first {
            fail(|| FieldProblem::Unknown);
            save(&mut app, Facet::Assignee, "id-Ada");
            fail(half);
            app.press("enter");
            assert_eq!(SENT.with_borrow(|sent| sent.last().unwrap().1), true);
        } else {
            fail(half);
            save(&mut app, Facet::Assignee, "id-Ada");
        }
        let said = app.shown();
        let told = "Ada was added, but Sam is still assigned. Remove Sam on GitHub.";
        assert!(said.contains(told) && said.contains("Now: Sam, Ada"), "{said}");
        for other in [SEVERAL, "ListBoxOption", "New: ", "Changed since", "Retry"] {
            assert!(!said.contains(other), "{other}");
        }
        app.press("escape");
        assert!(!app.desk(|s, _, _| s.editing()));
        assert_eq!(issue(&mut app).who, "Sam, Ada");
        // Later nobody knows how that came about.
        list_with(Current::Assignees(vec![person("Sam"), person("Ada")]));
        assert!(change(&mut app, Facet::Assignee).contains(SEVERAL));
    }
}

#[gpui_kit::test]
fn a_pause_that_comes_with_the_answer_says_so(cx: &mut TestAppContext) {
    let told = "GitHub asked Canopy to slow down. Try again in 4 minutes.";
    for (field, mark, sent, _) in cases() {
        let mut app = started(cx);
        fail(move || FieldProblem::Held(told));
        let said = save(&mut app, field, mark);
        assert!(said.contains(&format!("Change was not sent. {told}")), "{field:?} {said}");
        assert!(said.contains("New: ") && said.contains("Retry"));
        reply(|change| Ok(after(change)));
        app.press("enter");
        assert!(app.shown().contains("Saved and verified"), "{field:?}");
        assert_eq!(SENT.take(), [(sent.clone(), false), (sent, false)]);
    }
}

#[gpui_kit::test]
fn counts_filters_and_order_follow(cx: &mut TestAppContext) {
    let mut app = started(cx);
    app.press("d down");
    let said = save(&mut app, Facet::Status, "Done/to Done");
    assert!(
        said.contains("Saved and verified. TEAM-12 is now hidden. Choose another issue."),
        "{said}"
    );
    change(&mut app, Facet::Status);
    assert!(!app.desk(|s, _, _| s.editing()));

    let mut app = started(cx);
    ANSWER.set(Box::new(|_, _, rows| {
        rows[2]["parent"] = rows[0]["key"].clone();
        let ranks = [("1", "Highest"), ("3", "High"), ("4", "Low")];
        for (row, (id, name)) in rows.iter_mut().zip(ranks) {
            (row["priorityId"], row["priority"]) = (json!(id), json!(name));
            row["priorityRank"] = json!(id.parse::<u32>().unwrap());
        }
        Ok(())
    }));
    app.press("secondary-r end");
    let keys = |app: &mut App| {
        app.desk(|s, _, _| {
            let rows = s.rows.iter().map(|row| s.page.issue(row.id).key);
            rows.collect::<Vec<_>>()
        })
    };
    app.desk(|s, w, cx| s.do_it(DeskAction::SortBy(SortBy::Priority), w, cx));
    assert_eq!(keys(&mut app), ["TEAM-10", "TEAM-11", "TEAM-12"]);
    save(&mut app, Facet::Priority, "1");
    assert_eq!(keys(&mut app), ["TEAM-10", "TEAM-12", "TEAM-11"]);
    assert_eq!(issue(&mut app).key, "TEAM-12");
}

#[gpui_kit::test]
fn quitting_minds_an_unfinished_change(cx: &mut TestAppContext) {
    let chosen = |cx: &mut TestAppContext| {
        let mut app = started(cx);
        change(&mut app, Facet::Label);
        choose(&mut app, "docs");
        app
    };
    let mut app = chosen(cx);
    assert!(!app.v.simulate_close());
    let said = app.shown();
    assert!(said.contains("Save changes before quitting?"));
    assert!(said.contains("You changed an issue and haven't saved it."));
    app.press("escape");
    assert!(app.shown().contains("New: backend, docs"));
    // Keys work again right away.
    app.v.simulate_input("u");
    app.pass(1);
    assert!(app.shown().contains("1 result"));
    act(&mut app, Action::Cancel);
    assert!(app.shown().contains("Discard changes?"));
    assert!(!app.v.simulate_close());
    app.shown();
    app.press("enter");
    assert_eq!(SENT.take().len(), 1);
    assert_eq!(known(&app.tree_on_disk("TEAM-10")).labels, ["backend", "docs"]);

    // With nothing chosen there is nothing to ask.
    let mut app = started(cx);
    change(&mut app, Facet::Label);
    assert!(app.v.simulate_close());

    let mut app = started(cx);
    fail(|| FieldProblem::Unknown);
    save(&mut app, Facet::Status, "Done/to Done");
    assert!(!app.v.simulate_close());
    let said = app.shown();
    assert!(said.contains("confirm") && !said.contains("Save and quit"), "{said}");

    // A save on its way is waited for, whatever comes of it.
    for conflict in [false, true] {
        let mut app = started(cx);
        change(&mut app, Facet::Status);
        reply(move |change| match conflict {
            false => Ok(after(change)),
            true => Err(FieldProblem::Conflict(status("Review"))),
        });
        app.desk(|s, w, cx| s.choose_item("Done/to Done", w, cx));
        assert!(!app.v.simulate_close());
        assert!(app.drawn().contains("Canopy Pilot will quit when this is done."));
        let said = app.shown();
        assert_eq!(said.contains("Current value: Review"), conflict, "{said}");
        assert_eq!(SENT.take().len(), 1);
        let status = if conflict { "Active" } else { "Done" };
        assert_eq!(known(&app.tree_on_disk("TEAM-10")).status, status);
    }
}

#[gpui_kit::test]
fn the_issue_opens_at_the_provider(cx: &mut TestAppContext) {
    let mut app = started(cx);
    change(&mut app, Facet::Status);
    app.press("tab tab enter");
    let wanted = "https://alpha.atlassian.net/browse/TEAM-11";
    assert_eq!(app.v.opened_url().as_deref(), Some(wanted));
}

#[test]
fn an_address_is_made_only_from_a_plain_key() {
    let page = Page::new(419);
    let mut issue = page.issue(419);
    let address = |issue: &Issue| panel::address("alpha.atlassian.net", issue);
    issue.key = "team/relay#419".into();
    assert_eq!(address(&issue).as_deref(), Some("https://github.com/team/relay/issues/419"));
    for key in ["team/relay", "team/relay#4?x", "a b#4", "team/relay#4\n"] {
        issue.key = key.into();
        assert_eq!(address(&issue), None, "{key:?}");
    }
    issue.identity.project.connection.provider = Provider::Jira;
    issue.key = "TEAM-7".into();
    assert_eq!(address(&issue).as_deref(), Some("https://alpha.atlassian.net/browse/TEAM-7"));
}
