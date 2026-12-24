//! What an Electron workspace adds to the native one.

use super::{
    undo::{Change, LookChange},
    *,
};
use crate::{
    account_roots::NOT_SELECTED,
    desk::position::{ElectronPlace, MOST_CLOSED, MOST_RECENT},
    electron::{self, Root, Tab, View},
    handoff,
    limits::plural,
    model::{Choice, Facet, SortBy},
    settings::{self, Palette, Spacing, TextSize, Theme},
};
use serde_json::{Map, Value};

/// The longest name a view can have, in bytes.
const LONGEST_NAME: usize = 100;
const MOST_LISTED: usize = 12;

/// One thing the preview says, and more about it.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::account_window) struct Line {
    pub(in crate::account_window) text: String,
    pub(in crate::account_window) more: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::account_window) struct Section {
    pub(in crate::account_window) heading: String,
    pub(in crate::account_window) about: Option<&'static str>,
    pub(in crate::account_window) lines: Vec<Line>,
}

/// An import that waits for a yes.
#[derive(Clone)]
pub(in crate::account_window) struct Plan {
    pub(super) accounts: BTreeMap<String, Change>,
    pub(super) look: Option<LookChange>,
    pub(in crate::account_window) sections: Vec<Section>,
    /// Whether something is here already that the file has too.
    pub(in crate::account_window) known: bool,
    /// Whether more would come along once other accounts are connected or saved.
    pub(in crate::account_window) waiting: bool,
}

impl Plan {
    pub(in crate::account_window) fn is_empty(&self) -> bool {
        self.accounts.is_empty() && self.look.is_none()
    }
    pub(in crate::account_window) fn has_tabs(&self) -> bool {
        let mut after = self.accounts.values().filter_map(|change| change.after.as_ref());
        after.any(|ws| !ws.tabs.is_empty())
    }
    /// The first of `accounts` that something comes along for.
    pub(in crate::account_window) fn first(&self, accounts: &[Account]) -> Option<usize> {
        let changes = |a: &Account| !a.temporary && self.accounts.contains_key(&a.name());
        accounts.iter().position(changes)
    }
}

pub(super) fn line(text: impl Into<String>, more: impl Into<String>) -> Line {
    Line {
        text: text.into(),
        more: Some(more.into()),
    }
}

pub(super) fn listed<T: AsRef<str>>(names: &[T], most: usize) -> String {
    let shown = names.len().min(most);
    let mut text = names[..shown].iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", ");
    if names.len() > shown {
        text.push_str(&format!(" and {} more", names.len() - shown));
    }
    text
}

/// A name as people read it. Something stands in for characters that can't be shown.
pub(super) fn quoted(name: &str) -> String {
    let name = name.replace(char::is_control, "\u{fffd}");
    format!("“{name}”")
}

fn has(roots: &[String], root: &str) -> bool {
    roots.iter().any(|known| known.eq_ignore_ascii_case(root))
}

fn holds(tabs: &[Position], root: &str) -> bool {
    tabs.iter().any(|tab| tab.root.eq_ignore_ascii_case(root))
}

fn note(roots: &mut Vec<String>, root: &str) {
    if !has(roots, root) {
        roots.push(root.to_owned());
    }
}

/// Why roots of an account that is connected here can't come along.
#[derive(Default)]
struct Refused {
    repositories: Vec<String>,
    unselected: Vec<String>,
    unknown: Vec<String>,
}

impl Refused {
    fn root(&mut self, account: &Account, root: &str) -> Option<String> {
        let refused = match account.root(root) {
            Ok(root) => return Some(root),
            Err(NOT_SELECTED) => &mut self.unselected,
            Err(_) if root.contains('/') && !root.contains('#') => &mut self.repositories,
            Err(_) => &mut self.unknown,
        };
        note(refused, root);
        None
    }
}

/// What stays behind, or changes on the way, beyond what `electron::Workspace` counts itself.
#[derive(Default)]
struct Notes {
    refused: Refused,
    several_roots: Vec<String>,
    no_root: Vec<String>,
    renamed: Vec<String>,
    focused: Vec<String>,
    by_priority: Vec<String>,
    links: usize,
    by_id: usize,
    closed: usize,
    recent: usize,
    known: Vec<String>,
}

/// A name no other view of the account has. `None` if a view with the same contents has it. A view
/// whose name can't be shown is called after its issue.
fn free_name(
    views: &BTreeMap<String, SavedView>,
    name: &str,
    view: &SavedView,
) -> Option<String> {
    let cleaned = name.replace(char::is_control, " ");
    let name = Some(cleaned.trim()).filter(|name| !name.is_empty()).unwrap_or(&view.root);
    for number in 1.. {
        let end = match number {
            1 => String::new(),
            _ => format!(" ({number})"),
        };
        let cut = name.floor_char_boundary(LONGEST_NAME - end.len());
        let candidate = format!("{}{end}", name[..cut].trim_end());
        match views.get(&candidate) {
            None => return Some(candidate),
            Some(known) if known == view => return None,
            Some(_) => {}
        }
    }
    unreachable!()
}

fn position(account: &Account, root: String, tab: &Tab) -> Position {
    let selected = tab.selected.as_ref().or(tab.focus.as_ref());
    let place = tab.place.as_ref().map(|place| ElectronPlace {
        expanded: place.expanded.clone(),
        rows: place.rows,
    });
    Position::filtered(root, String::new())
        .arranged(tab.arrangement.clone())
        .from_electron(selected.and_then(|key| account.root(key).ok()), place)
}

fn filters_by_id(tab: &Tab) -> bool {
    let nameless = |(_, choice): (Facet, &Choice)| matches!(choice, Choice::Id { name: None, .. });
    tab.arrangement.filters.iter().any(nameless)
}

/// The only root of a view, if it has one.
fn only_root(view: &View) -> Option<&Root> {
    let (first, rest) = view.roots.split_first()?;
    let same = |other: &Root| {
        other.connection == first.connection && other.root.eq_ignore_ascii_case(&first.root)
    };
    (view.connections.is_empty() && rest.iter().all(same)).then_some(first)
}

/// `before` with everything from the file that is `account`'s and isn't there yet.
fn add(
    account: &Account,
    id: &str,
    before: Workspace,
    file: &electron::Workspace,
    notes: &mut Notes,
) -> (Workspace, Vec<Line>) {
    let mut ws = before;
    let had_tabs = !ws.tabs.is_empty();
    let (tabs, closed) = (ws.tabs.len(), ws.closed.len());
    let (pinned, recent) = (ws.pinned.len(), ws.recent.len());
    let mut names = vec![];
    let mut known = vec![];
    let mut seen = vec![];
    for (index, tab) in file.tabs.iter().enumerate().filter(|(_, tab)| tab.connection == id) {
        let Some(root) = notes.refused.root(account, &tab.root) else {
            continue;
        };
        if has(&seen, &root) {
            continue;
        }
        seen.push(root.clone());
        if holds(&ws.tabs, &root) || holds(&ws.closed, &root) {
            note(&mut known, &root);
            continue;
        }
        notes.by_id += usize::from(filters_by_id(tab));
        notes.links += usize::from(tab.links);
        if let Some(focus) = &tab.focus {
            notes.focused.push(format!("{focus} in {root}"));
        }
        if !had_tabs && file.active == Some(index) {
            ws.active = ws.tabs.len();
        }
        ws.tabs.push(position(account, root, tab));
    }
    let active = file.active.and_then(|index| file.tabs.get(index));
    if !had_tabs && active.is_none_or(|tab| tab.connection != id) {
        // Electron has one active tab for all accounts, so this one gets the tab used last.
        let used = file.recent.iter().filter(|root| root.connection == id);
        let used = used.filter_map(|root| account.root(&root.root).ok());
        let mut found = used.filter_map(|root| {
            ws.tabs.iter().position(|tab| tab.root.eq_ignore_ascii_case(&root))
        });
        ws.active = found.next().unwrap_or(0);
    }
    for tab in file.closed.iter().filter(|tab| tab.connection == id) {
        let Some(root) = notes.refused.root(account, &tab.root) else {
            continue;
        };
        if holds(&ws.tabs, &root) || holds(&ws.closed, &root) {
            if !has(&seen, &root) {
                note(&mut known, &root);
            }
            continue;
        }
        seen.push(root.clone());
        if ws.closed.len() == MOST_CLOSED {
            notes.closed += 1;
            continue;
        }
        notes.by_id += usize::from(filters_by_id(tab));
        if let Some(focus) = &tab.focus {
            notes.focused.push(format!("{focus} in {root}"));
        }
        ws.closed.push(position(account, root, tab));
    }
    for root in file.pinned.iter().filter(|root| root.connection == id) {
        if let Some(root) = notes.refused.root(account, &root.root) {
            if !has(&ws.pinned, &root) {
                ws.pinned.push(root);
            } else if has(&ws.pinned[..pinned], &root) {
                note(&mut known, &root);
            }
        }
    }
    for root in file.recent.iter().filter(|root| root.connection == id) {
        if let Some(root) = notes.refused.root(account, &root.root)
            && !has(&ws.recent, &root)
        {
            if ws.recent.len() == MOST_RECENT {
                notes.recent += 1;
            } else {
                ws.recent.push(root);
            }
        }
    }
    for view in &file.views {
        let Some(root) = only_root(view).filter(|root| root.connection == id) else {
            continue;
        };
        let Some(root) = notes.refused.root(account, &root.root) else {
            continue;
        };
        let saved = SavedView {
            root,
            query: String::new(),
            arrangement: view.arrangement.clone(),
        };
        match free_name(&ws.views, &view.name, &saved) {
            Some(name) => {
                if name != view.name {
                    notes.renamed.push(format!("{} is now {}", quoted(&view.name), quoted(&name)));
                }
                if saved.arrangement.sort.by == SortBy::Priority {
                    notes.by_priority.push(quoted(&name));
                }
                names.push(quoted(&name));
                ws.views.insert(name, saved);
            }
            None => note(&mut known, &quoted(&view.name)),
        }
    }
    let roots = |tabs: &[Position]| tabs.iter().map(|tab| tab.root.clone()).collect::<Vec<_>>();
    let mut lines = vec![];
    for (names, what) in [
        (roots(&ws.tabs[tabs..]), "open tab"),
        (roots(&ws.closed[closed..]), "recently closed tab"),
        (ws.pinned[pinned..].to_vec(), "pinned issue"),
        (ws.recent[recent..].to_vec(), "recent issue"),
        (names, "saved view"),
    ] {
        if !names.is_empty() {
            let count = plural(names.len() as u64, what);
            lines.push(line(count, listed(&names, MOST_LISTED)));
        }
    }
    notes.known.extend(known);
    (ws, lines)
}

/// Everything the file has for one account that isn't connected here.
fn belongings(id: &str, file: &electron::Workspace) -> (Vec<String>, usize) {
    let mut roots = vec![];
    let tabs = file.tabs.iter().chain(&file.closed);
    let tabs = tabs.map(|tab| (&tab.connection, &tab.root));
    let others = file.pinned.iter().chain(&file.recent);
    let others = others.chain(file.views.iter().filter_map(only_root));
    let others = others.map(|root| (&root.connection, &root.root));
    for (connection, root) in tabs.chain(others) {
        if connection == id {
            note(&mut roots, root);
        }
    }
    let views = file.views.iter().filter_map(only_root);
    (roots, views.filter(|root| root.connection == id).count())
}

/// Every account that the file has something for that could move, in its order.
fn mentioned(file: &electron::Workspace) -> Vec<&str> {
    let mut ids: Vec<&str> = vec![];
    let tabs = file.tabs.iter().chain(&file.closed).map(|tab| tab.connection.as_str());
    let roots = file.pinned.iter().chain(&file.recent);
    let roots = roots.chain(file.views.iter().filter_map(only_root));
    for id in tabs.chain(roots.map(|root| root.connection.as_str())) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

fn stranger(id: &str, file: &electron::Workspace) -> Line {
    let kind = match id.split_once(':').map(|(kind, _)| kind) {
        Some("token") => "Jira account with an API token",
        Some("github") => "GitHub account",
        _ => "Jira account you signed in to in the browser",
    };
    let name = file.connections.iter().find(|connection| connection.id == id);
    let name = name.map_or(kind.to_owned(), |connection| {
        let host = connection.url.trim_start_matches("https://");
        format!("{kind}: {} ({host})", connection.name)
    });
    line(name, belongings_listed(id, file))
}

fn belongings_listed(id: &str, file: &electron::Workspace) -> String {
    let (roots, views) = belongings(id, file);
    let mut has = listed(&roots, 40);
    if views > 0 {
        has.push_str(&format!(". Also {}", plural(views as u64, "saved view")));
    }
    has
}

fn from_browser(id: &str) -> bool {
    !["token:", "github:"].iter().any(|kind| id.starts_with(kind))
}

const DEMO: &str = "demo";
const READING: Option<&str> = Some("reading");

fn left_behind(
    file: &electron::Workspace,
    notes: Notes,
    matched: &[(&Account, &str)],
    unused: &[String],
) -> Vec<Line> {
    let mut left = vec![];
    let mut say = |when: bool, text: String, more: &str| {
        if when {
            left.push(line(text, more));
        }
    };
    let Refused {
        repositories,
        unselected,
        unknown,
    } = notes.refused;
    say(
        !unselected.is_empty(),
        format!("Issues in other repositories: {}", listed(&unselected, MOST_LISTED)),
        "You didn't choose these repositories for your GitHub account here. Choose Reconnect on the account, add them, then import again.",
    );
    say(
        !repositories.is_empty(),
        format!("Whole repositories: {}", listed(&repositories, MOST_LISTED)),
        "Canopy opens single issues with everything under them. Open the issues you need from the repository.",
    );
    say(
        !unknown.is_empty(),
        format!("Unknown issues: {}", listed(&unknown, MOST_LISTED)),
        "These don't look like issue keys, so Canopy can't open them.",
    );
    say(
        mentioned(file).contains(&DEMO),
        format!("Issues of the demo: {}", belongings_listed(DEMO, file)),
        "They're samples from Canopy Electron and belong to none of your accounts.",
    );
    say(
        !unused.is_empty(),
        format!("How Canopy looks: {}", listed(unused, MOST_LISTED)),
        "Canopy can't read its own settings file. Choose these in Settings, which also writes a new file.",
    );
    say(
        !notes.several_roots.is_empty(),
        format!("Views of several issues: {}", listed(&notes.several_roots, MOST_LISTED)),
        "A view here shows one issue and everything under it. Save a view for each issue instead.",
    );
    say(
        !notes.no_root.is_empty(),
        format!("Views of whole accounts: {}", listed(&notes.no_root, MOST_LISTED)),
        "A view here shows one issue and everything under it. Open the issue, choose the same filters, then choose Save view.",
    );
    say(
        file.unreadable.views,
        "Saved views".into(),
        "That part of the file is damaged. Canopy Electron can't read it either.",
    );
    let ids: Vec<_> = matched.iter().map(|(_, id)| *id).collect();
    say(
        file.defaults.iter().any(|id| ids.contains(&id.as_str())),
        "The usual filters and sort of each account".into(),
        "The tabs that come along keep theirs. Issues you open later start with nothing hidden, in the provider's order.",
    );
    let arranged = file.arranged.iter().filter_map(|Root { connection, root }| {
        let (account, _) = matched.iter().find(|(_, id)| id == connection)?;
        // Electron keeps these keys in capitals.
        Some(account.root(root).unwrap_or_else(|_| match root.contains('/') {
            true => root.to_lowercase(),
            false => root.clone(),
        }))
    });
    let arranged: Vec<_> = arranged.collect();
    say(
        !arranged.is_empty(),
        format!("Filters and sort of {}", listed(&arranged, MOST_LISTED)),
        "Canopy keeps these only for open and recently closed tabs, and in saved views.",
    );
    say(
        file.unreadable.layouts > 0,
        format!("Filters and sort of {}", plural(file.unreadable.layouts as u64, "more issue")),
        "That part of the file is damaged. Canopy Electron can't read it either.",
    );
    say(
        !notes.focused.is_empty(),
        format!("The focus on part of a tree: {}", listed(&notes.focused, MOST_LISTED)),
        "The tab shows the whole tree.",
    );
    say(
        notes.links > 0,
        "Which linked issues were unfolded".into(),
        "Canopy shows the linked issues under every issue. Choose Linked issues to hide them all.",
    );
    say(
        notes.closed > 0,
        plural(notes.closed as u64, "older closed tab"),
        "Canopy remembers 20 for each account, and what you closed here comes first.",
    );
    say(
        notes.recent > 0,
        plural(notes.recent as u64, "older recent issue"),
        "Canopy remembers 20 for each account, and what you opened here comes first.",
    );
    say(
        file.backup,
        "Selected issues, folds and scroll positions".into(),
        "A backup doesn't have them. Choose workspace.json instead to bring them.",
    );
    say(
        file.titles,
        "Issue titles in your lists".into(),
        "Pinned and recent issues show their keys. Canopy reads the titles again when it opens a tree.",
    );
    say(
        file.layout,
        "Columns, their widths and the size of the side panels".into(),
        "Canopy can't change these yet.",
    );
    say(
        file.shortcuts,
        "Your own keyboard shortcuts".into(),
        "Canopy can't change shortcuts yet.",
    );
    say(
        file.inbox,
        "The inbox, and which changes you've seen".into(),
        "Canopy has no inbox yet. It stays in Canopy Electron.",
    );
    say(
        file.template,
        "Your text for copied issues".into(),
        "Canopy can't change this yet.",
    );
    say(
        file.transitions,
        "Assume matching status transitions, where you turned it off".into(),
        "Canopy doesn't have this setting.",
    );
    left
}

/// How Settings names a stored value, and whether a new profile has it.
fn setting<T: settings::Choice + Default>(value: &str) -> (&str, bool) {
    let known = T::ALL.iter().find(|(_, stored, _)| *stored == value);
    known.map_or((value, false), |(choice, _, label)| (label, *choice == T::default()))
}

/// What an import makes of the look here.
#[derive(Default)]
struct Restyled {
    change: Option<LookChange>,
    taken: Vec<String>,
    /// What stays, because the person chose it here.
    kept: Vec<String>,
    /// What can't be taken, because the settings here can't be read.
    unused: Vec<String>,
}

/// `chosen` are choices made here that aren't in `stored` yet. A settings file that can't be read
/// stays as it is.
fn restyled(
    theirs: &electron::Look,
    stored: std::io::Result<Option<Vec<u8>>>,
    chosen: &Map<String, Value>,
) -> Restyled {
    let before = stored.ok().and_then(|stored| stored.map(String::from_utf8).transpose().ok());
    let settings = before.as_ref().and_then(|text| match text {
        Some(text) => serde_json::from_str::<Map<String, Value>>(text).ok(),
        None => Some(Map::new()),
    });
    let reading = settings.as_ref().and_then(|settings| settings.get("reading"));
    let readable = settings.is_some() && reading.is_none_or(Value::is_object);
    let mut settings = settings.unwrap_or_default();
    let mut here = settings.clone();
    settings::merge(&mut here, chosen);
    let (mut taken, mut kept) = (vec![], vec![]);
    for (name, group, key, value, (label, usual)) in [
        ("theme", None, "theme", &theirs.theme, setting::<Theme>(&theirs.theme)),
        ("palette", None, "palette", &theirs.palette, setting::<Palette>(&theirs.palette)),
        ("text size", READING, "textSize", &theirs.text_size, setting::<TextSize>(&theirs.text_size)),
        ("row spacing", READING, "spacing", &theirs.spacing, setting::<Spacing>(&theirs.spacing)),
    ] {
        let here = group.map_or(here.get(key), |group| here.get(group)?.get(key));
        if let Some(here) = here {
            if here != value {
                kept.push(format!("{name} ({label})"));
            }
        } else if !usual {
            taken.push(format!("{name} ({label})"));
            let value = Map::from_iter([(key.to_owned(), value.as_str().into())]);
            let value = match group {
                Some(group) => Map::from_iter([(group.to_owned(), value.into())]),
                None => value,
            };
            settings::merge(&mut settings, &value);
        }
    }
    if !readable {
        return Restyled {
            unused: taken,
            ..Default::default()
        };
    }
    let after = Some(Value::from(settings).to_string());
    let before = before.flatten();
    Restyled {
        change: (!taken.is_empty()).then_some(LookChange { before, after }),
        taken,
        kept,
        unused: vec![],
    }
}

impl Store {
    /// What `file` would add. Changes nothing. `chosen` are settings that aren't saved yet.
    pub(in crate::account_window) fn plan(
        &self,
        accounts: &[Account],
        file: &electron::Workspace,
        chosen: &Map<String, Value>,
    ) -> Plan {
        let ids: Vec<_> = accounts.iter().map(handoff::connection).collect();
        self.plan_for(accounts, &ids, file, chosen)
    }

    /// The same for accounts whose IDs in Electron are known.
    fn plan_for(
        &self,
        accounts: &[Account],
        ids: &[String],
        file: &electron::Workspace,
        chosen: &Map<String, Value>,
    ) -> Plan {
        let mut matched = vec![];
        let mut session = vec![];
        let mut connect = vec![];
        let mut browser = vec![];
        for id in mentioned(file).into_iter().filter(|id| *id != DEMO) {
            let same = accounts.iter().zip(ids).filter(|(_, known)| *known == id);
            let same = same.map(|(account, _)| account);
            let (passing, saved): (Vec<_>, Vec<_>) = same.partition(|account| account.temporary);
            match (&saved[..], &passing[..]) {
                ([account], _) => matched.push((*account, id)),
                ([], [account, ..]) => {
                    session.push(Line { text: account_label(account), ..stranger(id, file) });
                }
                // Two accounts with one ID can't be told apart, so neither gets anything.
                _ if from_browser(id) => browser.push(stranger(id, file)),
                _ => connect.push(stranger(id, file)),
            }
        }
        let mut notes = Notes::default();
        for view in file.views.iter().filter(|view| only_root(view).is_none()) {
            if view.roots.is_empty() || !view.connections.is_empty() {
                notes.no_root.push(quoted(&view.name));
            } else {
                notes.several_roots.push(quoted(&view.name));
            }
        }
        let mut changed = BTreeMap::new();
        let mut moves = vec![];
        for (account, id) in &matched {
            let before = self.get(account).cloned();
            let here = before.clone().unwrap_or_default();
            let (after, lines) = add(account, id, here, file, &mut notes);
            if !lines.is_empty() {
                changed.insert(account.name(), Change { before, after: Some(after) });
                moves.push(Line {
                    text: account_label(account),
                    more: None,
                });
                moves.extend(lines);
            }
        }
        let stored = read(&self.profile.settings());
        let Restyled { change: look, taken, kept, unused } = restyled(&file.look, stored, chosen);
        if !taken.is_empty() {
            moves.push(line("How Canopy looks", listed(&taken, MOST_LISTED)));
        }
        let mut also = vec![];
        if !kept.is_empty() {
            also.push(line(
                format!("Your settings here stay. Not used: {}", listed(&kept, MOST_LISTED)),
                "You already chose these in Settings.",
            ));
        }
        if !notes.renamed.is_empty() {
            also.push(line(
                format!("New names: {}", listed(&notes.renamed, MOST_LISTED)),
                "A view here already has the name, or the name is too long or can't be shown.",
            ));
        }
        if !notes.by_priority.is_empty() {
            also.push(line(
                format!("Saved views sorted by priority: {}", listed(&notes.by_priority, MOST_LISTED)),
                "Canopy puts the most urgent issues first. Canopy Electron sorts these views by the name of the priority.",
            ));
        }
        if notes.by_id > 0 {
            also.push(line(
                format!("Status and priority filters in {}", plural(notes.by_id as u64, "tab")),
                "They work at once, but show a number such as “ID 10001” until the tree is loaded.",
            ));
        }
        let adds = !changed.is_empty() || look.is_some();
        if adds && matches!(self.last_import(accounts), Ok(Some(_))) {
            also.push(line(
                "You can undo only the latest import",
                "What you imported before stays, even if you undo this one.",
            ));
        }
        let known = !notes.known.is_empty();
        if known {
            also.push(line(
                format!("Already here: {}", listed(&notes.known, MOST_LISTED)),
                "Canopy leaves these as they are.",
            ));
        }
        let waiting = !connect.is_empty() || !session.is_empty();
        let sections = [
            Section { heading: "What comes along".into(), about: None, lines: moves },
            Section { heading: "Good to know".into(), about: None, lines: also },
            Section {
                heading: "Connect these accounts first".into(),
                about: Some("Canopy doesn't bring sign-ins. Connect each account here, then import again. Nothing is added twice."),
                lines: connect,
            },
            Section {
                heading: "Save these accounts first".into(),
                about: Some("They're connected for this session only, so Canopy can't keep anything for them. Disconnect each one, connect it again with Connect, then import again."),
                lines: session,
            },
            Section {
                heading: "Browser sign-ins".into(),
                about: Some("Canopy can't tell which account here belongs to a browser sign-in, so it can't bring these. Connect the Jira site with an API token, then open the issues yourself."),
                lines: browser,
            },
            Section {
                heading: "What stays behind".into(),
                about: Some("All of it is still in Canopy Electron."),
                lines: left_behind(file, notes, &matched, &unused),
            },
        ];
        Plan {
            accounts: changed,
            look,
            sections: sections.into_iter().filter(|section| !section.lines.is_empty()).collect(),
            known,
            waiting,
        }
    }
}

#[cfg(test)]
#[path = "import_tests.rs"]
pub(super) mod tests;

#[cfg(test)]
#[path = "import_rehearsal.rs"]
mod rehearsal;
