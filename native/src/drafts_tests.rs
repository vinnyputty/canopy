use super::*;
use crate::{accounts::Credentials, profile::tests::Home};
use serde_json::json;
use std::os::unix::fs::PermissionsExt;

pub(crate) fn account(name: &str) -> Account {
    Account {
        credentials: Credentials {
            provider: "jira".into(),
            site: format!("{name}.atlassian.net"),
            email: "private@example.invalid".into(),
            token: "private-token".into(),
            ..Default::default()
        },
        id: "7".into(),
        label: "Sam".into(),
        temporary: false,
        limit: Default::default(),
        stop: Default::default(),
    }
}

fn issue(native_id: &str) -> Issue {
    let mut issue = crate::model::ALL[0].clone();
    issue.key = "TEAM-1".into();
    issue.identity.native_id = native_id.into();
    issue
}

fn mark() -> Mark {
    Mark {
        time: 1_800_000_000_000,
        seen: vec!["12".into()],
    }
}

fn comment(text: &str, sent: Option<Mark>) -> Check<Option<Draft>> {
    let text = text.into();
    Ok(Some(Draft::Comment { text, sent }))
}

struct Disk {
    home: Home,
    drafts: Drafts,
    permit: Permit,
    issue: Issue,
}

impl Disk {
    fn new() -> Self {
        let home = Home::new();
        let drafts = Drafts::new(&home.default());
        Self {
            permit: drafts.permit(&account("one")).unwrap(),
            drafts,
            home,
            issue: issue("42"),
        }
    }
    /// The same files after the app was started again.
    fn restarted(&self) -> Drafts {
        Drafts::new(&self.home.default())
    }
    fn type_at(&self, text: &str, turn: Turn) -> Check<()> {
        self.drafts.put(&self.permit, &self.issue, text, None, turn)
    }
    fn type_comment(&self, text: &str) -> Check<()> {
        self.type_at(text, Turn::next())
    }
    fn begin(&self, text: &str) -> Check<()> {
        self.drafts.begin(&self.permit, &self.issue, text, &mark(), Turn::next())
    }
    fn not_sent(&self) -> Check<()> {
        self.drafts.not_sent(&self.permit, &self.issue, Turn::next())
    }
    fn get(&self, kind: Kind) -> Check<Option<Draft>> {
        self.drafts.get(&self.permit, &self.issue, kind)
    }
    fn remove(&self, kind: Kind, turn: Turn) -> Check<()> {
        self.drafts.remove(&self.permit, &self.issue, kind, turn)
    }
    fn files(&self) -> Vec<PathBuf> {
        let entries = |folder: &Path| fs::read_dir(folder).into_iter().flatten().flatten();
        let mut files: Vec<_> = entries(&self.home.default().drafts())
            .flat_map(|account| entries(&account.path()))
            .map(|file| file.path())
            .collect();
        files.sort();
        files
    }
}

#[test]
fn each_account_issue_and_kind_has_its_own_draft() {
    let disk = Disk::new();
    assert_eq!(disk.get(Kind::Comment), Ok(None));
    disk.type_comment("One\n\n  two 🙂\r\n").unwrap();
    let (other, elsewhere) = (issue("43"), disk.drafts.permit(&account("two")).unwrap());
    let put = |permit: &Permit, issue: &Issue, text: &str, base: Option<&str>| {
        disk.drafts.put(permit, issue, text, base, Turn::next()).unwrap()
    };
    put(&disk.permit, &disk.issue, "New", Some("Old"));
    put(&disk.permit, &other, "Other", None);
    put(&elsewhere, &disk.issue, "Elsewhere", None);
    assert_eq!(disk.files().len(), 4);

    let again = disk.restarted();
    let get = |account_name: &str, issue: &Issue, kind| {
        again.get(&again.permit(&account(account_name)).unwrap(), issue, kind)
    };
    assert_eq!(get("one", &disk.issue, Kind::Comment), comment("One\n\n  two 🙂\r\n", None));
    let (text, base) = ("New".into(), "Old".into());
    let description = Ok(Some(Draft::Description { text, base }));
    assert_eq!(get("one", &disk.issue, Kind::Description), description);
    assert_eq!(get("one", &other, Kind::Comment), comment("Other", None));
    assert_eq!(get("one", &other, Kind::Description), Ok(None));
    assert_eq!(get("two", &disk.issue, Kind::Comment), comment("Elsewhere", None));

    disk.remove(Kind::Comment, Turn::next()).unwrap();
    disk.remove(Kind::Comment, Turn::next()).unwrap();
    assert_eq!(disk.get(Kind::Comment), Ok(None));
    assert_eq!(disk.get(Kind::Description), description);
}

#[test]
fn a_draft_is_private_and_has_no_token() {
    let disk = Disk::new();
    disk.begin("Hello").unwrap();
    let file = &disk.files()[0];
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(file), 0o600);
    assert_eq!(mode(file.parent().unwrap()), 0o700);
    assert_eq!(mode(&disk.home.default().drafts()), 0o700);
    let saved: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(
        saved,
        json!({
            "version": 1,
            "account": "jira:one.atlassian.net:7",
            "issue": "42",
            "key": "TEAM-1",
            "draft": {
                "kind": "comment",
                "text": "Hello",
                "sent": {"time": 1_800_000_000_000_u64, "seen": ["12"]},
            },
        })
    );
    let session = Account {
        temporary: true,
        ..account("one")
    };
    assert!(disk.drafts.permit(&session).is_none());
}

#[test]
fn late_saves_change_nothing() {
    let disk = Disk::new();
    let [first, second, third, fourth] = [(); 4].map(|()| Turn::next());
    disk.type_at("Second", second).unwrap();
    disk.type_at("First", first).unwrap();
    assert_eq!(disk.get(Kind::Comment), comment("Second", None));
    disk.remove(Kind::Comment, first).unwrap();
    assert_eq!(disk.get(Kind::Comment), comment("Second", None));
    disk.remove(Kind::Comment, fourth).unwrap();
    disk.type_at("Third", third).unwrap();
    assert_eq!(disk.get(Kind::Comment), Ok(None));
    disk.type_comment("Fifth").unwrap();
    assert_eq!(disk.get(Kind::Comment), comment("Fifth", None));

    let typed = Turn::next();
    disk.begin("Sent").unwrap();
    disk.type_at("Typed before", typed).unwrap();
    let meanwhile = Turn::next();
    disk.not_sent().unwrap();
    disk.type_at("Typed before", typed).unwrap();
    disk.type_at("Typed meanwhile", meanwhile).unwrap();
    assert_eq!(disk.get(Kind::Comment), comment("Sent", None));
}

#[test]
fn a_late_note_changes_nothing_newer() {
    let disk = Disk::new();
    let Disk { drafts, permit, issue, .. } = &disk;
    let [early, late] = [(); 2].map(|()| Turn::next());
    disk.type_at("Newer", late).unwrap();
    assert_eq!(drafts.begin(permit, issue, "Older", &mark(), early), Err(NOT_SAVED));
    assert_eq!(disk.get(Kind::Comment), comment("Newer", None));
    disk.begin("Sent").unwrap();
    drafts.not_sent(permit, issue, early).unwrap();
    assert_eq!(disk.get(Kind::Comment), comment("Sent", Some(mark())));
    let settled = Turn::next();
    let typed = Turn::next();
    drafts.not_sent(permit, issue, settled).unwrap();
    disk.type_at("Typed since", typed).unwrap();
    assert_eq!(disk.get(Kind::Comment), comment("Typed since", None));
}

#[test]
fn a_disk_that_takes_too_long_is_not_waited_for() {
    let short = Duration::from_millis(100);
    let drafts = Disk::new().drafts.hurried(short);
    let (tell, told) = mpsc::channel();
    let undo = |tell: mpsc::Sender<i32>| move |_: &Drafts, done| tell.send(done).unwrap();
    assert_eq!(drafts.in_time(|_| 1, undo(tell.clone())), Some(1));
    let late = move |_: &Drafts| {
        thread::sleep(short * 3);
        2
    };
    assert_eq!(drafts.in_time(late, undo(tell)), None);
    assert_eq!(told.iter().collect::<Vec<_>>(), [2]);
}

#[test]
fn a_draft_goes_with_what_a_crash_left_of_it() {
    let disk = Disk::new();
    let half = || {
        disk.type_comment("Hello").unwrap();
        let half = disk.files()[0].with_extension("tmp");
        fs::write(&half, "Hel").unwrap();
        half
    };
    half();
    disk.remove(Kind::Comment, Turn::next()).unwrap();
    assert_eq!(disk.files(), [PathBuf::new(); 0]);
    let stays = half();
    fs::remove_file(&stays).unwrap();
    fs::create_dir(&stays).unwrap();
    let told = disk.remove(Kind::Comment, Turn::next()).unwrap_err();
    assert!(told.contains(stays.to_str().unwrap()), "{told}");
}

#[test]
fn a_comment_that_may_have_been_sent_stays_as_it_is() {
    let disk = Disk::new();
    disk.type_comment("Hel").unwrap();
    disk.begin("Hello").unwrap();
    for drafts in [disk.drafts.clone(), disk.restarted()] {
        let (permit, issue) = (&drafts.permit(&account("one")).unwrap(), &disk.issue);
        let put = |text, base| drafts.put(permit, issue, text, base, Turn::next());
        assert_eq!(put("Hello again", None), Err(SENT));
        assert_eq!(drafts.begin(permit, issue, "Hello", &mark(), Turn::next()), Err(SENT));
        assert_eq!(put("New", Some("Old")), Ok(()));
        let saved = drafts.get(permit, issue, Kind::Comment);
        assert_eq!(saved, comment("Hello", Some(mark())));
    }
    disk.not_sent().unwrap();
    assert_eq!(disk.get(Kind::Comment), comment("Hello", None));
    disk.begin("Hello").unwrap();
    disk.remove(Kind::Comment, Turn::next()).unwrap();
    disk.not_sent().unwrap();
    assert_eq!(disk.get(Kind::Comment), Ok(None));
}

#[test]
fn a_file_that_cannot_be_used_is_refused_and_left_alone() {
    let disk = Disk::new();
    disk.type_comment("Hello").unwrap();
    let file = disk.files()[0].clone();
    let good: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let with = |pointer: &str, value: Value| {
        let mut changed = good.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        changed.to_string()
    };
    let more = |pointer: &str| {
        let mut changed = good.clone();
        changed.pointer_mut(pointer).unwrap()["new"] = json!(1);
        changed.to_string()
    };
    let half = good.to_string();
    let damaged = [
        String::new(),
        half[..half.len() / 2].into(),
        "[]".into(),
        with("/version", json!(0)),
        with("/version", json!("1")),
        with("/account", json!("jira:two.atlassian.net:7")),
        with("/issue", json!("43")),
        with("/draft", json!({"kind": "description", "text": "a", "base": "b"})),
        with("/draft/kind", json!("reply")),
        with("/draft/text", json!(null)),
        with("/draft/sent", json!({"time": 1})),
        more(""),
        more("/draft"),
        format!("{good}{}", " ".repeat(LARGEST as usize)),
    ];
    let newer = [with("/version", json!(2)), json!({"version": 9}).to_string()];
    for (contents, is_newer) in damaged
        .iter()
        .map(|contents| (contents, false))
        .chain(newer.iter().map(|contents| (contents, true)))
    {
        fs::write(&file, contents).unwrap();
        for result in [
            disk.get(Kind::Comment).map(|_| ()),
            disk.type_comment("Again"),
            disk.begin("Again"),
            disk.not_sent(),
        ] {
            let reason = result.expect_err(&format!("{contents:.90}"));
            assert_eq!(reason == NEWER, is_newer, "{contents:.90}");
            assert!(is_newer || reason.contains(file.to_str().unwrap()));
        }
        assert_eq!(&fs::read_to_string(&file).unwrap(), contents);
    }
    // Only a person's own decision deletes it.
    disk.remove(Kind::Comment, Turn::next()).unwrap();
    disk.type_comment("Again").unwrap();
    assert_eq!(disk.get(Kind::Comment), comment("Again", None));
}

#[test]
fn a_failed_save_keeps_the_last_draft() {
    let disk = Disk::new();
    disk.type_comment("Hello").unwrap();
    // As many characters as fit into neither provider, and still a draft.
    disk.type_comment(&"x".repeat(200_000)).unwrap();
    disk.type_comment("Hello").unwrap();
    let long = "x".repeat(LARGEST as usize);
    assert_eq!(disk.type_comment(&long), Err(TOO_LARGE));
    assert_eq!(disk.begin(&long), Err(TOO_LARGE));
    let folder = disk.files()[0].parent().unwrap().to_owned();
    let allow = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    assert_eq!(disk.type_comment("More"), Err(NOT_SAVED));
    assert_eq!(disk.begin("More"), Err(NOT_SAVED));
    let kept = disk.remove(Kind::Comment, Turn::next()).unwrap_err();
    assert!(kept.contains(disk.files()[0].to_str().unwrap()));
    allow(0o700);
    assert_eq!(disk.get(Kind::Comment), comment("Hello", None));
    assert_eq!(disk.files().len(), 1);
}

#[test]
fn disconnecting_deletes_the_drafts_and_stops_late_saves() {
    let disk = Disk::new();
    let (one, two) = (account("one"), account("two"));
    assert!(!disk.drafts.has_any(&one));
    disk.drafts.disconnect(&one).unwrap();
    let old = disk.permit.clone();
    let permit = disk.drafts.permit(&one).unwrap();
    let put = |permit: &Permit| disk.drafts.put(permit, &disk.issue, "Hello", None, Turn::next());
    put(&old).unwrap();
    assert!(!disk.drafts.has_any(&one));
    put(&permit).unwrap();
    put(&disk.drafts.permit(&two).unwrap()).unwrap();
    assert!(disk.drafts.has_any(&one) && disk.drafts.has_any(&two));
    // The old connection has no say in the new one's drafts.
    assert_eq!(disk.get(Kind::Comment), Ok(None));
    disk.remove(Kind::Comment, Turn::next()).unwrap();
    assert_eq!(disk.begin("Hello"), Err(DISCONNECTED));
    disk.drafts.begin(&permit, &disk.issue, "Hello", &mark(), Turn::next()).unwrap();
    disk.drafts.not_sent(&old, &disk.issue, Turn::next()).unwrap();
    let kept = disk.drafts.get(&permit, &disk.issue, Kind::Comment);
    assert_eq!(kept, comment("Hello", Some(mark())));

    disk.drafts.disconnect(&one).unwrap();
    assert!(!disk.drafts.has_any(&one) && disk.drafts.has_any(&two));
    let folder = disk.files()[0].parent().unwrap().to_owned();
    let allow = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    let left = disk.drafts.disconnect(&two).unwrap_err();
    allow(0o700);
    assert!(left.contains(folder.to_str().unwrap()));
}

#[test]
fn saves_at_the_same_time_leave_one_whole_draft() {
    let disk = Disk::new();
    let texts: Vec<String> = (0..8).map(|n| n.to_string().repeat(5000)).collect();
    std::thread::scope(|scope| {
        for text in &texts {
            let (drafts, disk) = (disk.drafts.clone(), &disk);
            scope.spawn(move || {
                for _ in 0..5 {
                    drafts.put(&disk.permit, &disk.issue, text, None, Turn::next()).unwrap();
                }
            });
        }
    });
    let Ok(Some(Draft::Comment { text, sent: None })) = disk.get(Kind::Comment) else {
        panic!("no draft")
    };
    assert!(texts.contains(&text));
    // Only one of two windows gets to send.
    let begun: Vec<_> = std::thread::scope(|scope| {
        let threads = [(); 4].map(|()| scope.spawn(|| disk.begin("Hello")));
        threads.map(|thread| thread.join().unwrap()).into()
    });
    assert_eq!(begun.iter().filter(|begun| begun.is_ok()).count(), 1);
}
