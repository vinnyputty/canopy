use super::*;
use crate::model::Page;

fn person(id: &str) -> Person {
    Person { id: id.into(), name: format!("Name {id}") }
}

fn status(id: &str) -> Current {
    Current::Status(Status { id: id.into(), name: format!("Name {id}"), done: true })
}

fn priority(id: &str) -> Current {
    Current::Priority(Some(Priority { id: id.into(), name: format!("Name {id}") }))
}

fn labels(names: &[&str]) -> Current {
    Current::Labels(names.iter().map(|name| (*name).into()).collect())
}

/// An issue as an old copy of a tree has it: names without IDs.
fn issue() -> Issue {
    let mut issue = Page::new(419).issue(419);
    issue.facts = Default::default();
    issue
}

#[test]
fn a_value_is_shown_once_it_is_put_into_the_issue() {
    let values = [
        (status("7"), "Name 7"),
        (priority("7"), "Name 7"),
        (Current::Priority(None), "No priority"),
        (Current::Assignees(vec![person("7")]), "Name 7"),
        (Current::Assignees(vec![person("7"), person("8")]), "Name 7, Name 8"),
        (Current::Assignees(vec![]), "Unassigned"),
        (labels(&["a", "b"]), "a, b"),
        (labels(&[]), "No labels"),
    ];
    for (value, words) in values {
        let mut changed = issue();
        changed.priority = Some("Old".into());
        changed.labels = vec!["old".into()];
        assert!(!value.is_shown(&changed), "{value:?}");
        value.put(&mut changed, Some(3));
        assert!(value.is_shown(&changed), "{value:?}");
        assert_eq!(value.words(), words);
        let field = match &value {
            Current::Status(_) => Facet::Status,
            Current::Priority(_) => Facet::Priority,
            Current::Assignees(_) => Facet::Assignee,
            Current::Labels(_) => Facet::Label,
        };
        assert_eq!(shown(&changed, field), words);
        let facts = &changed.facts;
        assert_eq!(changed.done == Some(true), field == Facet::Status);
        assert_eq!(facts.priority_rank, (field == Facet::Priority).then_some(3));
    }
    let mut nobody = issue();
    nobody.who = String::new();
    assert_eq!(shown(&nobody, Facet::Assignee), "Unassigned");
}

#[test]
fn ids_tell_values_apart_where_the_tree_has_them() {
    let mut issue = issue();
    status("7").put(&mut issue, None);
    let same_name = |id: &str| Status { id: id.into(), name: "Name 7".into(), done: true };
    assert!(!Current::Status(same_name("8")).is_shown(&issue));
    issue.facts.status_id = None;
    assert!(Current::Status(same_name("8")).is_shown(&issue));

    priority("7").put(&mut issue, None);
    let same_name = Priority { id: "8".into(), name: "Name 7".into() };
    assert!(!Current::Priority(Some(same_name.clone())).is_shown(&issue));
    assert!(!Current::Priority(None).is_shown(&issue));
    issue.facts.priority_id = None;
    assert!(Current::Priority(Some(same_name)).is_shown(&issue));

    let two = [person("7"), person("8")];
    Current::Assignees(two.to_vec()).put(&mut issue, None);
    let [a, b] = two;
    assert!(Current::Assignees(vec![b, a.clone()]).is_shown(&issue));
    assert!(!Current::Assignees(vec![a.clone()]).is_shown(&issue));
    let namesake = Person { id: "9".into(), name: "Name 8".into() };
    assert!(!Current::Assignees(vec![a.clone(), namesake]).is_shown(&issue));
    issue.facts.assignees = None;
    assert_eq!(assignees(&issue), None);
    issue.who = "Name 7".into();
    assert!(Current::Assignees(vec![a]).is_shown(&issue));
    issue.who = UNASSIGNED.into();
    assert_eq!(assignees(&issue), Some(vec![]));

    labels(&["a", "b"]).put(&mut issue, None);
    assert!(labels(&["b", "a"]).is_shown(&issue));
    for others in [&["a"][..], &["a", "c"], &["a", "b", "c"]] {
        assert!(!labels(others).is_shown(&issue));
    }
}

#[cfg(feature = "pilot")]
#[test]
fn a_changed_issue_is_found_and_previewed_as_it_is_now() {
    let linked = issue();
    let page = Page::new(419).with_live_links(&[], vec![linked.clone()], false).unwrap();
    let now = Current::Assignees(vec![person("quay")]);
    let fresh = page.with_issue(&linked.identity, |issue| now.put(issue, None)).unwrap();
    let (issues, previews, _) = fresh.contents();
    for issues in [issues, previews] {
        let mut issues = issues.into_iter().filter(|issue| issue.identity == linked.identity);
        assert_eq!(issues.next().unwrap().who, "Name quay");
    }
    for (mut page, found) in [(page, false), (fresh, true)] {
        page.search("quay".into());
        assert_eq!(page.rows().iter().any(|row| row.matched), found);
    }
}
