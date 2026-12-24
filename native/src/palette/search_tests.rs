use super::*;
use crate::{
    commands::{Command, Group},
    palette::Run,
};
use std::rc::Rc;

fn page(rows: &[(&str, Option<&str>, &str)]) -> Page {
    let rows = rows.iter().enumerate().map(|(n, (key, parent, title))| {
        serde_json::json!({
            "id": format!("{}", n + 1), "key": key, "parent": parent, "title": title, "body": null,
            "status": "Active", "done": false, "who": "Sam", "priority": null,
        })
    });
    let rows = serde_json::from_value(rows.collect()).unwrap();
    crate::live::jira_for("example.atlassian.net:me", rows).unwrap()
}

fn contents(entries: Vec<Entry>, trees: Vec<Page>) -> Contents {
    Contents {
        entries,
        trees,
        open: Rc::new(|_, _, _, _| {}),
        held: None,
        close_menus: Rc::new(|_, _| {}),
    }
}

fn entry(group: Group, name: &str) -> Entry {
    let run: Run = Rc::new(|_, _| {});
    Entry::new(group, name, run)
}

/// The names of what is found for `text`, in order.
fn find(contents: &Contents, text: &str) -> Vec<String> {
    let (found, total) = match text {
        "" => start(contents),
        text => Index::new(contents).find(text, contents),
    };
    assert!(total >= found.len());
    let name = |found: Found| match found {
        Found::Entry(ix) => contents.entries[ix].name.clone(),
        Found::Issue { tree, id } => contents.trees[tree].heading(id).0.to_owned(),
    };
    found.into_iter().map(name).collect()
}

fn harbor() -> Contents {
    contents(
        vec![
            entry(Group::View, "Next tasks"),
            entry(Group::Find, "Reset filters"),
            entry(Group::Tabs, "TEAM-1  Harbor").key("TEAM-1"),
            entry(Group::Filters, "Status: Zurückgestellt").quiet(),
        ],
        vec![page(&[
            ("TEAM-1", None, "Harbor"),
            ("TEAM-12", Some("TEAM-1"), "Reset the crane"),
            ("TEAM-2", Some("TEAM-1"), "Next harbor tasks"),
            ("TEAM-120", Some("TEAM-1"), "Überprüfung café"),
        ])],
    )
}

#[test]
fn case_accents_and_the_order_of_words_do_not_matter() {
    let all = harbor();
    for text in ["uberprufung cafe", "CAFÉ Überprüfung", "  café   über ", "cafe\u{301}"] {
        assert_eq!(find(&all, text), ["TEAM-120"], "{text}");
    }
    assert_eq!(find(&all, "zuruckgestellt"), ["Status: Zurückgestellt"]);
    assert_eq!(find(&all, "tasks next"), ["Next tasks", "TEAM-2"]);
    // Every word has to be there.
    assert_eq!(find(&all, "next crane"), [""; 0]);
}

#[test]
fn exact_keys_come_first() {
    let all = harbor();
    assert_eq!(
        find(&all, "team-12"),
        ["TEAM-12", "TEAM-120"]
    );
    // The number alone is enough.
    assert_eq!(find(&all, "12"), ["TEAM-12", "TEAM-120"]);
    assert_eq!(find(&all, "TEAM-1"), ["TEAM-1  Harbor", "TEAM-1", "TEAM-12", "TEAM-120"]);
    // Neither an action nor a key that sorts before it gets in front.
    let all = contents(
        vec![
            entry(Group::Tabs, "OPS-120  Dock").key("OPS-120"),
            entry(Group::Appearance, "Team colors"),
        ],
        vec![
            page(&[("OPS-120", None, "Dock")]),
            page(&[("TEAM-12", None, "Harbor"), ("TEAM-120", Some("TEAM-12"), "Pier")]),
        ],
    );
    assert_eq!(find(&all, "12"), ["TEAM-12", "OPS-120  Dock", "OPS-120", "TEAM-120"]);
    assert_eq!(find(&all, "team"), ["TEAM-12", "TEAM-120", "Team colors"]);
    let all = contents(
        vec![entry(Group::Tabs, "TEAM-120  Pier").key("TEAM-120")],
        vec![page(&[("TEAM-12", None, "Harbor"), ("TEAM-120", Some("TEAM-12"), "Pier")])],
    );
    assert_eq!(find(&all, "team-12"), ["TEAM-12", "TEAM-120  Pier", "TEAM-120"]);
}

#[test]
fn the_rest_follows_how_well_it_fits() {
    let all = contents(
        vec![
            entry(Group::Appearance, "The parts"),
            entry(Group::View, "Unparted"),
            entry(Group::View, "Some parts"),
            entry(Group::Tabs, "Parts of it"),
            entry(Group::Find, "Parts"),
        ],
        vec![page(&[
            ("TEAM-10", None, "Parts of a pump"),
            ("TEAM-9", Some("TEAM-10"), "Parts"),
            ("TEAM-100", Some("TEAM-10"), "All parts"),
            ("TEAM-11", Some("TEAM-10"), "Counterparts"),
            ("TEAM-20", Some("TEAM-10"), "Spare parts"),
        ])],
    );
    let order = [
        // The whole name, then names that begin with it, then a word that does.
        "Parts", "TEAM-9", "Parts of it", "TEAM-10", "Some parts", "The parts", "TEAM-20", "TEAM-100",
        // Inside a word.
        "TEAM-11",
    ];
    assert_eq!(find(&all, "parts"), order);
    assert_eq!(find(&all, "part")[..2], ["Parts", "Parts of it"]);
}

#[test]
fn the_list_ends_and_says_how_much_there_is() {
    let titles: Vec<_> = (1..=130).map(|n| format!("TEAM-{n}")).collect();
    let rows: Vec<_> = titles
        .iter()
        .map(|key| (key.as_str(), (key != "TEAM-1").then_some("TEAM-1"), "Same words"))
        .collect();
    let all = contents(vec![entry(Group::View, "Same words too")], vec![page(&rows)]);
    let index = Index::new(&all);
    let (found, total) = index.find("same", &all);
    assert_eq!((found.len(), total), (MOST, 131));
    // The best ones are kept, in their order.
    let names = find(&all, "same");
    assert_eq!(names[0], "Same words too");
    assert_eq!(names[1..4], ["TEAM-1", "TEAM-2", "TEAM-3"]);
    assert_eq!(names[49], "TEAM-49");
}

#[test]
fn nothing_typed_shows_the_actions_by_group() {
    let mut all = harbor();
    all.entries.push(entry(Group::View, "Back"));
    let names = ["Next tasks", "Back", "Reset filters", "TEAM-1  Harbor"];
    assert_eq!(find(&all, ""), names);
    let more: Vec<_> = (0..60).map(|n| entry(Group::App, &format!("More {n}"))).collect();
    all.entries.extend(more);
    let (found, total) = start(&all);
    assert_eq!((found.len(), total), (MOST, 64));
    assert!(Command::ALL.len() > MOST);
}
