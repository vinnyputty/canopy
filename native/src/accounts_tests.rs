use super::*;

pub(super) fn github(id: &str, owner: &str, temporary: bool) -> Account {
    Account {
        credentials: Credentials {
            provider: "github".into(),
            repositories: vec![format!("{owner}/repository")],
            token: format!("synthetic-{id}"),
            ..Credentials::default()
        },
        id: id.into(),
        label: format!("Synthetic {id}"),
        temporary,
        limit: Default::default(),
        stop: Default::default(),
    }
}

pub(super) fn jira(id: &str, site: &str) -> Account {
    Account {
        credentials: Credentials {
            provider: "jira".into(),
            site: site.into(),
            email: "synthetic@example.invalid".into(),
            token: "synthetic-jira-token".into(),
            ..Credentials::default()
        },
        id: id.into(),
        label: "Synthetic Jira".into(),
        temporary: false,
        limit: Default::default(),
        stop: Default::default(),
    }
}

fn encoded(accounts: &[Account]) -> Vec<u8> {
    serde_json::to_vec(accounts).unwrap()
}

#[test]
fn decode_refuses_corrupt_invalid_and_duplicate_accounts() {
    assert!(Book::decode(None).unwrap().entries.is_empty());
    for bytes in [
        b"".to_vec(),
        b"{}".to_vec(),
        b"null".to_vec(),
        b"[".to_vec(),
    ] {
        assert!(Book::decode(Some(bytes)).is_err());
    }
    let account = github("one", "owner", false);
    assert!(Book::decode(Some(encoded(&[account.clone(), account.clone()]))).is_err());
    for field in ["id", "label", "token", "unknown"] {
        let mut value = serde_json::to_value(&account).unwrap();
        match field {
            "token" => value["credentials"]["token"] = json!(""),
            "unknown" => value["unknown"] = json!(true),
            _ => value[field] = json!(""),
        }
        assert!(Book::decode(Some(serde_json::to_vec(&vec![value]).unwrap())).is_err());
    }
}

#[test]
fn failed_storage_preserves_current_book() {
    let bytes = encoded(&[github("one", "owner", false)]);
    let current = Book::decode(Some(bytes.clone())).unwrap();
    let mut candidate = current.clone();
    candidate.put(github("two", "other", false), None).unwrap();
    assert!(
        candidate
            .commit(|previous, next| {
                assert_eq!(previous, Some(bytes.as_slice()));
                assert_eq!(
                    serde_json::from_slice::<Vec<Account>>(next.unwrap())
                        .unwrap()
                        .len(),
                    2
                );
                Err("synthetic storage failure")
            })
            .is_err()
    );
    assert_eq!(current.entries.len(), 1);
    assert_eq!(current.entries[0].id, "one");
    assert_eq!(current.original, Some(bytes));
}

#[test]
fn identities_are_scoped_and_session_tokens_never_persist() {
    let mut book = Book::default();
    book.put(github("same", "first", false), None).unwrap();
    book.put(github("same", "second", false), None).unwrap();
    book.put(github("temporary", "first", true), None).unwrap();
    book.put(jira("same", "first.atlassian.net"), None).unwrap();
    book.put(jira("same", "second.atlassian.net"), None)
        .unwrap();
    assert!(book.put(github("same", "FIRST", false), None).is_err());
    let book = book
        .commit(|previous, next| {
            assert!(previous.is_none());
            let bytes = next.unwrap();
            assert!(!String::from_utf8_lossy(bytes).contains("synthetic-temporary"));
            let persisted: Vec<Account> = serde_json::from_slice(bytes).unwrap();
            assert_eq!(persisted.len(), 4);
            assert!(persisted.iter().all(|a| !a.temporary));
            Ok(())
        })
        .unwrap();
    assert_eq!(book.entries.len(), 5);
}

#[test]
fn reconnect_requires_same_identity_provider_scope_and_storage_mode() {
    let mut book = Book::default();
    book.put(github("one", "owner", false), None).unwrap();
    for candidate in [
        github("two", "owner", false),
        github("one", "other", false),
        github("one", "owner", true),
        jira("one", "owner.atlassian.net"),
    ] {
        assert!(book.put(candidate, Some(0)).is_err());
        assert_eq!(book.entries[0].credentials.token, "synthetic-one");
    }
    assert!(book.put(github("one", "owner", false), Some(99)).is_err());
    let mut replacement = github("one", "OWNER", false);
    replacement.credentials.token = "synthetic-refreshed".into();
    assert_eq!(book.put(replacement, Some(0)).unwrap(), 0);
    assert_eq!(book.entries[0].credentials.token, "synthetic-refreshed");
    book.put(jira("one", "first.atlassian.net"), None).unwrap();
    assert!(
        book.put(jira("one", "second.atlassian.net"), Some(1))
            .is_err()
    );
}

#[test]
fn disconnect_preserves_others_and_deletes_last_saved_blob() {
    let bytes = encoded(&[github("one", "owner", false), github("two", "other", false)]);
    let mut book = Book::decode(Some(bytes.clone())).unwrap();
    book.entries.remove(0);
    let mut book = book
        .commit(|previous, next| {
            assert_eq!(previous, Some(bytes.as_slice()));
            let remaining: Vec<Account> = serde_json::from_slice(next.unwrap()).unwrap();
            assert_eq!(remaining.len(), 1);
            assert_eq!(remaining[0].id, "two");
            Ok(())
        })
        .unwrap();
    let previous = book.original.clone();
    book.entries.remove(0);
    book.put(github("temporary", "owner", true), None).unwrap();
    let book = book
        .commit(|old, next| {
            assert_eq!(old, previous.as_deref());
            assert!(next.is_none());
            Ok(())
        })
        .unwrap();
    assert!(book.original.is_none());
    assert_eq!(book.entries.len(), 1);
}

#[test]
fn credentials_validate_tokens_repositories_and_jira_site() {
    let base = github("one", "owner", false).credentials;
    assert!(base.validate().is_ok());
    for token in [
        "".into(),
        "has space".into(),
        "has\nnewline".into(),
        "x".repeat(16385),
    ] {
        let mut c = base.clone();
        c.token = token;
        assert!(c.validate().is_err());
    }
    for repositories in [
        vec![],
        vec!["owner/repo".into(), "other/repo".into()],
        vec!["owner/../repo".into()],
        vec!["owner/repo".into(); 101],
    ] {
        let mut c = base.clone();
        c.repositories = repositories;
        assert!(c.validate().is_err());
    }
    let base = jira("one", "synthetic.atlassian.net").credentials;
    assert!(base.validate().is_ok());
    for site in [
        "https://synthetic.atlassian.net",
        "synthetic.example.net",
        "a.b.atlassian.net",
        "synthetic.atlassian.net/browse",
    ] {
        let mut c = base.clone();
        c.site = site.into();
        assert!(c.validate().is_err());
    }
    let mut c = base;
    c.email = "invalid".into();
    assert!(c.validate().is_err());
}

pub(super) fn title_issue() -> crate::model::Issue {
    let mut issue = crate::model::ALL[0].clone();
    issue.key = "owner/repository#1".into();
    issue.identity.native_id = "42".into();
    issue.identity.project = crate::model::Project {
        connection: crate::model::Connection {
            provider: Provider::Github,
            account: "owner:one",
        },
        name: "owner/repository",
    };
    issue
}

#[test]
fn title_reply_classification_and_read_only_retry_contract() {
    let account = github("one", "owner", false);
    let issue = title_issue();
    for check_only in [false, true] {
        let or_unchecked = |problem, reason: Option<_>| {
            Err(match reason {
                _ if !check_only => problem,
                Some(reason) => Problem::Unchecked(reason),
                None => Problem::Unknown,
            })
        };
        for (reply, expected) in [
            (json!({"ok":true,"data":"New"}), Ok(())),
            (json!({"ok":true,"data":"Old"}), Err(Problem::Retry)),
            (
                json!({"ok":true,"data":"Other"}),
                Err(Problem::Conflict("Other".into())),
            ),
            (json!({"ok":true,"data":null}), Err(Problem::Unknown)),
            (json!({"ok":false,"error":"denied"}), or_unchecked(Problem::Denied, Some(DENIED))),
            (json!({"ok":false,"error":"expired"}), or_unchecked(Problem::Denied, Some(EXPIRED))),
            (json!({"ok":false,"error":"invalid"}), or_unchecked(Problem::Invalid, None)),
            (json!({"ok":false,"error":"offline"}), or_unchecked(Problem::Unknown, Some(OFFLINE))),
            (json!({"ok":false,"error":"unknown"}), Err(Problem::Unknown)),
        ] {
            assert_eq!(
                account.edit_with(&issue, "Old", "New", check_only, |message| {
                    assert_eq!(message["action"], "title");
                    assert_eq!(message["id"], "42");
                    assert_eq!(message["original"], "Old");
                    assert_eq!(message["value"], "New");
                    assert_eq!(message["checkOnly"], check_only);
                    Ok(reply)
                }),
                expected
            );
        }
    }
    assert_eq!(
        account.edit_with(&issue, "Old", "New", false, |_| Err("synthetic timeout")),
        Err(Problem::Unknown)
    );
}

#[test]
fn title_guards_refuse_before_transport() {
    let account = github("one", "owner", false);
    let issue = title_issue();
    for value in ["", " ", "bad\nvalue"] {
        assert_eq!(
            account.edit_with(&issue, "Old", value, false, |_| panic!("transport called")),
            Err(Problem::Invalid)
        );
    }
    for kind in 0..6 {
        let mut account = account.clone();
        let mut issue = issue.clone();
        match kind {
            0 => account.temporary = true,
            1 => account.credentials.token.clear(),
            2 => issue.identity.project.connection.account = "owner:other",
            3 => issue.identity.project.name = "owner/other",
            4 => {
                issue.key = "owner/other#1".into();
                issue.identity.project.name = "owner/other";
            }
            _ => issue.identity.project.connection.provider = Provider::Jira,
        }
        assert_eq!(
            account.edit_with(&issue, "Old", "New", false, |_| panic!("transport called")),
            Err(Problem::Denied)
        );
    }
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds)
}

#[test]
fn a_provider_pause_stops_requests_for_that_account_only() {
    let now: fn() -> SystemTime = || at(0);
    for (response, until) in [
        (json!({"ok": false, "error": "limited", "pause": {"wait": 90_000}}), 90),
        (json!({"ok": true, "data": 1, "pause": {"wait": 90_000}}), 90),
        // Without a usable time from the provider the app picks its own.
        (json!({"ok": false, "error": "limited", "pause": {"wait": null}}), 30),
        (json!({"ok": false, "error": "limited", "pause": {"wait": "soon"}}), 30),
        (json!({"ok": false, "error": "limited", "pause": {"wait": -5}}), 30),
        (json!({"ok": false, "error": "limited", "pause": {"wait": 1e300}}), 30),
    ] {
        let limit = Limit::default();
        let data = request(&limit, now, &json!({}), |_| Ok(response.clone()));
        assert_eq!(data.is_ok(), response["ok"] == true);
        assert_eq!(limit.until(at(0)), Some(at(until)), "{response}");
        let refused = request(&limit, now, &json!({}), |_| panic!("sent during a pause"));
        assert_eq!(refused, Err(LIMITED));
        assert!(!limit.signed_out());
        assert!(request(&Limit::default(), now, &json!({}), |_| Ok(json!({"ok": true}))).is_ok());
    }
    // The app's own reading limits are no reason to stop.
    let limit = Limit::default();
    let answer = json!({"ok": false, "error": "limited"});
    assert_eq!(request(&limit, now, &json!({}), |_| Ok(answer)), Err(LIMITED));
    assert_eq!(limit.until(at(0)), None);
}

#[test]
fn an_expired_sign_in_is_remembered_until_an_answer_arrives() {
    let limit = Limit::default();
    let send = |response| request(&limit, SystemTime::now, &json!({}), |_| response);
    let expired = Ok(json!({"ok": false, "error": "expired"}));
    assert_eq!(send(expired), Err(EXPIRED));
    assert_eq!(send(Ok(json!({"ok": false, "error": "gone"}))), Err(GONE));
    assert!(limit.signed_out());
    assert_eq!(send(Err("Reader unavailable")), Err("Reader unavailable"));
    assert_eq!(send(Ok(json!({"ok": false, "error": "offline"}))), Err(OFFLINE));
    assert!(limit.signed_out());
    assert!(send(Ok(json!({"ok": true, "data": 1}))).is_ok());
    assert!(!limit.signed_out());
}

#[test]
fn a_title_is_not_sent_during_a_pause() {
    let account = github("one", "owner", false);
    let issue = title_issue();
    let paused = json!({"ok": false, "error": "unknown", "pause": {"wait": null}});
    let sent = account.edit_with(&issue, "Old", "New", false, |_| Ok(paused));
    assert_eq!(sent, Err(Problem::Unknown));
    assert!(account.limit.until(SystemTime::now()).is_some());
    let told = "GitHub asked Canopy to slow down. Try again in less than a minute.";
    for (check_only, expected) in [(false, Problem::Held(told)), (true, Problem::Unchecked(told))] {
        let refused =
            account.edit_with(&issue, "Old", "New", check_only, |_| panic!("sent during a pause"));
        assert_eq!(refused, Err(expected));
    }
}

#[test]
fn a_reader_that_stopped_is_started_again() {
    // Answers one request and exits.
    let mut worker = Worker::new(|| {
        let script = "read -r line; printf '{\"pid\":%s}\\n' $$";
        Reader::launch("/bin/sh", &["-c".into(), script.into()])
    }, Stop::default());
    let first = worker.exchange(&json!({})).unwrap();
    assert!(worker.exchange(&json!({})).is_err());
    let second = worker.exchange(&json!({})).unwrap();
    assert!(first["pid"].is_u64() && first != second);
}

#[test]
fn stopping_ends_the_read_that_is_under_way_and_starts_no_other() {
    // Answers only once its input is closed.
    let start = || {
        let script = "read -r line; echo asked >&2; read -r more; echo '{\"ok\":false}'";
        Reader::launch("/bin/sh", &["-c".into(), script.into()])
    };
    let stop = Stop::default();
    let mut worker = Worker::new(start, stop.clone());
    let begun = std::time::Instant::now();
    let read = std::thread::spawn(move || (worker.exchange(&json!({})), worker));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!read.is_finished());
    stop.end();
    let (answer, mut worker) = read.join().unwrap();
    assert_eq!(answer, Ok(json!({"ok": false})));
    assert!(begun.elapsed() < Duration::from_secs(5));
    assert_eq!(worker.exchange(&json!({})), Err("This read was stopped."));
    let mut late = Worker::new(start, stop);
    assert_eq!(late.exchange(&json!({})), Err("This read was stopped."));
}

#[test]
fn each_address_has_an_answer_of_its_own() {
    let data = json!([{"data": [1]}, {"error": "denied"}, {"data": null}, {"error": "offline"}]);
    assert_eq!(
        answers(data).unwrap(),
        [Ok(json!([1])), Err(DENIED), Ok(Value::Null), Err(OFFLINE)]
    );
    assert!(answers(json!({"data": []})).is_err());
}

#[test]
fn every_reader_of_an_account_waits_for_the_same_minute() {
    let account = github("one", "owner", false);
    let copy = account.clone();
    drop(account.limit.reads(850, Instant::now()));
    // A followed link or Next tasks has a reader of its own.
    let read = std::thread::spawn(move || {
        let session = copy.connect("owner/repository#1").unwrap().0;
        session.read().err()
    });
    std::thread::sleep(Duration::from_millis(200));
    assert!(!read.is_finished());
    let begun = Instant::now();
    account.stop.end();
    assert_eq!(read.join().unwrap(), Some("This read was stopped."));
    assert!(begun.elapsed() < Duration::from_secs(5));

    let stop = Stop::default();
    assert!(room(&Limit::default(), &stop, 60).is_ok());
    // Nobody waits for room while the provider wants no reads at all.
    account.limit.refused(SystemTime::now(), None);
    assert_eq!(room(&account.limit, &stop, 60).err(), Some(LIMITED));
}
