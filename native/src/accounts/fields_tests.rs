use super::*;
use crate::{
    accounts::{EXPIRED, GONE, LIMITED, OFFLINE, tests as shared},
    model::{Connection, Person, Project},
};

fn github() -> (Account, Issue) {
    (shared::github("one", "owner", false), shared::title_issue())
}

fn jira() -> (Account, Issue) {
    let account = shared::jira("me", "team.atlassian.net");
    let mut issue = shared::title_issue();
    issue.key = "ABC-1".into();
    issue.identity.project = Project {
        connection: Connection {
            provider: Provider::Jira,
            account: "team.atlassian.net:me",
        },
        name: "ABC",
    };
    (account, issue)
}

fn person(id: &str, name: &str) -> Person {
    Person {
        id: id.into(),
        name: name.into(),
    }
}

fn labels(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).into()).collect()
}

fn status(original: &str, value: &str, transition: Option<&str>) -> Change {
    Change::Status {
        original: original.into(),
        value: value.into(),
        transition: transition.map(Into::into),
    }
}

fn save(
    (account, issue): &(Account, Issue),
    change: &Change,
    reply: Value,
) -> Result<Current, FieldProblem> {
    account.save_field_with(issue, change, false, |_| Ok(reply))
}

fn has(current: Value) -> Value {
    json!({"ok": true, "data": {"current": current}})
}

/// Every kind of change, how it is asked for, and what the provider may have afterwards.
struct Case {
    at: (Account, Issue),
    change: Change,
    sent: Value,
    saved: Value,
    before: Value,
    other: Value,
}

fn cases() -> Vec<Case> {
    let (ada, bo) = (json!([{"id": "11", "name": "ada"}]), json!([{"id": "12", "name": "bo"}]));
    vec![
        Case {
            at: github(),
            change: status("open", "closed", None),
            sent: json!({"field": "status", "original": "open", "value": "closed"}),
            saved: json!({"id": "closed", "name": "Closed", "done": true}),
            before: json!({"id": "open", "name": "Open", "done": false}),
            other: Value::Null,
        },
        Case {
            at: jira(),
            change: status("1", "3", Some("31")),
            sent: json!({"field": "status", "original": "1", "value": "3", "transition": "31"}),
            saved: json!({"id": "3", "name": "Done", "done": true}),
            before: json!({"id": "1", "name": "To do", "done": false}),
            other: json!({"id": "2", "name": "Doing", "done": false}),
        },
        Case {
            at: jira(),
            change: Change::Priority {
                original: None,
                value: "2".into(),
            },
            sent: json!({"field": "priority", "original": null, "value": "2"}),
            saved: json!({"id": "2", "name": "High"}),
            before: Value::Null,
            other: json!({"id": "1", "name": "Low"}),
        },
        Case {
            at: github(),
            change: Change::Assignee {
                original: Some("11".into()),
                value: Some(person("12", "bo")),
            },
            sent: json!({"field": "assignee", "original": "11", "value": "12", "login": "bo"}),
            saved: bo.clone(),
            before: ada.clone(),
            other: json!([]),
        },
        Case {
            at: jira(),
            change: Change::Assignee {
                original: Some("11".into()),
                value: None,
            },
            sent: json!({"field": "assignee", "original": "11", "value": null}),
            saved: json!([]),
            before: ada.clone(),
            other: bo.clone(),
        },
        Case {
            at: jira(),
            change: Change::Assignee {
                original: None,
                value: Some(person("12", "bo")),
            },
            sent: json!({"field": "assignee", "original": null, "value": "12"}),
            saved: bo,
            before: json!([]),
            other: ada,
        },
        Case {
            at: github(),
            change: Change::Labels {
                original: labels(&["bug", "ui"]),
                value: labels(&["bug", "docs"]),
            },
            sent: json!({"field": "label", "original": ["bug", "ui"], "value": ["bug", "docs"]}),
            // Someone else took `bug` away and put `theirs` there.
            saved: json!(["docs", "theirs"]),
            before: json!(["ui", "bug"]),
            // Half of it was saved.
            other: json!(["bug", "ui", "docs"]),
        },
    ]
}

#[test]
fn a_change_is_sent_with_what_the_person_saw_and_judged_by_what_comes_back() {
    for case in cases() {
        let (account, issue) = &case.at;
        let provider = issue.identity.project.connection.provider;
        let field = case.change.field();
        for check_only in [false, true] {
            let save = |reply: Value| {
                account.save_field_with(issue, &case.change, check_only, |message| {
                    let mut expected = case.sent.clone();
                    expected["action"] = json!("save");
                    expected["account"] = json!(account.credentials);
                    expected["key"] = json!(issue.key);
                    expected["id"] = json!("42");
                    expected["checkOnly"] = json!(check_only);
                    assert_eq!(*message, expected);
                    Ok(reply)
                })
            };
            let parsed =
                |value: &Value| Current::parse(provider, field, &mut value.clone()).unwrap();
            assert_eq!(save(has(case.saved.clone())), Ok(parsed(&case.saved)));
            assert_eq!(save(has(case.before.clone())), Err(FieldProblem::Retry));
            if field != Facet::Status || provider == Provider::Jira {
                assert_eq!(
                    save(has(case.other.clone())),
                    Err(FieldProblem::Conflict(parsed(&case.other)))
                );
            }
            for malformed in [
                json!({"ok": true}),
                json!({"ok": true, "data": null}),
                json!({"ok": true, "data": {}}),
                json!({"data": {"current": case.saved.clone()}}),
                json!([]),
                has(json!(7)),
                has(json!("New")),
            ] {
                assert_eq!(save(malformed), Err(FieldProblem::Unknown));
            }
            for (error, problem, unchecked) in [
                ("denied", FieldProblem::Denied, Some(DENIED)),
                ("expired", FieldProblem::Denied, Some(EXPIRED)),
                ("invalid", FieldProblem::Invalid, None),
                ("unavailable", FieldProblem::Unavailable, None),
                ("needs-fields", FieldProblem::NeedsFields, None),
                ("refused", FieldProblem::Refused, None),
                ("limited", FieldProblem::Retry, Some(LIMITED)),
                ("offline", FieldProblem::Retry, Some(OFFLINE)),
                ("gone", FieldProblem::Unknown, Some(GONE)),
                ("unknown", FieldProblem::Unknown, None),
                ("something else", FieldProblem::Unknown, None),
            ] {
                // A check that says nothing leaves the save as unknown as it was.
                let problem = match unchecked {
                    _ if !check_only => problem,
                    Some(reason) => FieldProblem::Unchecked(reason),
                    None => FieldProblem::Unknown,
                };
                let account = Account {
                    limit: Default::default(),
                    stop: Default::default(),
                    ..account.clone()
                };
                let refused = account.save_field_with(issue, &case.change, check_only, |_| {
                    Ok(json!({"ok": false, "error": error}))
                });
                assert_eq!(refused, Err(problem), "{error}");
                assert_eq!(account.limit.signed_out(), error == "expired");
            }
            assert_eq!(
                account.save_field_with(issue, &case.change, check_only, |_| Err("lost")),
                Err(FieldProblem::Unknown)
            );
        }
    }
}

#[test]
fn values_that_no_provider_has_are_not_believed() {
    let long = "x".repeat(256);
    let many: Vec<_> = (0..101).map(|i| format!("l{i}")).collect();
    let people = json!([{"id": "12", "name": "bo"}, {"id": "11", "name": "ada"}]);
    for (at, change, currents) in [
        (
            github(),
            status("open", "closed", None),
            vec![
                json!({"id": "closed", "name": "Closed", "done": false}),
                json!({"id": "merged", "name": "Merged", "done": true}),
                json!({"id": "closed", "name": "Closed"}),
            ],
        ),
        (
            jira(),
            status("1", "3", Some("31")),
            vec![
                json!({"id": "3", "name": "", "done": true}),
                json!({"id": "3", "name": "Do\nne", "done": true}),
                json!({"id": "3", "name": long, "done": true}),
                json!({"id": "3", "name": "Done", "done": true, "token": "x"}),
                Value::Null,
            ],
        ),
        (
            jira(),
            Change::Priority {
                original: None,
                value: "2".into(),
            },
            vec![json!({"id": "2", "name": " "}), json!({"id": 2, "name": "High"})],
        ),
        (
            jira(),
            Change::Assignee {
                original: None,
                value: Some(person("12", "bo")),
            },
            vec![people, json!([{"id": "", "name": "bo"}]), Value::Null],
        ),
        (
            jira(),
            Change::Labels {
                original: vec![],
                value: labels(&["l1"]),
            },
            vec![json!(many), json!(["l1", "l1"]), json!(["l1", ""]), json!([7])],
        ),
    ] {
        for current in currents {
            assert_eq!(
                save(&at, &change, has(current.clone())),
                Err(FieldProblem::Unknown),
                "{current}"
            );
        }
    }
}

#[test]
fn labels_that_are_missing_are_neither_saved_nor_as_before() {
    let change = Change::Labels {
        original: labels(&["bug", "ui"]),
        value: labels(&["bug", "docs"]),
    };
    for now in [labels(&["bug"]), labels(&["ui"]), vec![]] {
        assert_eq!(
            save(&github(), &change, has(json!(now))),
            Err(FieldProblem::Conflict(Current::Labels(now)))
        );
    }
}

#[test]
fn several_github_assignees_are_reported_as_such() {
    let people = vec![person("11", "ada"), person("12", "bo")];
    for (original, value) in [
        (Some("13"), Some(person("12", "bo"))),
        (Some("11"), Some(person("13", "cy"))),
        (Some("12"), None),
        (None, Some(person("11", "ada"))),
    ] {
        let change = Change::Assignee {
            original: original.map(Into::into),
            value,
        };
        assert_eq!(
            save(&github(), &change, has(json!(people))),
            Err(FieldProblem::SeveralAssignees(people.clone()))
        );
    }
    let change = Change::Assignee {
        original: Some("11".into()),
        value: Some(person("12", "bo")),
    };
    // A third person means that someone else was at work too.
    let three = vec![person("11", "ada"), person("12", "bo"), person("13", "cy")];
    let several = save(&github(), &change, has(json!(three)));
    assert_eq!(several, Err(FieldProblem::SeveralAssignees(three)));
    let (account, issue) = github();
    for check_only in [false, true] {
        let both = has(json!(people));
        let half = account.save_field_with(&issue, &change, check_only, |_| Ok(both));
        let [old, new] = [person("11", "ada"), person("12", "bo")];
        assert_eq!(half, Err(FieldProblem::OldAssigneeLeft { old, new }));
    }
}

#[test]
fn changes_that_make_no_sense_are_not_sent() {
    let long = "x".repeat(256);
    let many: Vec<_> = (0..101).map(|i| format!("l{i}")).collect();
    let assignee = |person| Change::Assignee {
        original: None,
        value: Some(person),
    };
    let label = |original, value| Change::Labels { original, value };
    let priority = |original: Option<&str>, value: &str| Change::Priority {
        original: original.map(Into::into),
        value: value.into(),
    };
    for (at, changes) in [
        (
            github(),
            vec![
                status("open", "closed", Some("31")),
                priority(None, "2"),
                assignee(person("", "bo")),
                assignee(person("12", "b\no")),
                label(vec![], many.clone()),
                label(many, vec![]),
                label(vec![], labels(&["a", "a"])),
                label(vec![], labels(&[" "])),
            ],
        ),
        (
            jira(),
            vec![
                status("1", "3", None),
                status("1", "3", Some("")),
                status("", "3", Some("31")),
                status("1", "", Some("31")),
                priority(None, ""),
                priority(Some(""), "2"),
                priority(None, &long),
            ],
        ),
    ] {
        for change in changes {
            let (account, issue) = &at;
            assert_eq!(
                account.save_field_with(issue, &change, false, |_| panic!("sent {change:?}")),
                Err(FieldProblem::Invalid)
            );
        }
    }
}

#[test]
fn nothing_is_asked_about_issues_of_another_account() {
    for (account, issue) in [github(), jira()] {
        let provider = issue.identity.project.connection.provider;
        let change = Change::Labels {
            original: vec![],
            value: labels(&["bug"]),
        };
        for kind in 0..8 {
            let mut account = account.clone();
            let mut issue = issue.clone();
            match kind {
                0 => account.temporary = true,
                1 => account.credentials.token.clear(),
                2 => issue.identity.project.connection.account = "owner:other",
                3 => issue.identity.project.name = "owner/other",
                4 => issue.key = "other/repository#1".into(),
                5 => issue.key = "ABC-x".into(),
                6 => {
                    issue.key = "owner/other#1".into();
                    issue.identity.project.name = "owner/other";
                }
                _ => {
                    issue.identity.project.connection.provider = match provider {
                        Provider::Github => Provider::Jira,
                        Provider::Jira => Provider::Github,
                    }
                }
            }
            assert_eq!(
                account.save_field_with(&issue, &change, false, |_| panic!("sent {kind}")),
                Err(FieldProblem::Denied)
            );
            assert_eq!(
                account.list_choices_with(&issue, Facet::Label, "", 0, |_| panic!("sent {kind}")),
                Err(DENIED)
            );
        }
    }
}

#[test]
fn a_provider_pause_holds_lists_and_saves() {
    let at = github();
    let (account, issue) = &at;
    let change = status("open", "closed", None);
    let paused = json!({"ok": false, "error": "unknown", "pause": {"wait": null}});
    assert_eq!(save(&at, &change, paused), Err(FieldProblem::Unknown));
    let told = "GitHub asked Canopy to slow down. Try again in less than a minute.";
    let cases = [(false, FieldProblem::Held(told)), (true, FieldProblem::Unchecked(told))];
    for (check_only, problem) in cases {
        let held = account.save_field_with(issue, &change, check_only, |_| panic!("sent"));
        assert_eq!(held, Err(problem));
    }
    let held = account.list_choices_with(issue, Facet::Status, "", 0, |_| panic!("sent"));
    assert_eq!(held, Err(LIMITED));

    // The provider can ask for the pause while it refuses this very change.
    let paused = json!({"ok": false, "error": "limited", "pause": {"wait": 240_000}});
    let told = "GitHub asked Canopy to slow down. Try again in 4 minutes.";
    assert_eq!(save(&github(), &change, paused), Err(FieldProblem::Held(told)));
}

fn list(
    (account, issue): &(Account, Issue),
    field: Facet,
    start: u32,
    data: Value,
) -> Check<Choices> {
    account.list_choices_with(issue, field, "", start, |_| Ok(json!({"ok": true, "data": data})))
}

#[test]
fn choices_are_asked_for_by_issue_and_field() {
    for ((account, issue), field, query, start, sent) in [
        (github(), Facet::Label, "do", 1000, ("do", 1000)),
        (jira(), Facet::Assignee, "ada", 100, ("ada", 100)),
        // These come whole.
        (jira(), Facet::Priority, "hi", 100, ("", 0)),
        (jira(), Facet::Status, "do", 100, ("", 0)),
    ] {
        let mut asked = None;
        let _ = account.list_choices_with(&issue, field, query, start, |message| {
            asked = Some(message.clone());
            Err("lost")
        });
        let expected = json!({
            "action": "choices",
            "account": account.credentials,
            "key": issue.key,
            "id": "42",
            "field": field,
            "query": sent.0,
            "start": sent.1,
        });
        assert_eq!(asked, Some(expected));
    }
    let (account, issue) = github();
    for query in ["a\n", &"x".repeat(256)] {
        let refused = account.list_choices_with(&issue, Facet::Label, query, 0, |_| panic!("sent"));
        assert!(refused.is_err());
    }
    let priority = account.list_choices_with(&issue, Facet::Priority, "", 0, |_| panic!("sent"));
    assert_eq!(priority, Err(UNAVAILABLE));
    for (error, message) in [
        ("unavailable", UNAVAILABLE),
        ("denied", DENIED),
        ("offline", OFFLINE),
        ("limited", LIMITED),
        ("expired", EXPIRED),
    ] {
        let refused = account.list_choices_with(&issue, Facet::Label, "", 0, |_| {
            Ok(json!({"ok": false, "error": error}))
        });
        assert_eq!(refused, Err(message));
    }
}

#[test]
fn choices_are_typed_and_checked() {
    let doing = json!({
        "id": "2", "name": "Doing", "done": false,
        "transition": {"id": "21", "name": "Start", "needsFields": true},
    });
    let todo = json!({"id": "1", "name": "To do", "done": false});
    assert_eq!(
        list(&jira(), Facet::Status, 0, json!({"current": todo, "choices": [doing]})),
        Ok(Choices {
            current: Current::Status(Status {
                id: "1".into(),
                name: "To do".into(),
                done: false,
            }),
            choices: vec![Choice {
                id: "2".into(),
                name: "Doing".into(),
                done: Some(false),
                transition: Some(Transition {
                    id: "21".into(),
                    name: "Start".into(),
                    needs_fields: true,
                }),
            }],
            next: None,
        })
    );
    let bug = json!({"id": "bug", "name": "bug"});
    let found = list(
        &github(),
        Facet::Label,
        1000,
        json!({"current": ["ui"], "choices": [bug], "next": 2000}),
    )
    .unwrap();
    assert_eq!(found.next, Some(2000));
    assert_eq!(found.current, Current::Labels(labels(&["ui"])));

    let open = json!({"id": "open", "name": "Open", "done": false});
    let with = |more: Value| {
        let mut choice = bug.clone();
        choice.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({"current": [], "choices": [choice]})
    };
    for (at, field, data) in [
        (github(), Facet::Label, Value::Null),
        (github(), Facet::Label, json!({"current": []})),
        (github(), Facet::Label, json!({"choices": []})),
        (github(), Facet::Label, json!({"current": ["a", "a"], "choices": []})),
        (github(), Facet::Label, json!({"current": [], "choices": vec![&bug; 1001]})),
        (github(), Facet::Label, json!({"current": [], "choices": [], "next": 1000})),
        (github(), Facet::Label, json!({"current": [], "choices": [], "next": -1})),
        (github(), Facet::Label, json!({"current": [], "choices": [], "next": u64::MAX})),
        (github(), Facet::Label, json!({"current": [], "choices": [], "next": "2000"})),
        (github(), Facet::Label, with(json!({"name": ""}))),
        (github(), Facet::Label, with(json!({"id": "x".repeat(256)}))),
        (github(), Facet::Label, with(json!({"extra": 1}))),
        (github(), Facet::Label, with(json!({"done": true}))),
        (github(), Facet::Label, with(json!({"transition": doing["transition"]}))),
        (github(), Facet::Status, json!({"current": open, "choices": [doing]})),
        (github(), Facet::Status, json!({"current": open, "choices": [bug]})),
        (jira(), Facet::Status, json!({"current": todo, "choices": [todo]})),
    ] {
        let shown = data.to_string();
        assert!(list(&at, field, 1000, data).is_err(), "{shown:.120}");
    }
}
