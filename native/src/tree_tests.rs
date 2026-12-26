//! What a GitHub tree shows when parts of it can't be read.
use super::*;
use crate::model::Description;

const OFFLINE: &str = "offline";

/// A made-up GitHub. Issue `n` is in `team/app`, unless `elsewhere` names another repository.
#[derive(Default)]
struct Hub {
    children: BTreeMap<u64, Vec<u64>>,
    /// Overrides how many children an issue says it has. `None` leaves the count out.
    counts: BTreeMap<u64, Option<u64>>,
    comments: BTreeMap<u64, u64>,
    /// Overrides how many comments an issue says it has.
    comment_counts: BTreeMap<u64, u64>,
    blocked: BTreeMap<u64, u64>,
    elsewhere: BTreeMap<u64, &'static str>,
    titles: BTreeMap<u64, &'static str>,
    errors: BTreeMap<String, &'static str>,
    asked: Vec<String>,
}

impl Hub {
    fn tree(children: &[(u64, &[u64])]) -> Self {
        Self {
            children: children.iter().map(|(n, all)| (*n, all.to_vec())).collect(),
            ..Self::default()
        }
    }
    /// Issues 1 to `count`, each with up to `width` children.
    fn wide(count: u64, width: u64) -> Self {
        let mut hub = Self::default();
        for n in 2..=count {
            hub.children.entry((n - 2) / width + 1).or_default().push(n);
        }
        hub
    }
    fn raw(&self, n: u64) -> Value {
        let repo = self.elsewhere.get(&n).copied().unwrap_or("team/app");
        let own = self.children.get(&n).map_or(0, |all| all.len() as u64);
        let title = self.titles.get(&n).map_or(format!("Issue {n}"), |title| title.to_string());
        json!({
            "id": 1000 + n, "number": n, "title": title, "state": "open",
            "html_url": format!("https://github.com/{repo}/issues/{n}"), "body": "text",
            "assignees": [], "labels": [],
            "comments": self.comment_counts.get(&n).or(self.comments.get(&n)).unwrap_or(&0),
            "sub_issues_summary": {"total": self.counts.get(&n).unwrap_or(&Some(own))},
            "issue_dependencies_summary":
                {"total_blocked_by": self.blocked.get(&n).unwrap_or(&0), "total_blocking": 0},
        })
    }
    fn answer(&mut self, path: &str) -> Check<Value> {
        self.asked.push(path.into());
        if let Some((_, reason)) = self.errors.iter().find(|(part, _)| path.contains(*part)) {
            return Err(reason);
        }
        let mut parts = path.strip_prefix("/repos/team/app/issues/").unwrap().split(['/', '?']);
        let n = parts.next().unwrap().parse().unwrap();
        let entries: Vec<_> = match parts.next() {
            None => return Ok(self.raw(n)),
            Some("sub_issues") => {
                self.children.get(&n).into_iter().flatten().map(|n| self.raw(*n)).collect()
            }
            Some("comments") => (0..self.comments[&n])
                .map(|i| json!({"body": format!("comment {i}"), "user": {"login": "sam"}}))
                .collect(),
            _ => (0..self.blocked[&n]).map(|i| self.raw(5000 + i)).collect(),
        };
        let page: usize = path.rsplit('=').next().unwrap().parse().unwrap();
        Ok(entries.into_iter().skip((page - 1) * 100).take(100).collect())
    }
    fn load(&mut self) -> Check<Page> {
        github_for("me", "team/app", 1, &mut |path| self.answer(path))
    }
    fn asked(&self, part: &str) -> usize {
        self.asked.iter().filter(|path| path.contains(part)).count()
    }
}

/// A tree with every kind of mark, and one like it that has more issues than are shown.
pub(crate) fn marked() -> [Page; 2] {
    let mut hub = Hub::tree(&[(1, &[2, 3, 4, 5]), (2, &[6, 7]), (3, &[8]), (7, &[9])]);
    hub.titles = [
        (1, "Ship the harbor release"),
        (2, "Move uploads to the new storage"),
        (3, "Rotate the signing keys"),
        (4, "Update the crew handbook"),
        (5, "Check the backup in the second region"),
        (6, "Retry a chunk that was cut off"),
        (7, "Report progress to the client"),
        (9, "Show the time that is left"),
    ]
    .into();
    hub.elsewhere.insert(3, "team/secrets");
    hub.comments = [(4, 2), (6, 1)].into();
    hub.counts.insert(2, Some(3));
    hub.errors.insert("/7/sub_issues".into(), DENIED);
    hub.errors.insert("/4/comments".into(), DENIED);
    let page = hub.load().unwrap();
    [page.clone(), page.with_gaps(&BTreeMap::new(), true)]
}

#[test]
fn the_marked_tree_has_every_mark() {
    let [page, many] = marked();
    assert_eq!(
        marks(&page),
        [
            (2, SOME),
            (7, CHILDREN),
            (3, "Repository not selected"),
            (4, "Comments unavailable"),
        ]
    );
    assert!(!page.has_more() && many.has_more());
}

#[test]
fn an_open_count_says_whether_it_is_all_of_them() {
    let [page, _] = marked();
    let under = |page: &Page, n: Id| page.open_under(1000 + n);
    // Issue 2 lacks a child, the children of 3 weren't read, and those of 7 were refused.
    assert_eq!(under(&page, 1), Some((6, false)));
    assert_eq!(under(&page, 2), Some((2, false)));
    assert_eq!([3, 4, 7].map(|n| under(&page, n)), [Some((0, false)), None, Some((0, false))]);

    let mut short = Hub::tree(&[(1, &[2])]);
    short.counts.insert(1, Some(2));
    assert_eq!(under(&short.load().unwrap(), 1), Some((1, false)));

    let mut hub = Hub::tree(&[(1, &[2, 3]), (2, &[4, 5]), (4, &[6])]);
    hub.comments.insert(6, 1);
    hub.errors.insert("/6/comments".into(), DENIED);
    let page = hub.load().unwrap();
    // Comments that couldn't be read don't change how many are open.
    assert_eq!([1, 2, 4, 6].map(|n| under(&page, n)), [Some((5, true)), Some((3, true)), Some((1, true)), None]);
    let done = |n: Id, done| {
        let identity = page.issue(1000 + n).identity;
        page.with_issue(&identity, |issue| issue.done = done).unwrap()
    };
    // What is under a finished issue still counts.
    assert_eq!(under(&done(4, Some(true)), 1), Some((4, true)));
    assert_eq!(under(&done(6, Some(true)), 4), Some((0, true)));
    assert_eq!(under(&done(6, None), 4), Some((0, false)));
    assert_eq!(under(&done(6, None), 1), Some((4, false)));
    assert_eq!(under(&done(2, None), 2), Some((3, true)));

    let mut large = Hub::wide(MOST_ISSUES as u64 + 1, 100);
    assert_eq!(under(&large.load().unwrap(), 1), Some((MOST_ISSUES - 1, false)));
}

fn numbers(page: &Page) -> Vec<Id> {
    let rows = page.rows().into_iter().filter(|row| row.relation.is_none());
    rows.map(|row| row.id - 1000).collect()
}

fn marks(page: &Page) -> Vec<(Id, &'static str)> {
    let marked = numbers(page).into_iter().filter_map(|n| Some((n, page.gap(n + 1000)?)));
    marked.collect()
}

fn whole(page: &Page) -> bool {
    page.completeness() == Completeness::Complete
}

const CHILDREN: &str = "Children unavailable";
const SOME: &str = "Some children unavailable";

#[test]
fn a_refused_list_marks_one_issue_and_leaves_the_rest() {
    for reason in [DENIED, GONE, REFUSED] {
        let mut hub = Hub::tree(&[(1, &[2, 3]), (2, &[4]), (3, &[5])]);
        hub.errors.insert("/2/sub_issues".into(), reason);
        let page = hub.load().unwrap();
        assert_eq!(numbers(&page), [1, 2, 3, 5]);
        assert_eq!(marks(&page), [(2, CHILDREN)]);
        assert!(!whole(&page) && !page.has_more());
        assert!(page.gap_note(1002).unwrap().contains("sub-issues"));
    }
}

#[test]
fn refused_comments_are_marked_and_leave_the_tree_whole() {
    let mut hub = Hub::tree(&[(1, &[2, 3])]);
    hub.comments = [(2, 1), (3, 150)].into();
    hub.errors.insert("/2/comments".into(), DENIED);
    hub.errors.insert("/3/comments?per_page=100&page=2".into(), DENIED);
    let page = hub.load().unwrap();
    assert_eq!(
        marks(&page),
        [(2, "Comments unavailable"), (3, "Some comments unavailable")]
    );
    assert_eq!(page.issue(1003).comments.len(), 100);
    assert!(whole(&page));
    hub.errors.insert("/2/sub_issues".into(), DENIED);
    hub.counts.insert(2, Some(4));
    let page = hub.load().unwrap();
    assert_eq!(marks(&page)[0], (2, "Children and comments unavailable"));
    // Later pages alone would look like the first comments.
    let mut hub = Hub::default();
    hub.comments.insert(1, 250);
    hub.errors.insert("/1/comments?per_page=100&page=1".into(), DENIED);
    let page = hub.load().unwrap();
    assert_eq!(marks(&page), [(1, "Comments unavailable")]);
    assert!(page.issue(1001).comments.is_empty());
    // More than the reader asks for.
    let mut hub = Hub::default();
    hub.comments.insert(1, 1200);
    let page = hub.load().unwrap();
    assert_eq!(marks(&page), [(1, "Some comments unavailable")]);
    assert_eq!((page.issue(1001).comments.len(), hub.asked("comments")), (1000, 10));
}

#[test]
fn comments_that_the_issue_counts_but_nobody_lists_are_marked() {
    for (listed, counted, mark) in [
        (30, 31, Some("Some comments unavailable")),
        (150, 250, Some("Some comments unavailable")),
        (0, 1, Some("Comments unavailable")),
        (30, 30, None),
    ] {
        let mut hub = Hub::default();
        hub.comments.insert(1, listed);
        hub.comment_counts.insert(1, counted);
        let page = hub.load().unwrap();
        assert_eq!(page.issue(1001).comments.len(), listed as usize);
        assert_eq!(page.gap(1001), mark, "{listed} of {counted}");
        assert!(whole(&page));
    }
}

#[test]
fn only_a_refusal_in_the_words_of_github_is_final() {
    for (said, reason) in [
        ("gh: Not Found (HTTP 404)", REFUSED),
        ("gh: This issue was deleted (HTTP 410)", REFUSED),
        ("gh: Resource not accessible by personal access token (HTTP 403)", REFUSED),
        ("gh: You have exceeded a secondary rate limit. (HTTP 403)", "GitHub rate limit"),
        ("gh: You have triggered an abuse detection mechanism. (HTTP 403)", "GitHub rate limit"),
        ("gh: HTTP 429", "GitHub rate limit"),
        ("gh: Bad credentials (HTTP 401)", "GitHub login expired"),
        ("gh: HTTP 403", "GitHub request failed; check gh login and network"),
        ("gh: HTTP 502", "GitHub request failed; check gh login and network"),
    ] {
        assert_eq!(failure(said), reason, "{said}");
    }
}

#[test]
fn trouble_that_may_pass_fails_the_whole_tree_however_late_it_comes() {
    for part in ["/issues/1", "/1/sub_issues", "/9/sub_issues", "/9/comments"] {
        let mut hub = Hub::tree(&[(1, &[2]), (2, &[9]), (9, &[10])]);
        hub.comments.insert(9, 1);
        hub.errors.insert(part.into(), OFFLINE);
        assert_eq!(hub.load().err(), Some(OFFLINE), "{part}");
    }
}

#[test]
fn links_that_cannot_be_read_now_do_not_fail_the_tree() {
    let mut hub = Hub::tree(&[(1, &[2])]);
    hub.blocked = [(1, 1), (2, 1)].into();
    hub.errors.insert("/2/dependencies".into(), OFFLINE);
    let page = hub.load().unwrap();
    assert_eq!(numbers(&page), [1, 2]);
    assert!(page.lacks_links() && !whole(&page));
    assert_eq!(page.links_for(1001).len(), 1);
}

#[test]
fn an_issue_in_another_repository_is_shown_and_nothing_is_asked_about_it() {
    let mut hub = Hub::tree(&[(1, &[2, 3]), (2, &[4])]);
    hub.elsewhere.insert(2, "Team/Secret");
    hub.comments.insert(2, 3);
    hub.blocked.insert(2, 1);
    let page = hub.load().unwrap();
    assert_eq!(numbers(&page), [1, 2, 3]);
    assert_eq!(marks(&page), [(2, "Repository not selected")]);
    assert!(!whole(&page));
    assert!(page.issue(1002).children_unknown && page.issue(1002).comments.is_empty());
    assert_eq!(page.issue(1002).key, "team/secret#2");
    assert_eq!(page.issue(1002).title, "Issue 2");
    assert_eq!(page.issue(1002).body, Description::Text("text".into()));
    assert!(page.gap_note(1002).unwrap().contains("isn’t selected"));
    assert!(hub.asked.iter().all(|path| path.starts_with("/repos/team/app/")));
    // The same number in the selected repository is another issue.
    hub.children.get_mut(&1).unwrap().push(1);
    assert_eq!(numbers(&hub.load().unwrap()), [1, 2, 3]);
}

#[test]
fn a_thousand_issues_open_and_one_more_is_said_to_be_missing() {
    let page = Hub::wide(1000, 10).load().unwrap();
    assert_eq!(page.rows().len(), 1000);
    assert!(whole(&page) && !page.has_more() && marks(&page).is_empty());

    let mut hub = Hub::wide(1001, 10);
    let page = hub.load().unwrap();
    let mut shown = numbers(&page);
    shown.sort();
    assert_eq!(shown, (1..=1000).collect::<Vec<_>>());
    assert!(page.has_more() && !whole(&page));
    // 1 to 99 have ten children each, 100 has 992 to 1000 and lacks 1001.
    assert_eq!(marks(&page), [(100, SOME)]);

    // A level below the last one that fits is only marked, unless nobody knows whether it's there.
    let mut hub = Hub::wide(1000, 999);
    hub.children.insert(7, vec![2000]);
    hub.children.insert(8, vec![2001]);
    hub.counts = [(8, None), (9, None)].into();
    let page = hub.load().unwrap();
    assert_eq!(page.rows().len(), 1000);
    assert_eq!(marks(&page), [(7, CHILDREN), (8, CHILDREN)]);
    assert!(page.has_more());
    assert_eq!(
        [7, 8, 9].map(|n| hub.asked(&format!("/{n}/sub_issues"))),
        [0, 1, 1]
    );
}

#[test]
fn repeats_and_cycles_are_shown_once_and_marked() {
    let mut hub = Hub::tree(&[(1, &[2, 3]), (2, &[4]), (3, &[4, 1]), (4, &[2])]);
    let page = hub.load().unwrap();
    assert_eq!(numbers(&page), [1, 2, 4, 3]);
    assert_eq!(marks(&page), [(4, CHILDREN), (3, CHILDREN)]);
    assert_eq!(hub.asked("sub_issues"), 4);
}

#[test]
fn a_changed_count_shows_what_is_there_and_marks_it() {
    for (count, mark) in [(1, SOME), (3, SOME), (0, "")] {
        let mut hub = Hub::tree(&[(1, &[2, 3])]);
        hub.counts.insert(1, Some(count));
        let page = hub.load().unwrap();
        match count {
            0 => assert!(numbers(&page) == [1] && whole(&page)),
            _ => {
                assert_eq!(numbers(&page), [1, 2, 3]);
                assert_eq!(marks(&page), [(1, mark)]);
            }
        }
    }
    let mut hub = Hub::default();
    hub.counts.insert(1, Some(5));
    assert_eq!(marks(&hub.load().unwrap()), [(1, CHILDREN)]);
}

#[test]
fn a_child_that_makes_no_sense_is_left_out_and_marked() {
    for (field, value) in [
        ("html_url", json!("https://example.invalid/team/app/issues/2")),
        ("html_url", json!("https://github.com/team/../issues/2")),
        ("number", json!(7)),
        ("pull_request", json!({})),
        ("id", json!(0)),
        ("id", json!(1001)),
    ] {
        let mut hub = Hub::tree(&[(1, &[2, 3])]);
        let page = github_for("me", "team/app", 1, &mut |path| {
            let mut answer = hub.answer(path)?;
            if path.contains("/1/sub_issues") {
                answer[0][field] = value.clone();
            }
            Ok(answer)
        })
        .unwrap();
        assert_eq!(numbers(&page), [1, 3], "{field} {value}");
        assert_eq!(marks(&page), [(1, SOME)]);
    }
}

#[test]
fn long_lists_are_asked_for_together_and_keep_their_order() {
    let mut hub = Hub::wide(400, 350);
    hub.comments.insert(2, 250);
    let mut sizes = vec![];
    let page = github_selected_tree(
        "me",
        "team/app",
        1,
        &["team/app"],
        &mut |paths: &[String]| {
            sizes.push(paths.len());
            Ok(paths.iter().map(|path| hub.answer(path)).collect())
        },
        true,
    )
    .unwrap();
    assert_eq!(numbers(&page)[..3], [1, 2, 352]);
    let mut shown = numbers(&page);
    shown.sort();
    assert_eq!(shown, (1..=400).collect::<Vec<_>>());
    let comments = page.issue(1002).comments;
    assert_eq!(comments.len(), 250);
    assert_eq!(comments[249], "@sam: comment 249");
    // The root, its four pages of children, then the lists of issue 2.
    assert_eq!(sizes, [1, 4, 4]);
    assert!(whole(&page));
}

#[test]
fn a_reader_that_loses_an_answer_is_not_believed() {
    let mut hub = Hub::tree(&[(1, &[2, 3])]);
    let result = github_selected_tree(
        "me",
        "team/app",
        1,
        &["team/app"],
        &mut |paths: &[String]| {
            let answers = paths.iter().map(|path| hub.answer(path));
            Ok(answers.skip(usize::from(paths.len() > 1 || paths[0].contains('?'))).collect())
        },
        true,
    );
    assert_eq!(result.err(), Some("invalid GitHub response"));
}

#[test]
fn jira_marks_come_with_the_rows() {
    let row = |id: u64, parent: Option<&str>, incomplete: bool, more: bool| -> JiraRow {
        serde_json::from_value(json!({
            "id": id.to_string(), "key": format!("A-{id}"), "parent": parent, "title": "Task",
            "status": "Open", "done": false, "who": "Unassigned",
            "childrenIncomplete": incomplete, "more": more,
        }))
        .unwrap()
    };
    let load = |incomplete, more| {
        let rows = vec![row(1, None, false, more), row(2, Some("A-1"), incomplete, false)];
        jira_for("site", rows).unwrap()
    };
    assert!(whole(&load(false, false)));
    let page = load(true, false);
    assert_eq!((page.gap(1), page.gap(2)), (None, Some(CHILDREN)));
    assert!(!whole(&page) && !page.has_more());
    let page = load(false, true);
    assert!(!whole(&page) && page.has_more());
}
