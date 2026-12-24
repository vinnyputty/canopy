use super::*;
use crate::{
    accounts::Credentials, live::jira_for, model::Gaps, profile::tests::Home,
};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;

fn account(name: &str) -> Account {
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

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds)
}

/// A root with two children, a grandchild under the second, and a link that leads outside.
fn page(account: &Account, root: &str, title: &str) -> Page {
    let (project, first) = root.split_once('-').unwrap();
    let first: usize = first.parse().unwrap();
    let row = |n: usize, parent: Option<usize>| {
        json!({
            "id": format!("{}", first + n), "key": format!("{project}-{}", first + n),
            "parent": parent.map(|p| format!("{project}-{}", first + p)),
            "title": format!("{title} {n}"), "status": "Active", "done": n == 3,
            "who": "Sam", "priority": "High",
            "body": "private description", "comments": ["private comment"],
        })
    };
    let mut rows = [row(0, None), row(2, Some(0)), row(1, Some(0)), row(3, Some(1))];
    rows[1]["links"] = json!([
        {"id": "900", "key": "FAR-1", "title": "Elsewhere", "label": "blocks", "direction": "outward", "done": false},
        {"id": null, "key": "FAR-2", "title": "", "label": "blocks", "direction": "outward", "done": null},
    ]);
    let rows = serde_json::from_value(json!(rows)).unwrap();
    jira_for(account.connection().account, rows).unwrap()
}

struct Disk {
    home: Home,
    trees: SavedTrees,
    account: Account,
}

impl Disk {
    fn new() -> Self {
        let home = Home::new();
        let profile = home.default();
        Self {
            trees: SavedTrees::new(&profile),
            home,
            account: account("one"),
        }
    }
    fn put(&self, root: &str) -> Check<()> {
        self.put_titled(root, "Harbor", at(0), true)
    }
    fn put_titled(&self, root: &str, title: &str, loaded: SystemTime, changed: bool) -> Check<()> {
        let permit = self.trees.permit(&self.account).unwrap();
        let page = page(&self.account, root, title);
        self.trees.put(&permit, &page, Turn::next(), loaded, changed)
    }
    fn get(&self, root: &str) -> Option<(Page, SystemTime)> {
        self.trees.get(&self.account, root)
    }
    fn folder(&self) -> PathBuf {
        self.home.default().trees()
    }
    fn files(&self) -> Vec<PathBuf> {
        let entries = |folder: &Path| fs::read_dir(folder).into_iter().flatten().flatten();
        entries(&self.folder())
            .flat_map(|account| entries(&account.path()))
            .map(|file| file.path())
            .collect()
    }
    fn change(&self, change: impl FnOnce(&mut Value)) {
        let path = &self.files()[0];
        let mut tree = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        change(&mut tree);
        fs::write(path, tree.to_string()).unwrap();
    }
}

#[test]
fn a_tree_comes_back_as_it_was_without_descriptions_comments_or_secrets() {
    let disk = Disk::new();
    assert!(disk.get("TEAM-10").is_none());
    disk.put("TEAM-10").unwrap();
    // A new process knows nothing about the files.
    let trees = SavedTrees::new(&disk.home.default());
    let (saved, loaded) = trees.get(&disk.account, "team-10").unwrap();
    assert_eq!(loaded, at(0));
    let live = page(&disk.account, "TEAM-10", "Harbor");
    assert_eq!(saved.rows().len(), 6);
    for (saved_row, live_row) in saved.rows().iter().zip(live.rows()) {
        assert_eq!(saved_row.relation, live_row.relation);
        assert_eq!(saved_row.depth, live_row.depth);
        let (mut found, expected) = (saved.issue(saved_row.id), live.issue(live_row.id));
        if live_row.relation.is_none() {
            assert_eq!(found.body, Description::NotSaved);
            assert_eq!(found.comments, Vec::<String>::new());
        }
        (found.body, found.comments) = (expected.body.clone(), expected.comments.clone());
        assert_eq!(found, expected);
    }
    assert_eq!(saved.completeness(), live.completeness());
    let text = fs::read_to_string(&disk.files()[0]).unwrap();
    assert!(text.contains("Harbor") && !text.contains("private"), "{text}");
    for (path, mode) in [
        (disk.folder(), 0o700),
        (disk.files()[0].parent().unwrap().into(), 0o700),
        (disk.files()[0].clone(), 0o600),
    ] {
        let found = fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(found & 0o777, mode);
    }
}

#[test]
fn a_file_that_cannot_be_trusted_counts_as_none_until_the_next_good_load() {
    let changes: [(&str, fn(&mut Value)); 9] = [
        ("later version", |tree| tree["version"] = json!(2)),
        ("another account", |tree| tree["account"] = json!("jira:two.atlassian.net:7")),
        ("another root", |tree| tree["root"] = json!("TEAM-99")),
        ("no issues", |tree| tree["issues"] = json!([])),
        ("another first issue", |tree| tree["issues"][0]["key"] = json!("TEAM-99")),
        ("root under another issue", |tree| tree["issues"][0]["parent"] = json!(4242)),
        ("missing parent", |tree| tree["issues"][3]["parent"] = json!(4242)),
        ("link from nowhere", |tree| tree["links"][0]["from"] = json!(4242)),
        ("impossible time", |tree| tree["loaded"] = json!(u64::MAX)),
    ];
    for (name, change) in changes {
        let disk = Disk::new();
        disk.put("TEAM-10").unwrap();
        disk.change(change);
        assert!(disk.get("TEAM-10").is_none(), "{name}");
        disk.put_titled("TEAM-10", "Lantern", at(1), true).unwrap();
        assert!(disk.get("TEAM-10").is_some(), "{name}");
    }
    let disk = Disk::new();
    disk.put("TEAM-10").unwrap();
    fs::write(&disk.files()[0], "{\"version\":1,").unwrap();
    assert!(disk.get("TEAM-10").is_none());
    // Valid, but larger than any file this app writes.
    disk.put_titled("TEAM-10", "Harbor", at(1), true).unwrap();
    let mut text = fs::read(&disk.files()[0]).unwrap();
    text.resize(LARGEST_TREE as usize + 1, b' ');
    fs::write(&disk.files()[0], &text).unwrap();
    assert!(disk.get("TEAM-10").is_none());
    text.pop();
    fs::write(&disk.files()[0], &text).unwrap();
    assert!(disk.get("TEAM-10").is_some());
}

#[test]
fn accounts_do_not_see_each_others_trees() {
    let mut disk = Disk::new();
    disk.put("TEAM-10").unwrap();
    disk.account = account("two");
    assert!(disk.get("TEAM-10").is_none());
    disk.put_titled("TEAM-10", "Lantern", at(0), true).unwrap();
    disk.account = account("one");
    let (page, _) = disk.get("TEAM-10").unwrap();
    assert_eq!(page.issue(page.root).title, "Harbor 0");
}

#[test]
fn session_only_accounts_save_nothing_and_read_nothing() {
    let mut disk = Disk::new();
    disk.put("TEAM-10").unwrap();
    disk.account.temporary = true;
    assert!(disk.trees.permit(&disk.account).is_none());
    assert!(disk.get("TEAM-10").is_none());
}

#[test]
fn unchanged_trees_are_written_again_only_to_keep_their_age_right() {
    let disk = Disk::new();
    let age = || disk.get("TEAM-10").unwrap().1;
    disk.put("TEAM-10").unwrap();
    disk.put_titled("TEAM-10", "Harbor", at(299), false).unwrap();
    assert_eq!(age(), at(0));
    disk.put_titled("TEAM-10", "Harbor", at(300), false).unwrap();
    assert_eq!(age(), at(300));
    let overtaken = Turn::next();
    disk.put_titled("TEAM-10", "Lantern", at(301), true).unwrap();
    assert_eq!(age(), at(301));
    // The read that began first ends last, and the clock was moved forward and back.
    let permit = disk.trees.permit(&disk.account).unwrap();
    let older = page(&disk.account, "TEAM-10", "Older");
    disk.trees.put(&permit, &older, overtaken, at(900), true).unwrap();
    assert_eq!(age(), at(301));
    disk.put_titled("TEAM-10", "Newer", at(200), true).unwrap();
    assert_eq!(age(), at(200));
}

#[test]
fn a_clock_that_was_fast_does_not_stop_later_saves() {
    let disk = Disk::new();
    for changed in [true, false] {
        disk.put_titled("TEAM-10", "Harbor", at(90_000), true).unwrap();
        disk.put_titled("TEAM-10", "Lantern", at(0), changed).unwrap();
        let (page, loaded) = disk.get("TEAM-10").unwrap();
        assert_eq!((page.issue(page.root).title.as_str(), loaded), ("Lantern 0", at(0)));
    }
}

#[test]
fn a_permit_does_not_wait_for_the_disk() {
    let disk = Disk::new();
    let _busy = disk.trees.files();
    let (send, permits) = std::sync::mpsc::channel();
    let (trees, account) = (disk.trees.clone(), disk.account.clone());
    std::thread::spawn(move || send.send(trees.permit(&account).is_some()));
    assert_eq!(permits.recv_timeout(Duration::from_secs(5)), Ok(true));
}

#[test]
fn a_failed_save_is_reported_and_tried_again() {
    let disk = Disk::new();
    disk.put("TEAM-10").unwrap();
    let folder = disk.files()[0].parent().unwrap().to_owned();
    let allow = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    let failed = disk.put_titled("TEAM-10", "Lantern", at(1), true);
    assert_eq!(failed, Err(NOT_SAVED));
    // The older tree is still whole.
    let title = || {
        let (page, _) = disk.get("TEAM-10").unwrap();
        page.issue(page.root).title
    };
    assert_eq!(title(), "Harbor 0");
    disk.put_titled("TEAM-10", "Harbor", at(1), true).unwrap_err();
    allow(0o700);
    // Nothing changed since, but what is on the disk is still the older tree.
    disk.put_titled("TEAM-10", "Lantern", at(2), false).unwrap();
    assert_eq!(title(), "Lantern 0");
}

#[test]
fn a_tree_that_is_too_large_leaves_no_older_copy() {
    let disk = Disk::new();
    disk.put("TEAM-10").unwrap();
    let title = "x".repeat(LARGEST_TREE as usize / 4);
    let failed = disk.put_titled("TEAM-10", &title, at(1), true);
    assert_eq!(failed, Err(TOO_LARGE));
    assert!(disk.files().is_empty());
}

#[test]
fn the_trees_used_longest_ago_make_room() {
    let disk = Disk::new();
    let root = |n: usize| format!("TEAM-{}", n * 10);
    let used = |n: usize, minutes: u64| {
        let path = disk.trees.files().path(&disk.account.name(), &root(n));
        let time = SystemTime::now() - Duration::from_secs(minutes * 60);
        File::open(path).unwrap().set_modified(time).unwrap();
    };
    for n in 1..=MOST_TREES {
        disk.put(&root(n)).unwrap();
        used(n, 100 - n as u64);
    }
    // Showing the oldest one makes the second the next to go.
    assert!(disk.get(&root(1)).is_some());
    disk.put(&root(33)).unwrap();
    assert_eq!(disk.files().len(), MOST_TREES);
    assert!(disk.get(&root(2)).is_none());
    assert!(disk.get(&root(1)).is_some() && disk.get(&root(33)).is_some());
    // Writing one that is there already needs no room.
    disk.put_titled(&root(33), "Lantern", at(1), true).unwrap();
    assert_eq!(disk.files().len(), MOST_TREES);

    let disk = Disk::new();
    let large = "x".repeat(LARGEST_TREE as usize / 5);
    for n in 1..=12 {
        disk.put_titled(&root(n), &large, at(0), true).unwrap();
    }
    let total: u64 = disk
        .files()
        .iter()
        .map(|file| fs::metadata(file).unwrap().len())
        .sum();
    assert!(total <= LARGEST_TOTAL && total > LARGEST_TOTAL - LARGEST_TREE);
    assert!(disk.get(&root(12)).is_some());
}

#[test]
fn disconnecting_deletes_the_account_and_stops_late_saves() {
    let mut disk = Disk::new();
    disk.put("TEAM-10").unwrap();
    let late = disk.trees.permit(&disk.account).unwrap();
    let one = disk.account.clone();
    disk.account = account("two");
    disk.put("TEAM-10").unwrap();
    disk.trees.disconnect(&one).unwrap();
    assert!(disk.trees.get(&one, "TEAM-10").is_none());
    let tree = page(&one, "TEAM-10", "Harbor");
    disk.trees.put(&late, &tree, Turn::next(), at(9), true).unwrap();
    assert!(disk.trees.get(&one, "TEAM-10").is_none());
    assert_eq!(disk.files().len(), 1);
    assert!(disk.get("TEAM-10").is_some());
    // Connecting it again starts over, and disconnecting what was never saved is fine.
    let again = disk.trees.permit(&one).unwrap();
    disk.trees.put(&again, &tree, Turn::next(), at(10), true).unwrap();
    assert!(disk.trees.get(&one, "TEAM-10").is_some());
    disk.trees.disconnect(&account("three")).unwrap();
}

#[test]
fn a_tree_that_cannot_be_deleted_is_reported_with_its_place() {
    let disk = Disk::new();
    disk.put("TEAM-10").unwrap();
    let folder = disk.files()[0].parent().unwrap().to_owned();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();
    let message = disk.trees.disconnect(&disk.account).unwrap_err();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(message.contains("were not removed"));
    assert!(message.contains(folder.to_str().unwrap()));
}

#[test]
fn what_filters_need_is_saved_and_older_files_open_without_it() {
    let disk = Disk::new();
    let rows = json!([{
        "id": "1", "key": "TEAM-1", "parent": null, "title": "Root", "status": "Active",
        "done": false, "who": "Sam", "body": null, "priority": "High",
        "whoId": "557:sam", "statusId": "3", "priorityId": "2", "priorityRank": 1,
        "labels": ["backend"],
    }]);
    let rows = serde_json::from_value(rows).unwrap();
    let page = jira_for(disk.account.connection().account, rows).unwrap();
    let permit = disk.trees.permit(&disk.account).unwrap();
    disk.trees.put(&permit, &page, Turn::next(), at(0), true).unwrap();
    let facts = |disk: &Disk| {
        let (page, _) = disk.get("TEAM-1").unwrap();
        let root = page.issue(page.root);
        assert_eq!(root.labels, ["backend"]);
        root.facts
    };
    assert_eq!(facts(&disk), page.issue(page.root).facts);
    assert_eq!(facts(&disk).assignees.unwrap()[0].id, "557:sam");
    disk.change(|file| {
        fn forget(node: &mut Value) {
            match node {
                Value::Object(fields) => {
                    fields.remove("facts");
                    fields.values_mut().for_each(forget);
                }
                Value::Array(items) => items.iter_mut().for_each(forget),
                _ => {}
            }
        }
        forget(file)
    });
    assert_eq!(facts(&disk), Facts::default());
}

#[test]
fn a_partial_tree_keeps_its_marks() {
    let disk = Disk::new();
    let permit = disk.trees.permit(&disk.account).unwrap();
    let gap = |children, comments, not_selected| Gaps { children, comments, not_selected };
    let gaps = [
        (2, gap(true, false, false)),
        (3, gap(false, true, false)),
        (4, gap(false, false, true)),
    ];
    let page = page(&disk.account, "KEY-1", "Harbor").with_gaps(&gaps.into(), true);
    let marks = |page: &Page| [1, 2, 3, 4].map(|id| page.gap(id));
    let expected = marks(&page);
    assert_eq!(expected.iter().flatten().count(), 3);
    disk.trees.put(&permit, &page, Turn::next(), at(0), true).unwrap();
    let (saved, _) = disk.get("KEY-1").unwrap();
    assert!(saved.has_more() && saved.completeness() != Completeness::Complete);
    // The text of comments isn't saved, so nobody can tell whether some of them were read.
    let without_text = expected.map(|mark| mark.map(|mark| mark.replace("Some comments", "Comments")));
    assert_eq!(marks(&saved).map(|mark| mark.map(str::to_owned)), without_text);
    disk.put("KEY-1").unwrap();
    assert!(!disk.get("KEY-1").unwrap().0.has_more());
}
