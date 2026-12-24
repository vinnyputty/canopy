use super::*;
use crate::model::{
    Completeness, Connection, Description, Identity, Issue, Link, Page, Project, Provider,
};

fn issue(id: Id, parent: Id, title: &str) -> Issue {
    Issue {
        id,
        parent,
        identity: Identity {
            project: Project {
                connection: Connection {
                    provider: Provider::Jira,
                    account: "site.example:557:mira",
                },
                name: "TEAM",
            },
            native_id: id.to_string(),
        },
        key: format!("TEAM-{id}"),
        title: title.into(),
        status: "Open".into(),
        done: Some(false),
        priority: None,
        children_unknown: false,
        who: "Unassigned".into(),
        body: Description::Unavailable,
        labels: vec![],
        comments: vec![],
        facts: Facts {
            assignees: Some(vec![]),
            status_id: Some("1".into()),
            ..Facts::default()
        },
    }
}

fn status(mut issue: Issue, name: &str, id: &str) -> Issue {
    issue.status = name.into();
    issue.facts.status_id = Some(id.into());
    issue.done = Some(name == "Done");
    issue
}

fn owner(mut issue: Issue, id: &str, name: &str) -> Issue {
    issue.who = name.into();
    issue.facts.assignees = Some(vec![Person {
        id: id.into(),
        name: name.into(),
    }]);
    issue
}

fn priority(mut issue: Issue, name: &str, rank: u32) -> Issue {
    issue.priority = Some(name.into());
    issue.facts.priority_id = Some(format!("p{rank}"));
    issue.facts.priority_rank = Some(rank);
    issue
}

fn labels(mut issue: Issue, names: &[&str]) -> Issue {
    issue.labels = names.iter().map(|name| (*name).into()).collect();
    issue
}

/// ```text
/// 1 Release
///   2 Engine            In Progress  Mira  High  backend
///     3 Retry uploads   Done         Sam   High
///     4 Resume uploads  Blocked      Mira  Low   backend, risky
///   5 Client            Done
///     6 Installer       Open         Sam
///   7 Notes             Done         Mira
/// ```
fn issues() -> Vec<Issue> {
    let mira = |issue| owner(issue, "557:mira", "Mira Chen");
    let sam = |issue| owner(issue, "sam", "Sam Lee");
    vec![
        issue(1, 0, "Release"),
        labels(
            priority(mira(status(issue(2, 1, "Engine"), "In Progress", "2")), "High", 1),
            &["backend"],
        ),
        priority(sam(status(issue(3, 2, "Retry uploads"), "Done", "3")), "High", 1),
        labels(
            priority(mira(status(issue(4, 2, "Resume uploads"), "Blocked", "4")), "Low", 3),
            &["backend", "Risky"],
        ),
        status(issue(5, 1, "Client"), "Done", "3"),
        sam(issue(6, 5, "Installer")),
        mira(status(issue(7, 1, "Notes"), "Done", "3")),
    ]
}

fn load(issues: &[Issue]) -> Page {
    Page::from_issues(issues, &[], Completeness::Complete, 1).unwrap()
}

fn ids(page: &Page) -> Vec<Id> {
    page.rows().iter().map(|row| row.id).collect()
}

fn matches(page: &Page) -> Vec<Id> {
    page.rows()
        .iter()
        .filter(|row| row.matched)
        .map(|row| row.id)
        .collect()
}

fn name(name: &str) -> Choice {
    Choice::Name(name.into())
}

fn id(id: &str) -> Choice {
    Choice::Id {
        id: id.into(),
        name: None,
    }
}

fn filtered(choices: &[(Facet, Choice)]) -> Page {
    let mut page = load(&issues());
    page.arrange(|a| {
        for (facet, choice) in choices {
            a.filters.toggle(*facet, choice.clone());
        }
    });
    page
}

#[test]
fn each_filter_shows_its_matches_and_their_parents() {
    use Facet::*;
    for (facet, choice, rows, found) in [
        (Assignee, Choice::Me, vec![1, 2, 4, 7], vec![2, 4, 7]),
        (Assignee, Choice::Missing, vec![1, 5], vec![1, 5]),
        (Assignee, id("sam"), vec![1, 2, 3, 5, 6], vec![3, 6]),
        (Assignee, name("sam LEE"), vec![1, 2, 3, 5, 6], vec![3, 6]),
        (Status, name("blocked"), vec![1, 2, 4], vec![4]),
        (Status, id("3"), vec![1, 2, 3, 5, 7], vec![3, 5, 7]),
        (Priority, name("LOW"), vec![1, 2, 4], vec![4]),
        (Priority, id("p1"), vec![1, 2, 3], vec![2, 3]),
        (Priority, Choice::Missing, vec![1, 5, 6, 7], vec![1, 5, 6, 7]),
        (Label, name("risky"), vec![1, 2, 4], vec![4]),
        (Label, name("gone"), vec![], vec![]),
    ] {
        let page = filtered(&[(facet, choice.clone())]);
        assert_eq!(ids(&page), rows, "{facet:?} {choice:?}");
        assert_eq!(matches(&page), found, "{facet:?} {choice:?}");
    }
}

#[test]
fn choices_widen_one_filter_and_filters_and_search_narrow_each_other() {
    use Facet::*;
    let both = filtered(&[(Status, name("Blocked")), (Status, name("In Progress"))]);
    assert_eq!(matches(&both), [2, 4]);
    let mut page = filtered(&[
        (Assignee, Choice::Me),
        (Assignee, id("sam")),
        (Priority, name("High")),
    ]);
    assert_eq!(matches(&page), [2, 3]);
    page.search("uploads".into());
    assert_eq!((ids(&page), matches(&page)), (vec![1, 2, 3], vec![3]));
    assert_eq!(page.selected, 3);
    page.arrange(|a| a.hide_done = true);
    assert!(ids(&page).is_empty());
    page.arrange(|a| a.filters = Filters::default());
    assert_eq!(matches(&page), [4]);
    page.arrange(|a| *a = Arrangement::default());
    page.search(String::new());
    assert_eq!(ids(&page), [1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn assigned_to_me_needs_the_signed_in_id_and_never_a_name() {
    let mut namesake = issues();
    namesake[5] = owner(issue(6, 5, "Installer"), "other", "Mira Chen");
    let mut page = load(&namesake);
    page.arrange(|a| a.filters.toggle(Facet::Assignee, Choice::Me));
    assert_eq!(matches(&page), [2, 4, 7]);
    assert_eq!(page.me_unavailable(), None);

    let mut unnamed = issues();
    for issue in &mut unnamed {
        issue.facts.assignees = None;
    }
    page.refresh_from(&load(&unnamed));
    assert!(ids(&page).is_empty());
    assert!(page.me_unavailable().unwrap().contains("Refresh"));
    // Release and Client have no assignee, and that is known.
    assert!(page.me_unchecked().unwrap().contains("for 5 issues."));
    let mut unassigned = unnamed.clone();
    for issue in &mut unassigned {
        issue.who = "Unassigned".into();
    }
    let mut free = page.clone();
    free.refresh_from(&load(&unassigned));
    assert_eq!((free.me_unavailable(), free.me_unchecked()), (None, None));
    // The other choices still answer, by the name on the row.
    page.arrange(|a| a.filters = Filters::default());
    page.arrange(|a| a.filters.toggle(Facet::Assignee, name("Sam Lee")));
    assert_eq!(matches(&page), [3, 6]);
    page.arrange(|a| a.filters = Filters::default());
    page.arrange(|a| a.filters.toggle(Facet::Assignee, Choice::Missing));
    assert_eq!(matches(&page), [1, 5]);
    // The word on the row is not somebody's name.
    page.arrange(|a| a.filters = Filters::default());
    page.arrange(|a| a.filters.toggle(Facet::Assignee, name("Unassigned")));
    assert!(ids(&page).is_empty());

    for account in ["jira-cli", "site.example:"] {
        let mut anonymous = issues();
        for issue in &mut anonymous {
            issue.identity.project.connection.account = account;
            if let Some(people) = &mut issue.facts.assignees {
                people.iter_mut().for_each(|person| person.id.clear());
            }
        }
        let mut page = load(&anonymous);
        page.arrange(|a| a.filters.toggle(Facet::Assignee, Choice::Me));
        assert!(ids(&page).is_empty());
        assert!(page.me_unavailable().unwrap().contains("signed-in"));
        let told = "“Assigned to me” can't be checked. This tree was opened without a signed-in account.";
        assert_eq!(page.me_unchecked().unwrap(), told);
    }
}

#[test]
fn hide_done_keeps_done_parents_of_open_issues_and_folding() {
    let mut page = load(&issues());
    page.arrange(|a| a.hide_done = true);
    // Client is done, but Installer below it is not.
    assert_eq!(ids(&page), [1, 2, 4, 5, 6]);
    assert!(!page.is_narrowed());
    page.fold(2);
    assert_eq!(ids(&page), [1, 2, 5, 6]);
    page.fold(2);
    page.arrange(|a| a.filters.toggle(Facet::Status, name("Blocked")));
    page.fold(2);
    assert_eq!(ids(&page), [1, 2, 4]);

    // With its only open child gone, a parent has nothing to fold.
    let mut done = issues();
    done[3] = status(issue(4, 2, "Resume uploads"), "Done", "3");
    let mut page = load(&done);
    page.arrange(|a| a.hide_done = true);
    let engine = page.rows().into_iter().find(|row| row.id == 2).unwrap();
    assert!(!engine.branch);

    // A status the provider didn't explain is not known to be done.
    done[6].done = None;
    page.refresh_from(&load(&done));
    assert!(ids(&page).contains(&7));

    let mut finished = issues();
    for issue in &mut finished {
        issue.done = Some(true);
    }
    page.refresh_from(&load(&finished));
    assert!(ids(&page).is_empty());
    finished[5].done = Some(false);
    page.refresh_from(&load(&finished));
    assert_eq!(ids(&page), [1, 5, 6]);
}

#[test]
fn linked_rows_follow_the_issue_they_belong_to() {
    let mut outside = status(issue(9, 0, "Outside"), "Done", "3");
    outside.key = "OPS-9".into();
    let link = |from, to: &Issue| Link {
        from,
        target: Ok(to.identity.clone()),
        label: "Blocks",
    };
    let all = issues();
    let mut page = load(&all)
        .with_live_links(
            &[link(2, &outside), link(2, &all[5]), link(5, &all[3])],
            vec![outside.clone()],
            false,
        )
        .unwrap();
    let keys = |page: &Page| -> Vec<String> {
        let rows = page.rows().into_iter();
        rows.map(|row| page.issue(row.id).key).collect()
    };
    page.arrange(|a| a.filters.toggle(Facet::Assignee, Choice::Me));
    assert_eq!(keys(&page), ["TEAM-1", "TEAM-2", "TEAM-4", "OPS-9", "TEAM-6", "TEAM-7"]);
    assert_eq!(matches(&page).len(), 3);
    page.arrange(|a| a.hide_done = true);
    assert_eq!(keys(&page), ["TEAM-1", "TEAM-2", "TEAM-4", "TEAM-6"]);
    // The search finds a linked row, and the filters judge the issue it hangs under.
    page.search("installer".into());
    assert_eq!(keys(&page), ["TEAM-1", "TEAM-2", "TEAM-6"]);
    page.arrange(|a| a.filters = Filters::default());
    page.arrange(|a| a.filters.toggle(Facet::Status, name("Blocked")));
    assert!(keys(&page).is_empty());
    // Showing everything again brings back a linked row, even if linked rows were off.
    page.reset();
    let outside = page.links_for(2)[0].0;
    page.choose(outside);
    page.show_links(false);
    assert_eq!(page.lost().unwrap(), "OPS-9 is now hidden. Choose another issue.");
    page.reset();
    assert_eq!((page.selected, page.lost(), page.links), (outside, None, true));
    // The issue it belongs to is unfolded for it.
    page.fold(2);
    page.search("outside".into());
    page.choose(outside);
    page.reset();
    assert_eq!((page.selected, page.lost()), (outside, None));
}

#[test]
fn sorting_stays_within_each_parent_and_keeps_provider_order_for_ties() {
    let mut tied = issues();
    tied.extend([
        priority(owner(issue(8, 1, "client 10"), "zoe", "Zoë"), "Low", 3),
        priority(owner(issue(9, 1, "Client 9"), "ada", "Émile"), "High", 1),
        owner(issue(10, 1, "client"), "zoe", "Zoe"),
    ]);
    let sorted = |by, descending| {
        let mut page = load(&tied);
        page.arrange(|a| a.sort = Sort { by, descending });
        let rows = page.rows().into_iter();
        rows.filter(|row| row.parent == 1).map(|row| row.id).collect::<Vec<_>>()
    };
    let provider = [2, 5, 7, 8, 9, 10];
    for descending in [false, true] {
        assert_eq!(sorted(SortBy::Provider, descending), provider);
    }
    assert_eq!(sorted(SortBy::Key, true), [10, 9, 8, 7, 5, 2]);
    assert_eq!(sorted(SortBy::Title, false), [5, 10, 9, 8, 2, 7]);
    assert_eq!(sorted(SortBy::Title, true), [7, 2, 8, 9, 5, 10]);
    // 5, 7 and 10 have no priority, 5 has no assignee.
    assert_eq!(sorted(SortBy::Priority, false), [2, 9, 8, 5, 7, 10]);
    assert_eq!(sorted(SortBy::Priority, true), [8, 2, 9, 5, 7, 10]);
    assert_eq!(sorted(SortBy::Assignee, false), [9, 2, 7, 8, 10, 5]);
    assert_eq!(sorted(SortBy::Assignee, true), [8, 10, 2, 7, 9, 5]);
    assert_eq!(sorted(SortBy::Status, false), [5, 7, 2, 8, 9, 10]);

    let mut page = load(&tied);
    let by = SortBy::Title;
    page.arrange(|a| a.sort.by = by);
    assert_eq!(ids(&page), [1, 5, 6, 10, 9, 8, 2, 4, 3, 7]);
    let untouched = load(&tied);
    assert_eq!(page.data.children, untouched.data.children);
}

#[test]
fn priorities_without_an_order_leave_the_provider_order() {
    let mut unordered = issues();
    for issue in &mut unordered {
        issue.facts.priority_rank = None;
    }
    let mut page = load(&unordered);
    page.arrange(|a| a.sort.by = SortBy::Priority);
    assert!(!page.knows_priority_order());
    assert_eq!(ids(&page), [1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn a_refresh_drops_rows_that_stop_matching_and_selects_the_closest_one_left() {
    let mut page = filtered(&[(Facet::Assignee, id("sam"))]);
    page.arrange(|a| a.sort.by = SortBy::Key);
    let arrangement = page.arrangement.clone();
    page.toggle(3);
    assert_eq!((page.selected, page.opened), (3, Some(3)));
    let mut next = issues();
    next[2] = status(issue(3, 2, "Retry uploads"), "Open", "1");
    page.refresh_from(&load(&next));
    assert_eq!(ids(&page), [1, 5, 6]);
    // Client was the next row below.
    assert_eq!((page.selected, page.opened), (5, None));
    assert_eq!(page.arrangement, arrangement);

    page.toggle(6);
    next[2] = owner(next[2].clone(), "sam", "Sam Lee");
    next[5] = issue(6, 5, "Installer");
    page.refresh_from(&load(&next));
    // Nothing is left below, so the closest one above is used.
    assert_eq!((ids(&page), page.selected), (vec![1, 2, 3], 1));

    // Changing a filter keeps the selection when its row stays.
    let mut page = load(&issues());
    page.toggle(4);
    page.arrange(|a| a.filters.toggle(Facet::Status, name("Blocked")));
    assert_eq!((page.selected, page.opened), (4, Some(4)));
    page.arrange(|a| a.filters.toggle(Facet::Status, name("Blocked")));
    page.arrange(|a| a.filters.toggle(Facet::Status, name("Open")));
    assert_eq!((page.selected, page.opened), (5, None));
}

#[test]
fn a_revealed_issue_stays_until_the_reader_moves_on() {
    let hidden = |page: &mut Page| {
        page.arrange(|a| a.hide_done = true);
        page.arrange(|a| a.filters.toggle(Facet::Status, name("Blocked")));
        page.search("resume".into());
        assert_eq!(ids(page), [1, 2, 4]);
        assert!(page.show(7));
        assert_eq!((ids(page), matches(page)), (vec![1, 2, 4, 7], vec![4]));
        assert_eq!((page.query.as_str(), page.selected), ("resume", 7));
        assert!(page.arrangement.hide_done && !page.arrangement.filters.is_empty());
    };
    let mut page = load(&issues());
    hidden(&mut page);
    page.refresh_from(&load(&issues()));
    assert_eq!((ids(&page), page.selected), (vec![1, 2, 4, 7], 7));
    page.arrange(|a| a.sort.by = SortBy::Title);
    assert_eq!(page.selected, 7);
    page.toggle(7);
    assert_eq!(ids(&page), [1, 2, 4, 7]);
    page.toggle(4);
    assert_eq!(ids(&page), [1, 2, 4]);
    // Coming back doesn't count as another handoff.
    page.choose(7);
    assert_eq!(ids(&page), [1, 2, 4]);

    let mut page = load(&issues());
    hidden(&mut page);
    page.arrange(|a| a.hide_done = false);
    assert_eq!((ids(&page), page.selected), (vec![1, 2, 4], 4));
    let mut page = load(&issues());
    hidden(&mut page);
    page.search("uploads".into());
    assert_eq!(ids(&page), [1, 2, 4]);
}

#[test]
fn a_revealed_issue_comes_back_until_the_reader_moves_on() {
    let missing = || {
        let mut page = load(&issues());
        page.arrange(|a| a.filters.toggle(Facet::Status, name("Blocked")));
        assert!(page.show(7));
        assert_eq!(ids(&page), [1, 2, 4, 7]);
        let left: Vec<_> = issues().into_iter().filter(|issue| issue.id != 7).collect();
        page.refresh_from(&load(&left));
        page.refresh_from(&load(&left));
        assert_eq!(ids(&page), [1, 2, 4]);
        page
    };
    let back = |mut page: Page| {
        page.refresh_from(&load(&issues()));
        (ids(&page), page.selected)
    };
    assert_eq!(back(missing()), (vec![1, 2, 4, 7], 7));
    let mut page = missing();
    page.arrange(|a| a.sort.by = SortBy::Title);
    assert_eq!(back(page), (vec![1, 2, 4, 7], 7));

    let mut page = missing();
    page.choose(4);
    assert_eq!(back(page), (vec![1, 2, 4], 4));
    let mut page = missing();
    page.arrange(|a| a.hide_done = true);
    assert_eq!(back(page).0, [1, 2, 4]);
    let mut page = missing();
    page.search("resume".into());
    assert_eq!(back(page).0, [1, 2, 4]);
}

#[test]
fn the_parents_of_a_revealed_issue_can_be_chosen() {
    let mut page = filtered(&[(Facet::Status, name("Blocked"))]);
    assert!(page.show(6));
    assert_eq!(ids(&page), [1, 2, 4, 5, 6]);
    // Only Installer keeps Client in view.
    page.choose(5);
    assert_eq!((ids(&page), page.selected), (vec![1, 2, 4, 5, 6], 5));
    page.toggle(5);
    assert_eq!((page.selected, page.opened), (5, Some(5)));
    page.toggle(6);
    page.choose(4);
    assert_eq!((ids(&page), page.selected, page.opened), (vec![1, 2, 4], 4, None));
    // Another program can bring it up without touching the details that are open.
    page.toggle(4);
    assert!(page.bring_up(6));
    assert_eq!((page.selected, page.opened), (6, Some(4)));

    let mut done = issues();
    done[5].done = Some(true);
    let mut page = load(&done);
    page.arrange(|a| a.hide_done = true);
    assert!(page.show(6));
    page.fold(5);
    assert_eq!((ids(&page), page.selected), (vec![1, 2, 4, 5], 5));
    page.fold(5);
    assert_eq!((ids(&page), page.selected), (vec![1, 2, 4, 5, 6], 5));
    page.choose(1);
    assert_eq!(ids(&page), [1, 2, 4]);
}

#[test]
fn showing_every_issue_again_unfolds_the_way_to_the_selected_one() {
    let folded = || {
        let mut page = load(&issues());
        page.fold(2);
        page.fold(5);
        page
    };
    let mut page = folded();
    page.search("resume".into());
    assert_eq!(page.selected, 4);
    page.reset();
    assert_eq!((page.selected, page.lost()), (4, None));
    // The other fold is still there.
    assert_eq!(ids(&page), [1, 2, 3, 4, 5, 7]);

    let mut page = folded();
    page.arrange(|a| a.filters.toggle(Facet::Status, name("Blocked")));
    page.choose(4);
    page.arrange(|a| a.filters.toggle(Facet::Status, name("Blocked")));
    assert_eq!((page.selected, page.lost()), (4, None));

    // It was hidden before the search went away.
    let mut page = folded();
    page.search("resume".into());
    let mut next = issues();
    next[3].title = "Continue".into();
    page.refresh_from(&load(&next));
    assert!(page.lost().unwrap().contains("TEAM-4 is now hidden."));
    page.reset();
    assert_eq!((page.selected, page.lost()), (4, None));
}

#[test]
fn reset_shows_an_issue_that_moved_under_a_fold() {
    // An update moves the selected issue. Whether finished issues are hidden makes no difference.
    for hide_done in [false, true] {
        let mut page = load(&issues());
        page.fold(2);
        page.fold(5);
        page.arrange(|a| a.hide_done = hide_done);
        let mut next = issues();
        next[5].parent = 1;
        page.refresh_from(&load(&next));
        page.choose(6);
        page.refresh_from(&load(&issues()));
        assert!(page.lost().unwrap().contains("TEAM-6 is now hidden."));
        page.reset();
        assert_eq!((page.selected, page.lost()), (6, None));
        // The other fold is still there.
        assert_eq!(ids(&page), [1, 2, 5, 6, 7]);
    }

    // It left the tree while a filter was on, and came back after the filter was gone.
    let blocked = |page: &mut Page| {
        page.arrange(|a| a.filters.toggle(Facet::Status, name("Blocked")));
    };
    let mut page = load(&issues());
    page.fold(5);
    blocked(&mut page);
    page.choose(4);
    let mut without = issues();
    without.remove(3);
    page.refresh_from(&load(&without));
    assert!(page.lost().unwrap().contains("TEAM-4 is no longer in this tree."));
    blocked(&mut page);
    let mut back = issues();
    back[3].parent = 5;
    page.refresh_from(&load(&back));
    assert!(page.lost().unwrap().contains("TEAM-4 is now hidden."));
    page.reset();
    assert_eq!((page.selected, page.lost()), (4, None));
}

#[test]
fn opening_another_issue_keeps_hide_done_and_the_sort_but_no_filter() {
    let mut page = filtered(&[(Facet::Status, name("Blocked"))]);
    page.arrange(|a| {
        a.hide_done = true;
        a.sort.by = SortBy::Title;
    });
    let other = page.navigate(3).unwrap();
    assert!(other.arrangement.filters.is_empty() && other.arrangement.hide_done);
    assert_eq!(other.arrangement.sort.by, SortBy::Title);
    assert_eq!((ids(&other), other.selected), (vec![1, 5, 6, 2, 4, 3], 3));
    assert_eq!(page.tasks(), [1, 2, 4, 6]);
}

fn offers(page: &Page, facet: Facet) -> Vec<Offer> {
    let mut all = page.offers().into_iter();
    all.find(|(of, _)| *of == facet).unwrap().1
}

#[test]
fn offers_list_the_tree_and_keep_chosen_values_that_left_it() {
    let names = |page: &Page, facet| -> Vec<(String, bool)> {
        offers(page, facet).into_iter().map(|offer| (offer.name, offer.present)).collect()
    };
    let listed = |names: &[&str]| -> Vec<(String, bool)> {
        names.iter().map(|name| ((*name).into(), true)).collect()
    };
    let mut page = load(&issues());
    assert_eq!(
        names(&page, Facet::Assignee),
        listed(&["Me", "Unassigned", "Mira Chen", "Sam Lee"])
    );
    assert_eq!(
        names(&page, Facet::Status),
        listed(&["Blocked", "Done", "In Progress", "Open"])
    );
    assert_eq!(names(&page, Facet::Priority), listed(&["High", "Low", "No priority"]));
    assert_eq!(names(&page, Facet::Label), listed(&["backend", "Risky"]));

    page.arrange(|a| {
        a.filters.toggle(Facet::Status, name("Blocked"));
        a.filters.toggle(Facet::Status, id("3"));
        a.filters.toggle(Facet::Status, id("77"));
        a.filters.toggle(Facet::Assignee, id("sam"));
    });
    // A value chosen by ID takes the place of the one with its name.
    let status = offers(&page, Facet::Status);
    assert_eq!((status[1].name.as_str(), &status[1].choice), ("Done", &id("3")));
    assert_eq!((status[4].name.as_str(), status[4].present), ("ID 77", false));
    let mut next = issues();
    next[2] = issue(3, 2, "Retry uploads");
    next[3] = issue(4, 2, "Resume uploads");
    next[5] = issue(6, 5, "Installer");
    page.refresh_from(&load(&next));
    let gone: Vec<_> = page
        .offers()
        .into_iter()
        .flat_map(|(_, offers)| offers)
        .filter(|offer| !offer.present)
        .map(|offer| offer.name)
        .collect();
    assert_eq!(gone, ["ID sam", "Blocked", "ID 77"]);
    page.arrange(|a| a.filters.toggle(Facet::Status, name("blocked")));
    assert!(!page.arrangement.filters.has(Facet::Status, &name("Blocked")));
}

#[test]
fn arrangements_are_stored_as_chosen_text() {
    let mut arrangement = Arrangement::default();
    let stored = |a: &Arrangement| serde_json::to_value(a).unwrap();
    arrangement.filters.toggle(Facet::Assignee, Choice::Me);
    arrangement.filters.toggle(Facet::Priority, Choice::Missing);
    arrangement.filters.toggle(Facet::Status, name("In Progress"));
    arrangement.filters.toggle(Facet::Status, id("3"));
    arrangement.sort.by = SortBy::Priority;
    let value = stored(&arrangement);
    assert_eq!(
        value,
        serde_json::json!({
            "filters": {
                "assignee": ["me"],
                "status": [{"name": "In Progress"}, {"id": {"id": "3"}}],
                "priority": ["missing"],
            },
            "hide_done": false,
            "sort": {"by": "priority", "descending": false},
        })
    );
    assert_eq!(serde_json::from_value::<Arrangement>(value).unwrap(), arrangement);
    for unknown in [
        serde_json::json!({"group": "status"}),
        serde_json::json!({"filters": {"sprint": ["me"]}}),
        serde_json::json!({"sort": {"by": "votes"}}),
    ] {
        assert!(serde_json::from_value::<Arrangement>(unknown).is_err());
    }
}

#[test]
fn names_compare_by_number_and_ignore_case_and_accents() {
    let order = |a: &str, b: &str| natural(&folded(a), &folded(b));
    assert_eq!(order("TEAM-9", "TEAM-10"), Ordering::Less);
    assert_eq!(order("item 007", "ITEM 7"), Ordering::Equal);
    assert_eq!(order("Zoë", "zoe"), Ordering::Equal);
    assert_eq!(order("Åsa", "Bo"), Ordering::Less);
    assert_eq!(order("a", "a1"), Ordering::Less);
    assert!(same_text("ÉCOLE", "école") && !same_text("école", "ecole"));
}
