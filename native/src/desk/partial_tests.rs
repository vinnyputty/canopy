//! Editing in a tree that could only be read in part.

use super::*;
use crate::{
    account_window::harness::{
        ANSWER, ASKED, App, COMMENTED, DESCRIBED, DESCRIPTION, LIST, REPLY, SAVED, SENT, TEXTS,
        WRITTEN,
    },
    accounts::text::Arrival,
    fields::{Choice, Choices, FieldProblem, Status, Transition},
    model::{Completeness, Gaps},
    texts::TextProblem,
};
use fields::tests::Sample;
use gpui_kit::TestAppContext;
use serde_json::json;
use std::prelude::v1::test;

const COMMENT: Action = Action::Write(Kind::Comment);
const DESCRIBE: Action = Action::Write(Kind::Description);
const STATUS: Action = Action::Pick(Ask::Change(Facet::Status));
const COMMANDS: [Command; 9] = [
    Command::Edit,
    Command::ChangeStatus,
    Command::ChangeAssignee,
    Command::AssignToMe,
    Command::ChangeLabels,
    Command::CloseIssue,
    Command::ReopenIssue,
    Command::AddComment,
    Command::EditDescription,
];

fn status(name: &str) -> Current {
    Current::Status(Status { id: name.into(), name: name.into(), done: false })
}

/// `TEAM-11` is in the trees of both `TEAM-10`, which is on screen, and `TEAM-20`. Both have more
/// issues than are shown, and nothing about `TEAM-11` could be read in full.
fn started(cx: &mut TestAppContext) -> App {
    let mut app = App::new(cx);
    ANSWER.set(Box::new(|_, root, rows| {
        if root == "TEAM-20" {
            (rows[1]["id"], rows[1]["key"]) = (json!("11"), json!("TEAM-11"));
            rows[2]["parent"] = json!("TEAM-11");
        }
        rows[0]["more"] = json!(true);
        for mark in ["childrenIncomplete", "commentsIncomplete", "linksIncomplete"] {
            rows[1][mark] = json!(true);
        }
        for row in rows {
            (row["statusId"], row["whoId"]) = (json!("Active"), json!("id-Sam"));
            row["body"] = json!("As it was");
        }
        Ok(())
    }));
    LIST.set(Box::new(|_, _, _, _| {
        let (id, name) = ("to Waiting".into(), "Waiting".into());
        let step = Transition { id, name, needs_fields: false };
        let waiting = Choice {
            id: "Waiting".into(),
            name: "Waiting".into(),
            done: Some(false),
            transition: Some(step),
        };
        Ok(Choices { current: status("Active"), choices: vec![waiting], next: None })
    }));
    app.open_tabs();
    app.press("r home down");
    app.desk(|s, _, _| {
        assert_eq!(s.page.issue(s.page.selected).key, "TEAM-11");
        s.trial.edits.enabled = true;
    });
    requests();
    app
}

fn act(app: &mut App, action: Action) -> String {
    app.desk(|s, w, cx| s.edit_action(action, w, cx));
    app.shown()
}

/// How much was asked or sent about an issue since the last look.
fn requests() -> usize {
    WRITTEN.take().len() + ASKED.take().len() + SENT.take().len() + TEXTS.take().len()
}

/// Says that the selected issue is in a repository that isn't selected, or that it is in one.
fn leave_out(s: &mut Desk, not_selected: bool, cx: &mut Context<Desk>) {
    let gaps = [(s.page.selected, Gaps { not_selected, ..Gaps::default() })];
    s.show_page(s.page.clone().with_gaps(&gaps.into(), true), cx);
}

fn is_marked(page: &Page) {
    let issue = page.contents().0.into_iter().find(|issue| issue.key == "TEAM-11").unwrap();
    assert!(page.has_more() && page.completeness() != Completeness::Complete);
    assert!(issue.children_unknown, "{issue:?}");
}

#[gpui_kit::test]
fn an_issue_in_a_partial_tree_can_be_changed_and_keeps_its_marks(cx: &mut TestAppContext) {
    let title: fn(&mut App) = |app| {
        app.desk(|s, w, cx| {
            s.type_title("Changed", w, cx);
            s.save_draft(w, cx);
        })
    };
    let field: fn(&mut App) = |app| {
        SAVED.set(Box::new(|_| Ok(status("Waiting"))));
        act(app, STATUS);
        app.press("down down enter");
    };
    let text: fn(&mut App, Action) = |app, action| {
        COMMENTED.set(Box::new(|text| Ok(Arrival::Added(text.unwrap().into()))));
        DESCRIBED.set(Box::new(|_, text, _| Ok(text.into())));
        act(app, action);
        app.press("secondary-a backspace");
        app.v.simulate_input("Changed");
        app.press("secondary-enter");
    };
    type Shown = fn(&Issue) -> bool;
    let cases: [(&dyn Fn(&mut App), usize, Shown); 4] = [
        (&title, 1, |issue| issue.title == "Changed"),
        (&field, 2, |issue| issue.status == "Waiting"),
        (&|app| text(app, COMMENT), 1, |issue| issue.comments[1..] == ["Offline alpha\nChanged"]),
        (&|app| text(app, DESCRIBE), 1, |issue| {
            matches!(&issue.body, Description::Text(text) if text == "Changed")
        }),
    ];
    for (n, (save, asked, shows)) in cases.into_iter().enumerate() {
        let mut app = started(cx);
        app.desk(|s, _, _| is_marked(&s.page));
        for command in [Command::Edit, Command::ChangeStatus, Command::AddComment] {
            let blocked = app.desk(|s, _, _| s.plan(command).unwrap().blocked);
            assert_eq!(blocked, None, "{command:?}");
        }
        save(&mut app);
        app.shown();
        app.pass(1);
        assert_eq!(requests(), asked, "{n}");
        app.desk(|s, _, _| {
            assert!(s.editor.is_none(), "{n}");
            for page in [&s.page, s.tree("TEAM-20").unwrap()] {
                is_marked(page);
                let (issues, ..) = page.contents();
                assert!(issues.iter().any(|i| i.key == "TEAM-11" && shows(i)), "{n}");
            }
        });
        for root in ["TEAM-10", "TEAM-20"] {
            let page = app.tree_on_disk(root);
            is_marked(&page);
            if n < 2 {
                let (issues, ..) = page.contents();
                assert!(issues.iter().any(|i| i.key == "TEAM-11" && shows(i)), "{root} {n}");
            }
        }
    }
}

#[gpui_kit::test]
fn nothing_can_be_started_on_an_issue_outside_the_selected_repositories(cx: &mut TestAppContext) {
    DESCRIPTION.set(|| panic!("asked about another repository"));
    let mut app = started(cx);
    let [page, _] = crate::live::marked();
    let find = |key: &str| page.contents().0.into_iter().find(|i| i.key.ends_with(key)).unwrap().id;
    let (outside, inside) = (find("#3"), find("#7"));
    let mut select = |id: Id| {
        app.desk(|s, w, cx| {
            s.show_page(page.clone(), cx);
            s.do_it(DeskAction::Move(id), w, cx);
            s.page.opened = Some(id);
        });
        app.shown()
    };
    let said = select(inside);
    assert!(said.contains("Change status") && said.contains("Add comment"));
    let said = select(outside);
    for name in ["Change status", "Change assignee", "Add comment", "Edit description"] {
        assert!(!said.contains(name), "{name}");
    }
    for command in COMMANDS {
        let plan = app.desk(|s, _, _| s.plan(command).map(|plan| plan.blocked));
        let absent = plan.is_none() && command == Command::ReopenIssue;
        assert!(absent || plan == Some(Some(OUTSIDE)), "{command:?} {plan:?}");
    }
    let picks = [
        Ask::Change(Facet::Status),
        Ask::Change(Facet::Assignee),
        Ask::Change(Facet::Label),
        Ask::AssignToMe,
        Ask::Close,
        Ask::Reopen,
    ];
    let actions = picks.map(Action::Pick).into_iter().chain([Action::Open, COMMENT, DESCRIBE]);
    for enabled in [true, false] {
        for action in actions.clone() {
            app.desk(|s, _, _| s.trial.edits.enabled = enabled);
            act(&mut app, action);
            assert!(app.desk(|s, _, _| s.editor.is_none()));
        }
        app.press("e");
        assert!(app.desk(|s, _, _| s.editor.is_none()));
    }
    assert_eq!(requests(), 0);
}

#[gpui_kit::test]
fn what_is_open_when_a_repository_is_left_out_sends_nothing(cx: &mut TestAppContext) {
    REPLY.set(|| Err(Problem::Unknown));
    let mut app = started(cx);
    app.desk(|s, w, cx| {
        s.type_title("Changed", w, cx);
        leave_out(s, true, cx);
    });
    assert!(act(&mut app, Action::Save).contains("Edit access unavailable"));
    assert_eq!(requests(), 0);
    app.desk(|s, _, cx| leave_out(s, false, cx));
    act(&mut app, Action::Save);
    assert_eq!(requests(), 1);
    app.desk(|s, _, cx| leave_out(s, true, cx));
    assert!(act(&mut app, Action::Check).contains(OUTSIDE));
    assert_eq!(requests(), 0);

    let mut app = started(cx);
    SAVED.set(Box::new(|_| Err(FieldProblem::Unknown)));
    let choose = |app: &mut App| {
        act(app, STATUS);
        app.desk(|s, _, cx| leave_out(s, true, cx));
        app.press("down down enter");
        app.shown()
    };
    let said = choose(&mut app);
    assert!(said.contains("Edit access unavailable"), "{said}");
    assert_eq!((ASKED.take().len(), requests()), (1, 0));
    act(&mut app, Action::Cancel);
    app.desk(|s, w, cx| {
        leave_out(s, false, cx);
        s.edit_action(STATUS, w, cx);
    });
    app.shown();
    app.press("down down enter");
    assert_eq!((ASKED.take().len(), requests()), (1, 1));
    app.desk(|s, _, cx| leave_out(s, true, cx));
    assert!(act(&mut app, Action::Check).contains(OUTSIDE));
    assert_eq!(requests(), 0);
}

#[gpui_kit::test]
fn an_old_draft_waits_until_its_repository_is_selected(cx: &mut TestAppContext) {
    let mut app = started(cx);
    act(&mut app, COMMENT);
    app.v.simulate_input("Half typed");
    app.press("escape");
    app.desk(|s, _, cx| leave_out(s, true, cx));
    let plan = |app: &mut App| {
        app.desk(|s, _, _| {
            let plan = s.plan(Command::AddComment).unwrap();
            (plan.name.unwrap(), plan.blocked)
        })
    };
    assert_eq!(plan(&mut app), ("Continue comment…".into(), Some(OUTSIDE)));
    act(&mut app, COMMENT);
    assert!(app.desk(|s, _, _| s.editor.is_none()));

    app.desk(|s, _, cx| leave_out(s, false, cx));
    act(&mut app, COMMENT);
    app.desk(|s, _, cx| leave_out(s, true, cx));
    app.press("secondary-enter");
    assert!(app.shown().contains(&format!("Comment was not sent. {OUTSIDE}")));
    assert_eq!(requests(), 0);

    COMMENTED.set(Box::new(|_| Err(TextProblem::Unknown)));
    app.desk(|s, _, cx| leave_out(s, false, cx));
    app.press("secondary-enter");
    assert_eq!(requests(), 1);
    app.desk(|s, _, cx| leave_out(s, true, cx));
    assert!(act(&mut app, Action::Check).contains(OUTSIDE));
    assert_eq!(requests(), 0);
}

#[gpui_kit::test]
fn the_trial_allows_edits_in_a_partial_tree(cx: &mut TestAppContext) {
    for provider in [Provider::Github, Provider::Jira] {
        let mut app = Sample::enabled(cx, provider);
        app.desk(|s, _, cx| {
            let gaps = [(419, Gaps { children: true, comments: true, not_selected: false })];
            s.show_page(s.page.clone().with_gaps(&gaps.into(), true), cx);
        });
        app.act(Action::Open);
        app.press("secondary-a backspace");
        app.v.simulate_input("Changed");
        assert!(app.press("enter").contains("Saved in this sample"));
        app.act(COMMENT);
        app.v.simulate_input("Hello");
        assert!(app.press("secondary-enter").contains("Comment added in this sample"));
        app.act(STATUS);
        assert!(app.desk(|s, _, _| matches!(s.editor, Some(Editor::Pick(_)))));
        app.act(Action::Cancel);
        let issue = app.issue();
        assert_eq!(issue.title, "Changed");
        assert!(issue.comments.last().unwrap().contains("Hello"));
        app.desk(|s, _, cx| {
            assert!(s.page.has_more() && s.page.issue(419).children_unknown);
            leave_out(s, true, cx);
        });
        app.writes();
        for action in [Action::Open, COMMENT, DESCRIBE, STATUS] {
            app.act(action);
            assert!(app.desk(|s, _, _| s.editor.is_none()));
        }
        assert_eq!(app.offered(Command::Edit), Some(Some(OUTSIDE)));
        assert_eq!(app.writes(), 0);
    }
}
