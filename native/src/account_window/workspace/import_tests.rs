use super::*;
use std::prelude::v1::test;
use crate::{
    electron::{
        Connection,
        tests::{github, jira},
    },
    profile::{Profile, tests::Home},
};

pub(in crate::account_window::workspace) fn accounts() -> Vec<Account> {
    let account = |id: &str, label: &str, credentials| Account {
        credentials,
        id: id.into(),
        label: label.into(),
        temporary: false,
        limit: Default::default(),
        stop: Default::default(),
    };
    vec![
        account(
            "557058:sample",
            "Mira",
            Credentials {
                provider: "jira".into(),
                site: "harbor-sample.atlassian.net".into(),
                email: "mira@example.invalid".into(),
                ..Default::default()
            },
        ),
        account(
            "42",
            "Mira-Sample",
            Credentials {
                provider: "github".into(),
                repositories: vec!["harbor/lantern".into(), "harbor/meadow".into()],
                ..Default::default()
            },
        ),
    ]
}

pub(in crate::account_window::workspace) fn store(profile: &Profile) -> Store {
    let mut store = Store::new(profile);
    store.refresh().unwrap();
    store
}

fn after(plan: &Plan, account: &Account) -> Workspace {
    plan.accounts[&account.name()].after.clone().unwrap()
}

fn roots(tabs: &[Position]) -> Vec<&str> {
    tabs.iter().map(|tab| tab.root.as_str()).collect()
}

/// The preview as people read it.
pub(in crate::account_window) fn text(sections: &[Section]) -> String {
    let mut text = String::new();
    for section in sections {
        text.push_str(&format!("{}\n", section.heading));
        if let Some(about) = section.about {
            text.push_str(&format!("  {about}\n"));
        }
        for line in &section.lines {
            text.push_str(&format!("  - {}\n", line.text));
            if let Some(more) = &line.more {
                text.push_str(&format!("    {more}\n"));
            }
        }
    }
    text
}

fn section<'a>(plan: &'a Plan, heading: &str) -> &'a [Line] {
    let found = plan.sections.iter().find(|section| section.heading == heading);
    found.map_or(&[], |section| &section.lines)
}

/// What the preview says about the line that starts with `text`.
fn told(plan: &Plan, heading: &str, text: &str) -> String {
    let lines = section(plan, heading).iter();
    let mut lines = lines.map(|line| format!("{} | {}", line.text, line.more.as_deref().unwrap_or_default()));
    let found = lines.find(|line| line.starts_with(text));
    found.unwrap_or_else(|| panic!("no {text:?} in {heading:?}:\n{}", self::text(&plan.sections)))
}

/// A file with nothing in it.
fn nothing() -> electron::Workspace {
    let mut file = jira();
    (file.tabs, file.closed, file.pinned) = Default::default();
    (file.recent, file.views, file.arranged, file.defaults) = Default::default();
    file.active = None;
    file.look = serde_json::from_value(serde_json::json!({
        "theme": "system", "palette": "default", "textSize": "medium", "spacing": "comfortable"
    }))
    .unwrap();
    (file.layout, file.shortcuts, file.inbox) = Default::default();
    (file.template, file.titles) = Default::default();
    file
}

fn tab(account: &Account, root: &str) -> Tab {
    Tab {
        connection: handoff::connection(account),
        root: root.into(),
        arrangement: Default::default(),
        place: None,
        selected: None,
        focus: None,
        links: false,
    }
}

fn root(account: &Account, key: &str) -> Root {
    Root {
        connection: handoff::connection(account),
        root: key.into(),
    }
}

fn view(account: &Account, name: &str, key: &str) -> View {
    View {
        name: name.into(),
        roots: vec![root(account, key)],
        connections: vec![],
        arrangement: Default::default(),
    }
}

#[test]
fn everything_of_a_large_workspace_that_native_has_room_for_moves() {
    let home = Home::new();
    let store = store(&home.default());
    let accounts = accounts();
    for (account, file) in accounts.iter().zip([jira(), github()]) {
        let plan = store.plan(&accounts, &file, &Map::new());
        assert_eq!(plan.accounts.keys().collect::<Vec<_>>(), [&account.name()]);
        let after = after(&plan, account);
        let id = handoff::connection(account);
        let own = |tabs: &[Tab]| -> Vec<String> {
            let mut own: Vec<String> = vec![];
            for tab in tabs.iter().filter(|tab| tab.connection == id) {
                if let Ok(root) = account.root(&tab.root) && !own.contains(&root) {
                    own.push(root);
                }
            }
            own
        };
        assert_eq!(roots(&after.tabs), own(&file.tabs));
        assert_eq!(roots(&after.closed), own(&file.closed));
        assert!(after.tabs.len() > 20 && after.closed.len() > 10);
        assert_eq!(after.pinned.len(), 7);
        assert!(!after.recent.is_empty() && after.recent.len() <= MOST_RECENT);
        assert_eq!(after.tabs[after.active].root, file.tabs[file.active.unwrap()].root);
        assert_eq!(after.views.len(), 4);
        assert!(after.views.contains_key("Unowned (2)"));
        for (name, view) in &after.views {
            assert!(name.len() <= LONGEST_NAME && !view.root.is_empty());
        }
        for tab in &after.tabs {
            let theirs = file.tabs.iter().find(|t| t.root == tab.root).unwrap();
            assert_eq!(tab.arrangement, theirs.arrangement);
        }
        // What is written can be read again.
        let written = encode(&BTreeMap::from([(account.name(), after.clone())])).unwrap();
        assert!(decode(&written).unwrap()[&account.name()] == after);
    }
}

#[test]
fn only_the_very_same_account_gets_anything() {
    let home = Home::new();
    let store = store(&home.default());
    let same = accounts().remove(0);
    let moves = |accounts: &[Account]| {
        let plan = store.plan(accounts, &jira(), &Map::new());
        assert_eq!(plan.accounts.is_empty(), section(&plan, "Connect these accounts first").len() == 1);
        !plan.accounts.is_empty()
    };
    assert!(moves(&[same.clone()]));
    // The same name at the same site is still someone else.
    let mut other = same.clone();
    other.id = "557058:other".into();
    assert!(!moves(&[other]));
    let mut other = same.clone();
    other.credentials.site = "harbor-sample-2.atlassian.net".into();
    assert!(!moves(&[other]));
    // One of two that can't be told apart might be the wrong one.
    assert!(!moves(&[same.clone(), same]));

    let same = accounts().remove(1);
    let mut other = same.clone();
    other.label = "Mira-Sample-2".into();
    assert!(store.plan(&[other], &github(), &Map::new()).accounts.is_empty());
    let mut other = same;
    other.credentials.repositories = vec!["another/lantern".into()];
    assert!(store.plan(&[other], &github(), &Map::new()).accounts.is_empty());
}

#[test]
fn accounts_that_do_not_match_are_listed_with_their_roots() {
    let home = Home::new();
    let store = store(&home.default());
    let plan = store.plan(&[], &jira(), &Map::new());
    assert!(plan.accounts.is_empty());
    let first = told(&plan, "Connect these accounts first", "Jira account with an API token");
    assert!(first.contains("HARBOR-100, HARBOR-300") && first.contains("4 saved views"), "{first}");
    let browser = told(&plan, "Browser sign-ins", "Jira account you signed in to in the browser");
    assert!(browser.contains("COVE-7") && browser.contains("1 saved view"), "{browser}");
    let elsewhere = |heading| text(&[Section { heading: "".into(), about: None, lines: section(&plan, heading).into() }]);
    for heading in ["Connect these accounts first", "Browser sign-ins"] {
        assert!(!elsewhere(heading).contains("CAN-100"), "Electron's demo is no account");
    }

    let mut file = github();
    file.backup = true;
    file.connections = vec![Connection {
        id: handoff::connection(&accounts()[1]),
        name: "Mira-Sample".into(),
        url: "https://github.com".into(),
    }];
    let plan = store.plan(&accounts()[..1], &file, &Map::new());
    told(&plan, "Connect these accounts first", "GitHub account: Mira-Sample (github.com)");
}

#[test]
fn an_account_for_this_session_only_is_not_touched() {
    let home = Home::new();
    let store = store(&home.default());
    let mut accounts = accounts();
    accounts[0].temporary = true;
    let plan = store.plan(&accounts, &jira(), &Map::new());
    assert!(plan.accounts.is_empty());
    assert_eq!(section(&plan, "Save these accounts first").len(), 1);
    assert!(section(&plan, "Connect these accounts first").is_empty());
    // One that is saved as well gets everything.
    accounts.push(super::tests::accounts().remove(0));
    let plan = store.plan(&accounts, &jira(), &Map::new());
    assert_eq!(plan.accounts.len(), 1);
    assert!(section(&plan, "Save these accounts first").is_empty());
}

#[test]
fn what_is_here_already_stays_as_it_is_and_comes_first() {
    let home = Home::new();
    let mut store = store(&home.default());
    let accounts = accounts();
    let a = &accounts[0];
    let mine = |root: &str| Position::filtered(root.into(), "mine".into());
    let numbered = |from: usize, count| (from..from + count).map(|n| format!("MINE-{n}"));
    let before = Workspace {
        tabs: vec![mine("MINE-1"), mine("OPEN-1")],
        active: 1,
        views: BTreeMap::from([
            ("Same".into(), SavedView { root: "VIEW-1".into(), ..Default::default() }),
            ("Taken".into(), SavedView { root: "MINE-1".into(), ..Default::default() }),
        ]),
        pinned: vec!["MINE-1".into(), "PIN-1".into()],
        recent: numbered(1, 19).collect(),
        closed: std::iter::once("CLOSED-1".into()).chain(numbered(100, 18)).map(|root| mine(&root)).collect(),
    };
    store.put(a, Some(before.clone())).unwrap();
    let mut file = nothing();
    file.tabs = ["open-1", "NEW-1", "CLOSED-1", "new-1"].map(|root| tab(a, root)).into();
    file.active = Some(1);
    file.closed = ["MINE-1", "NEW-1", "NEW-2", "NEW-3"].map(|root| tab(a, root)).into();
    file.pinned = ["PIN-1", "NEW-1"].map(|key| root(a, key)).into();
    file.recent = ["MINE-3", "NEW-1", "NEW-2"].map(|key| root(a, key)).into();
    file.views = vec![view(a, "Same", "VIEW-1"), view(a, "Taken", "VIEW-1"), view(a, "New", "VIEW-1")];

    let plan = store.plan(&accounts, &file, &Map::new());
    let now = after(&plan, a);
    assert_eq!(roots(&now.tabs), ["MINE-1", "OPEN-1", "NEW-1"]);
    assert!(now.tabs[..2] == before.tabs[..], "the native tabs are untouched");
    assert_eq!(now.active, 1);
    assert_eq!(roots(&now.closed)[19..], ["NEW-2"]);
    assert!(now.closed[..19] == before.closed[..]);
    assert_eq!(now.pinned, ["MINE-1", "PIN-1", "NEW-1"]);
    assert_eq!(now.recent[..19], before.recent[..]);
    assert_eq!(now.recent[19..], ["NEW-1"]);
    assert_eq!(now.views.keys().collect::<Vec<_>>(), ["New", "Same", "Taken", "Taken (2)"]);
    assert!(before.views.iter().all(|(name, view)| now.views[name] == *view));
    let here = told(&plan, "Good to know", "Already here");
    assert!(here.contains("OPEN-1, CLOSED-1, MINE-1, PIN-1, “Same”"), "{here}");
    told(&plan, "Good to know", "New names: “Taken” is now “Taken (2)”");
    told(&plan, "What stays behind", "1 older closed tab");
    told(&plan, "What stays behind", "1 older recent issue");
    // Not even without a tab that was active in Electron.
    file.active = None;
    file.recent = vec![root(a, "NEW-1")];
    assert_eq!(after(&store.plan(&accounts, &file, &Map::new()), a).active, 1);
}

#[test]
fn importing_twice_adds_nothing_twice() {
    let home = Home::new();
    let mut store = store(&home.default());
    let accounts = accounts();
    for file in [jira(), github()] {
        let plan = store.plan(&accounts, &file, &Map::new());
        store.import(&plan, Path::new("/file"), SystemTime::now()).unwrap();
        let again = store.plan(&accounts, &file, &Map::new());
        assert!(again.is_empty(), "{}", text(&again.sections));
        assert!(again.known);
        assert!(section(&again, "What comes along").is_empty());
    }
}

#[test]
fn the_tab_that_was_active_is_active_again() {
    let home = Home::new();
    let store = store(&home.default());
    let accounts = accounts();
    let [a, b] = &accounts[..] else { unreachable!() };
    let mut file = nothing();
    file.tabs = vec![tab(a, "A-1"), tab(b, "harbor/lantern#1"), tab(b, "harbor/lantern#2"), tab(a, "A-2")];
    file.active = Some(3);
    file.recent = vec![root(a, "A-1"), root(b, "harbor/meadow#9"), root(b, "harbor/lantern#2")];
    let plan = store.plan(&accounts, &file, &Map::new());
    assert_eq!((after(&plan, a).active, after(&plan, b).active), (1, 1));
    // A tab that can't come along leaves no gap.
    file.tabs[0].root = "nonsense".into();
    assert_eq!(after(&store.plan(&accounts, &file, &Map::new()), a).active, 0);
    file.recent.clear();
    file.active = None;
    let plan = store.plan(&accounts, &file, &Map::new());
    assert_eq!((after(&plan, a).active, after(&plan, b).active), (0, 0));
}

#[test]
fn view_names_are_ones_that_can_be_saved_here() {
    let named = |taken: &[&str], name: &str| {
        let views = taken.iter().map(|name| {
            let view = SavedView { root: "OTHER-1".into(), ..Default::default() };
            (name.to_string(), view)
        });
        free_name(&views.collect(), name, &SavedView::default()).unwrap()
    };
    assert_eq!(named(&[], "  two\u{7}words "), "two words");
    assert_eq!(named(&["A", "A (2)"], "A"), "A (3)");
    let long = "é".repeat(80);
    assert_eq!(named(&[], &long), "é".repeat(50));
    let second = named(&[&"é".repeat(50)], &long);
    assert!(second.len() <= LONGEST_NAME && second.ends_with("é (2)"), "{second}");
}

#[test]
fn everything_left_behind_has_a_reason() {
    let home = Home::new();
    let store = store(&home.default());
    let accounts = accounts();
    let plan = store.plan(&accounts, &github(), &Map::new());
    let left = |text: &str| told(&plan, "What stays behind", text);
    assert!(left("Issues in other repositories: harbor/quarry#8").contains("Reconnect"));
    assert!(left("Whole repositories: harbor/lantern |").contains("single issues"));
    left("Views of several issues: “Two roots”, “Two accounts”");
    left("Views of whole accounts: “Assigned to me”, “Blocked”, “Needs review”");
    left("The usual filters and sort of each account");
    left("Filters and sort of harbor/");
    left("Issue titles in your lists");
    left("Columns, their widths");
    left("Your own keyboard shortcuts");
    left("The inbox");
    left("Your text for copied issues");
    told(&plan, "Good to know", "Status and priority filters in ");

    let a = &accounts[0];
    let mut file = nothing();
    file.tabs = vec![tab(a, "A-1"), tab(a, "?")];
    file.tabs[0].focus = Some("A-7".into());
    file.tabs[0].links = true;
    file.views = vec![view(a, "Both", "A-1")];
    file.views[0].connections = vec![handoff::connection(a)];
    file.backup = true;
    file.transitions = true;
    file.unreadable = electron::Unreadable { views: true, layouts: 2 };
    let plan = store.plan(&accounts, &file, &Map::new());
    let left = |text: &str| told(&plan, "What stays behind", text);
    left("Unknown issues: ?");
    left("Views of whole accounts: “Both”");
    left("The focus on part of a tree: A-7 in A-1");
    left("Which linked issues were unfolded");
    left("Selected issues, folds and scroll positions");
    left("Assume matching status transitions");
    left("Saved views |");
    left("Filters and sort of 2 more issues");
}

#[test]
fn a_file_with_nothing_in_it_adds_nothing() {
    let home = Home::new();
    let store = store(&home.default());
    let plan = store.plan(&accounts(), &nothing(), &Map::new());
    assert!(plan.is_empty() && !plan.known && plan.sections.is_empty(), "{}", text(&plan.sections));
}

#[test]
fn the_look_is_taken_only_where_nothing_was_chosen_here() {
    let theirs = jira().look;
    let chosen = |here: Option<&str>, chosen: Value| {
        let here = here.map(|text| text.as_bytes().to_vec());
        restyled(&theirs, Ok(here), chosen.as_object().unwrap())
    };
    let look = |here| chosen(here, serde_json::json!({}));
    let json = |text: Option<String>| serde_json::from_str::<Value>(&text.unwrap()).unwrap();
    let all = look(None);
    let change = all.change.unwrap();
    assert_eq!(change.before, None);
    assert_eq!(
        json(change.after),
        serde_json::json!({
            "theme": "dark", "palette": "forest",
            "reading": {"textSize": "large", "spacing": "compact"}
        })
    );
    assert_eq!((all.taken.len(), all.kept.len(), all.unused.len()), (4, 0, 0));

    // Choosing the system's theme is a choice too. Anything unknown stays.
    let here = r#"{"theme":"system","reading":{"textSize":"large","more":1},"later":[2]}"#;
    let some = look(Some(here));
    let change = some.change.unwrap();
    assert_eq!(change.before.as_deref(), Some(here));
    assert_eq!(
        json(change.after),
        serde_json::json!({
            "theme": "system", "palette": "forest", "later": [2],
            "reading": {"textSize": "large", "spacing": "compact", "more": 1}
        })
    );
    assert_eq!(some.taken, ["palette (Forest)", "row spacing (Compact)"]);
    assert_eq!(some.kept, ["theme (Dark)"]);

    // A choice that isn't saved yet counts, and saving it is not the import's business.
    let unsaved = serde_json::json!({"palette": "ocean", "reading": {"spacing": "comfortable"}});
    let some = chosen(Some(r#"{"reading":{"textSize":"small"}}"#), unsaved);
    assert_eq!(
        json(some.change.unwrap().after),
        serde_json::json!({"theme": "dark", "reading": {"textSize": "small"}})
    );
    assert_eq!(some.kept, ["palette (Forest)", "text size (Large)", "row spacing (Compact)"]);
    assert!(restyled(&nothing().look, Ok(None), &Map::new()).change.is_none());
}

#[test]
fn a_view_whose_name_cannot_be_shown_is_named_after_its_issue() {
    let home = Home::new();
    let mut store = store(&home.default());
    let accounts = accounts();
    let a = &accounts[0];
    let mut file = nothing();
    let mut other = view(a, "\u{7f}\0", "A-1");
    other.arrangement.hide_done = true;
    file.views = vec![view(a, "\u{1}", "A-1"), other, view(a, " \u{85}", "A-2")];
    let plan = store.plan(&accounts, &file, &Map::new());
    let now = after(&plan, a);
    assert_eq!(now.views.keys().collect::<Vec<_>>(), ["A-1", "A-1 (2)", "A-2"]);
    let told = told(&plan, "Good to know", "New names");
    assert!(told.contains("“\u{fffd}” is now “A-1”, “\u{fffd}\u{fffd}” is now “A-1 (2)”"), "{told}");
    store.import(&plan, Path::new("/x"), SystemTime::now()).unwrap();
    assert!(super::tests::store(&home.default()).data == store.data);
    assert!(store.plan(&accounts, &file, &Map::new()).is_empty(), "nothing is added twice");
}

#[test]
fn a_view_that_sorts_by_priority_is_named_because_the_order_differs() {
    let home = Home::new();
    let store = store(&home.default());
    let accounts = accounts();
    let plan = store.plan(&accounts, &jira(), &Map::new());
    let told = told(&plan, "Good to know", "Saved views sorted by priority: “Unowned”");
    assert!(told.contains("most urgent") && told.contains("name"), "{told}");
    assert_eq!(told.matches('“').count(), 1, "{told}");
}

#[test]
fn what_the_demo_has_is_named() {
    let home = Home::new();
    let store = store(&home.default());
    let plan = store.plan(&accounts(), &jira(), &Map::new());
    told(&plan, "What stays behind", "Issues of the demo: CAN-100 |");
    let mut file = nothing();
    file.views = vec![view(&accounts()[0], "Demo", "CAN-1")];
    file.views[0].roots[0].connection = DEMO.into();
    let plan = store.plan(&accounts(), &file, &Map::new());
    told(&plan, "What stays behind", "Issues of the demo: CAN-1. Also 1 saved view |");
    assert!(plan.is_empty());
}

#[test]
fn the_focus_of_a_closed_tab_is_named() {
    let home = Home::new();
    let store = store(&home.default());
    let accounts = accounts();
    let mut file = nothing();
    file.closed = vec![tab(&accounts[0], "A-1")];
    file.closed[0].focus = Some("A-7".into());
    told(&store.plan(&accounts, &file, &Map::new()), "What stays behind", "The focus on part of a tree: A-7 in A-1");
}

#[test]
fn the_look_is_named_when_the_settings_here_cannot_be_read() {
    let home = Home::new();
    let profile = home.default();
    let store = store(&profile);
    let left = "How Canopy looks: theme (Dark), palette (Forest), text size (Large), row spacing (Compact)";
    let says = || told(&store.plan(&accounts(), &jira(), &Map::new()), "What stays behind", left);
    fs::create_dir_all(profile.settings()).unwrap();
    assert!(says().contains("Settings"), "a folder is in its place");
    fs::remove_dir(profile.settings()).unwrap();
    for damaged in [&b"{"[..], b"[]", br#"{"reading":1}"#, b"\xff"] {
        fs::write(profile.settings(), damaged).unwrap();
        says();
        assert!(store.plan(&accounts(), &jira(), &Map::new()).look.is_none());
    }
    let mut file = jira();
    file.look = nothing().look;
    assert!(!text(&store.plan(&accounts(), &file, &Map::new()).sections).contains("How Canopy looks"));
}
