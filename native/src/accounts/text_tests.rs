use super::*;
use crate::{
    accounts::{GONE, LIMITED, OFFLINE, UNAVAILABLE, tests as shared},
    drafts::DISCONNECTED,
    model::{Connection, Project, Provider},
    profile::tests::Home,
};

const TIME: u64 = 1_800_000_000_000;

struct Place {
    account: Account,
    issue: Issue,
    drafts: Drafts,
    permit: Permit,
    home: Home,
}

impl Place {
    fn new(provider: Provider) -> Self {
        let mut issue = shared::title_issue();
        let account = match provider {
            Provider::Github => shared::github("one", "owner", false),
            Provider::Jira => {
                issue.key = "ABC-1".into();
                issue.identity.project = Project {
                    connection: Connection {
                        provider,
                        account: "team.atlassian.net:me",
                    },
                    name: "ABC",
                };
                shared::jira("me", "team.atlassian.net")
            }
        };
        let home = Home::new();
        let drafts = Drafts::new(&home.default());
        Self {
            permit: drafts.permit(&account).unwrap(),
            account,
            issue,
            drafts,
            home,
        }
    }
    fn both() -> [Self; 2] {
        [Self::new(Provider::Github), Self::new(Provider::Jira)]
    }
    /// What the reader is asked, if it answers `reply` to the send.
    fn send(&self, text: &str, reply: Check<Value>) -> (Result<(), TextProblem>, Vec<Value>) {
        let mut asked = vec![];
        let outcome = self.account.send_comment_with(
            &self.drafts,
            &self.permit,
            &self.issue,
            text,
            |message| {
                asked.push(message.clone());
                match message["action"].as_str() {
                    Some("comment-mark") => Ok(marked()),
                    _ => {
                        assert_eq!(self.sent(), Some(true), "noted before it is sent");
                        reply.clone()
                    }
                }
            },
        );
        (outcome, asked)
    }
    fn check(&self, reply: Check<Value>) -> Check<Arrival> {
        let Self { account, drafts, permit, issue, .. } = self;
        account.check_comment_with(drafts, permit, issue, |_| reply)
    }
    /// Whether the draft on disk says that it was sent, if there is one.
    fn sent(&self) -> Option<bool> {
        let drafts = Drafts::new(&self.home.default());
        let permit = drafts.permit(&self.account).unwrap();
        match drafts.get(&permit, &self.issue, Kind::Comment).unwrap()? {
            Draft::Comment { sent, .. } => Some(sent.is_some()),
            Draft::Description { .. } => panic!("not a comment"),
        }
    }
    fn save(&self, original: &str, value: &str, reply: Value) -> Result<String, TextProblem> {
        self.account
            .save_description_with(&self.issue, original, value, false, |_| Ok(reply))
    }
}

fn data(data: Value) -> Value {
    json!({"ok": true, "data": data})
}
fn marked() -> Value {
    data(json!({"time": TIME, "seen": ["7"]}))
}
fn error(error: &str) -> Value {
    json!({"ok": false, "error": error})
}

#[test]
fn a_comment_is_noted_sent_and_then_forgotten() {
    for place in Place::both() {
        let Place { account, issue, .. } = &place;
        let text = "One\n\ntwo 🙂 ";
        let (outcome, asked) = place.send(text, Ok(data(json!({"added": "99"}))));
        assert_eq!(outcome, Ok(()));
        let mark = json!({"time": TIME, "seen": ["7"]});
        let about = |action: &str| {
            json!({
                "action": action, "account": account.credentials, "key": issue.key,
                "id": "42", "author": account.id,
            })
        };
        let mut comment = about("comment");
        comment["value"] = json!(text);
        comment["mark"] = mark;
        assert_eq!(asked, [about("comment-mark"), comment]);
        assert_eq!(place.sent(), None);
    }
}

#[test]
fn a_comment_that_was_certainly_not_added_stays_a_draft() {
    for (reply, problem) in [
        (error("denied"), TextProblem::Denied),
        (error("expired"), TextProblem::Denied),
        (error("invalid"), TextProblem::Invalid),
        (error("refused"), TextProblem::Refused),
        (error("offline"), TextProblem::Retry),
        (error("limited"), TextProblem::Retry),
    ] {
        let place = Place::new(Provider::Github);
        let (outcome, _) = place.send("Hello", Ok(reply));
        assert_eq!(outcome, Err(problem));
        assert_eq!(place.sent(), Some(false));
        let (again, _) = place.send("Hello", Ok(data(json!({"added": "99"}))));
        assert_eq!(again, Ok(()));
    }
}

#[test]
fn an_unknown_comment_is_never_sent_again_before_a_check() {
    for reply in [
        Err("The reader stopped."),
        Ok(error("unknown")),
        Ok(error("something new")),
        Ok(json!({"ok": false})),
        Ok(data(Value::Null)),
        Ok(data(json!({}))),
        Ok(data(json!({"added": null}))),
        Ok(data(json!({"added": 99}))),
        Ok(data(json!({"added": "../9"}))),
        Ok(data(json!({"added": "99", "more": 1}))),
    ] {
        let place = Place::new(Provider::Jira);
        assert_eq!(place.send("Hello", reply).0, Err(TextProblem::Unknown));
        assert_eq!(place.sent(), Some(true));
        let (again, asked) = place.send("Hello", Ok(data(json!({"added": "99"}))));
        assert_eq!(again, Err(TextProblem::Unknown));
        assert_eq!(asked.len(), 1, "only the mark was read");

        for unsure in [
            Err("The reader stopped."),
            Ok(error("unknown")),
            Ok(error("limited")),
            Ok(error("denied")),
            Ok(data(json!({}))),
            Ok(data(json!({"added": ""}))),
        ] {
            assert!(place.check(unsure).is_err());
            assert_eq!(place.sent(), Some(true));
        }
        let missing = place.check(Ok(data(json!({"added": null}))));
        assert_eq!(missing, Ok(Arrival::NotAdded));
        assert_eq!(place.sent(), Some(false));
        let (again, _) = place.send("Hello", Ok(error("unknown")));
        assert_eq!(again, Err(TextProblem::Unknown));
        let found = place.check(Ok(data(json!({"added": "99"}))));
        assert_eq!(found, Ok(Arrival::Added));
        assert_eq!(place.sent(), None);
    }
}

#[test]
fn a_crash_during_the_send_leaves_a_comment_to_check() {
    let place = Place::new(Provider::Github);
    let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Place { account, drafts, permit, issue, .. } = &place;
        account.send_comment_with(drafts, permit, issue, "Hello", |message| {
            assert_ne!(message["action"], "comment", "crash");
            Ok(marked())
        })
    }));
    assert!(crash.is_err());
    let drafts = Drafts::new(&place.home.default());
    let permit = drafts.permit(&place.account).unwrap();
    let restarted = Place { drafts, permit, ..place };
    let (again, asked) = restarted.send("Hello", Ok(data(json!({"added": "99"}))));
    assert_eq!((again, asked.len()), (Err(TextProblem::Unknown), 1));
    let mut asked = None;
    let Place { account, drafts, permit, issue, .. } = &restarted;
    let checked = account.check_comment_with(drafts, permit, issue, |message| {
        asked = Some(message.clone());
        Ok(data(json!({"added": null})))
    });
    assert_eq!(checked, Ok(Arrival::NotAdded));
    let expected = json!({
        "action": "comment-check", "account": account.credentials, "key": issue.key, "id": "42",
        "author": "one", "value": "Hello", "mark": {"time": TIME, "seen": ["7"]},
    });
    assert_eq!(asked, Some(expected));
}

#[test]
fn a_comment_is_not_sent_without_a_mark_on_disk() {
    let post = |place: &Place, reply: Check<Value>| {
        let Place { account, drafts, permit, issue, .. } = place;
        account.send_comment_with(drafts, permit, issue, "Hello", |message| {
            assert_eq!(message["action"], "comment-mark");
            reply
                .clone()
        })
    };
    for (reply, problem) in [
        (Ok(error("denied")), TextProblem::Denied),
        (Ok(error("expired")), TextProblem::Denied),
        (Ok(error("gone")), TextProblem::Held(GONE)),
        (Ok(error("offline")), TextProblem::Held(OFFLINE)),
        (Ok(error("limited")), TextProblem::Held(LIMITED)),
        (Err("The reader stopped."), TextProblem::Held("The reader stopped.")),
    ] {
        let place = Place::new(Provider::Github);
        assert_eq!(post(&place, reply), Err(problem));
        assert_eq!(place.sent(), None);
    }
    for wrong in [
        Value::Null,
        json!({"time": TIME}),
        json!({"time": 0, "seen": []}),
        json!({"time": -1, "seen": []}),
        json!({"time": TIME, "seen": [7]}),
        json!({"time": TIME, "seen": ["x"]}),
        json!({"time": TIME, "seen": vec!["7"; 1001]}),
        json!({"time": TIME, "seen": [], "more": 1}),
    ] {
        let place = Place::new(Provider::Github);
        let held = TextProblem::Held("Invalid provider response");
        assert_eq!(post(&place, Ok(data(wrong))), Err(held));
        assert_eq!(place.sent(), None);
    }
    let place = Place::new(Provider::Github);
    std::fs::write(place.home.default().drafts(), "in the way").unwrap_or_else(|_| {
        std::fs::create_dir_all(place.home.default().drafts().parent().unwrap()).unwrap();
        std::fs::write(place.home.default().drafts(), "in the way").unwrap();
    });
    assert!(matches!(post(&place, Ok(marked())), Err(TextProblem::Held(_))));
    let place = Place::new(Provider::Github);
    place.drafts.disconnect(&place.account).unwrap();
    assert_eq!(post(&place, Ok(marked())), Err(TextProblem::Held(DISCONNECTED)));
}

#[test]
fn a_check_needs_a_comment_that_was_sent() {
    let place = Place::new(Provider::Jira);
    let check = |place: &Place| {
        let Place { account, drafts, permit, issue, .. } = place;
        account.check_comment_with(drafts, permit, issue, |_| panic!("asked"))
    };
    assert_eq!(check(&place), Err(NOT_WAITING));
    let Place { drafts, permit, issue, .. } = &place;
    drafts.put(permit, issue, "Hello", None, Turn::next()).unwrap();
    assert_eq!(check(&place), Err(NOT_WAITING));
}

#[test]
fn text_that_no_provider_takes_is_not_sent() {
    let (github, jira) = (Provider::Github, Provider::Jira);
    for (provider, text, problem) in [
        (github, "a\0".to_owned(), Some(TextProblem::Invalid)),
        (github, "x".repeat(65_536), None),
        (github, "🙂".repeat(65_536), None),
        (github, "x".repeat(65_537), Some(TextProblem::TooLong)),
        (jira, "x".repeat(32_767), None),
        (jira, "x".repeat(32_768), Some(TextProblem::TooLong)),
        (jira, "🙂".repeat(16_383), None),
        (jira, "🙂".repeat(16_384), Some(TextProblem::TooLong)),
    ] {
        let place = Place::new(provider);
        let mut sent = false;
        let saved = place.account.save_description_with(&place.issue, "", &text, false, |_| {
            sent = true;
            Ok(data(json!({"text": text})))
        });
        assert_eq!((saved.err(), sent), (problem, sent));
        let is_allowed = sent;
        let (outcome, asked) = place.send(&text, Ok(data(json!({"added": "99"}))));
        assert_eq!((outcome.is_ok(), asked.len()), (is_allowed, if is_allowed { 2 } else { 0 }));
    }
    let place = Place::new(github);
    for blank in ["", " \n\t "] {
        assert_eq!(place.send(blank, Ok(Value::Null)), (Err(TextProblem::Invalid), vec![]));
    }
    assert_eq!(place.save("Old", "", data(json!({"text": ""}))), Ok("".into()));
}

#[test]
fn a_description_is_saved_only_if_the_provider_has_it() {
    for place in Place::both() {
        let has = |text: &str| data(json!({"text": text}));
        assert_eq!(place.save("Old", "New", has("New")), Ok("New".into()));
        assert_eq!(place.save("Old", "a\nb", has("a\r\nb\r\n")), Ok("a\r\nb\r\n".into()));
        assert_eq!(place.save("Old", "New", has("Old\n")), Err(TextProblem::Retry));
        let theirs = Err(TextProblem::Conflict("Theirs".into()));
        assert_eq!(place.save("Old", "New", has("Theirs")), theirs);
        let formatted = data(json!({"text": null}));
        assert_eq!(place.save("Old", "New", formatted), Err(TextProblem::Formatted));
        for wrong in [Value::Null, json!({}), json!({"text": 1}), json!({"text": "New", "x": 1})] {
            assert_eq!(place.save("Old", "New", data(wrong)), Err(TextProblem::Unknown));
        }
    }
}

#[test]
fn descriptions_are_asked_for_and_checked() {
    let place = Place::new(Provider::Jira);
    let Place { account, issue, .. } = &place;
    let read = |reply: Value| account.read_description_with(issue, |_| Ok(reply));
    assert_eq!(read(data(json!({"text": "a\n\nb"}))), Ok(Some("a\n\nb".into())));
    assert_eq!(read(data(json!({"text": null}))), Ok(None));
    assert_eq!(read(error("unavailable")), Err(UNAVAILABLE));
    for wrong in [Value::Null, json!({}), json!({"text": 1}), json!({"text": "a", "x": 1})] {
        assert!(read(data(wrong)).is_err());
    }
    let mut asked = vec![];
    let _ = account.read_description_with(issue, |message| {
        asked.push(message.clone());
        Err("lost")
    });
    for check_only in [false, true] {
        let lost = account.save_description_with(issue, "Old", "New", check_only, |message| {
            asked.push(message.clone());
            Err("lost")
        });
        assert_eq!(lost, Err(TextProblem::Unknown));
    }
    let about = json!({"account": account.credentials, "key": "ABC-1", "id": "42"});
    let with = |more: Value| {
        let mut message = about.clone();
        message.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        message
    };
    let save = |check_only: bool| {
        with(json!({
            "action": "save-description", "original": "Old", "value": "New",
            "checkOnly": check_only,
        }))
    };
    assert_eq!(asked, [with(json!({"action": "description"})), save(false), save(true)]);
}

#[test]
fn a_failed_description_says_whether_anything_was_sent() {
    for (reason, saving, checking) in [
        ("denied", TextProblem::Denied, TextProblem::Unchecked(DENIED)),
        ("expired", TextProblem::Denied, TextProblem::Unchecked(EXPIRED)),
        ("unavailable", TextProblem::Unavailable, TextProblem::Unknown),
        ("refused", TextProblem::Refused, TextProblem::Unknown),
        ("offline", TextProblem::Retry, TextProblem::Unchecked(OFFLINE)),
        ("limited", TextProblem::Retry, TextProblem::Unchecked(LIMITED)),
        ("gone", TextProblem::Unknown, TextProblem::Unchecked(GONE)),
        ("unknown", TextProblem::Unknown, TextProblem::Unknown),
        ("something new", TextProblem::Unknown, TextProblem::Unknown),
    ] {
        for (check_only, problem) in [(false, saving), (true, checking)] {
            let Place { account, issue, .. } = &Place::new(Provider::Github);
            let failed = account
                .save_description_with(issue, "Old", "New", check_only, |_| Ok(error(reason)));
            assert_eq!(failed, Err(problem), "{reason}");
        }
    }
}

#[test]
fn a_provider_pause_holds_text() {
    let place = Place::new(Provider::Github);
    let paused = json!({"ok": false, "error": "unknown", "pause": {"wait": 240_000}});
    assert_eq!(place.send("Hello", Ok(paused)).0, Err(TextProblem::Unknown));
    let told = "GitHub asked Canopy to slow down. Try again in 4 minutes.";
    let Place { account, drafts, permit, issue, .. } = &place;
    let nothing = |_: &Value| -> Check<Value> { panic!("sent") };
    let send = account.send_comment_with(drafts, permit, issue, "Hello", nothing);
    assert_eq!(send, Err(TextProblem::Held(told)));
    assert_eq!(account.check_comment_with(drafts, permit, issue, nothing), Err(told));
    assert_eq!(account.read_description_with(issue, nothing), Err(LIMITED));
    for (check_only, problem) in
        [(false, TextProblem::Held(told)), (true, TextProblem::Unchecked(told))]
    {
        let save = account.save_description_with(issue, "Old", "New", check_only, nothing);
        assert_eq!(save, Err(problem));
    }
    assert_eq!(place.sent(), Some(true));
}

#[test]
fn nothing_is_asked_about_issues_of_another_account() {
    for kind in 0..4 {
        let mut place = Place::new(Provider::Github);
        assert_eq!(place.send("Hello", Err("lost")).0, Err(TextProblem::Unknown));
        match kind {
            0 => place.account.temporary = true,
            1 => place.issue.identity.project.connection.account = "owner:other",
            2 => place.issue.identity.project.name = "owner/other",
            _ => place.issue.key = "other/repository#1".into(),
        }
        let Place { account, drafts, permit, issue, .. } = &place;
        let nothing = |_: &Value| -> Check<Value> { panic!("sent {kind}") };
        assert_eq!(account.read_description_with(issue, nothing), Err(DENIED));
        let save = account.save_description_with(issue, "Old", "New", false, nothing);
        assert_eq!(save, Err(TextProblem::Denied));
        let send = account.send_comment_with(drafts, permit, issue, "Hello", nothing);
        assert_eq!(send, Err(TextProblem::Denied));
        assert_eq!(account.check_comment_with(drafts, permit, issue, nothing), Err(DENIED));
    }
}
