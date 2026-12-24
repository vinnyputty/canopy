pub(super) mod import;
pub(super) mod undo;

use super::*;
use crate::{
    desk::{
        freshness::slot,
        position::{Ask, Goal, Position, Sights, visit},
    },
    live::intern_name,
    model::Arrangement,
    profile::Lock,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, TryLockError},
    io::ErrorKind,
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Workspace {
    tabs: Vec<Position>,
    active: usize,
    pub(super) views: BTreeMap<String, SavedView>,
    /// In the order they were pinned.
    #[serde(default)]
    pub(super) pinned: Vec<String>,
    /// Newest first.
    #[serde(default)]
    pub(super) recent: Vec<String>,
    /// Newest first. None of these roots has a tab.
    #[serde(default)]
    pub(super) closed: Vec<Position>,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedView {
    pub(super) root: String,
    query: String,
    arrangement: Arrangement,
}

impl SavedView {
    fn about(&self) -> String {
        let mut about = format!("{}   {}", self.root, self.query).trim_end().to_owned();
        for part in crate::desk::arrangement_summary(&self.arrangement) {
            about.push_str(&format!("   ·   {part}"));
        }
        about
    }
    pub(super) fn goal(&self) -> Goal {
        Goal::View(self.query.clone(), self.arrangement.clone())
    }
    fn position(&self) -> Position {
        Position::filtered(self.root.clone(), self.query.clone()).arranged(self.arrangement.clone())
    }
}

/// The accounts of the first file format, which was not numbered.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FirstWorkspace {
    tabs: Vec<Position>,
    active: usize,
    views: BTreeMap<String, (String, String)>,
}

impl From<FirstWorkspace> for Workspace {
    fn from(first: FirstWorkspace) -> Self {
        let views = first.views.into_iter().map(|(name, (root, query))| {
            let view = SavedView {
                root,
                query,
                ..SavedView::default()
            };
            (name, view)
        });
        Self {
            tabs: first.tabs,
            active: first.active,
            views: views.collect(),
            ..Self::default()
        }
    }
}

const VERSION: u32 = 3;
/// The version before positions could come from Electron.
const EARLIEST: u32 = 2;

#[derive(Serialize)]
struct NewFile<'a> {
    version: u32,
    accounts: &'a BTreeMap<String, Workspace>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedFile {
    version: u32,
    accounts: BTreeMap<String, Workspace>,
}

#[derive(Debug, PartialEq)]
enum Unreadable {
    Damaged,
    /// A later version of the app wrote it.
    Newer,
}

#[derive(Clone)]
pub(super) struct Store {
    profile: Profile,
    previous: Option<Vec<u8>>,
    data: BTreeMap<String, Workspace>,
    /// Whether the settings file was replaced since someone asked.
    restyled: bool,
    /// Goes up whenever the window uses the file, which calls off every save still on its way.
    turn: u64,
    /// Held for as long as a save away from the window writes.
    aside: Arc<Mutex<Aside>>,
}

/// What saves away from the window share with the window.
#[derive(Default)]
struct Aside {
    /// The turn of the window's store.
    turn: u64,
    /// The file and its contents, until the window takes them over.
    written: Option<(Option<Vec<u8>>, BTreeMap<String, Workspace>)>,
}

/// The tabs of one account, on their way to the file.
struct Save {
    store: Store,
    account: Account,
    shown: Shown,
}

impl Save {
    /// Nobody asked for this save, so its problems aren't shown. Leaving the tree saves again and
    /// tells the person if that fails.
    fn run(self) -> Check<()> {
        let mut store = self.store;
        let shared = store.aside.clone();
        let mut aside = held(&shared);
        if aside.turn != store.turn {
            return Err(BUSY);
        }
        if let Some(written) = aside.written.clone() {
            (store.previous, store.data) = written;
        }
        if store.waiting()?.is_some() {
            return Err(COPIED);
        }
        let before = store.get(&self.account).cloned().unwrap_or_default();
        let _lock = store.locked()?;
        // The window has to know when that ends, because it can bring back other settings.
        if store.is_changing() {
            return Err(CHANGED);
        }
        store.replace(&self.account, Some(self.shown.over(before)))?;
        aside.written = Some((store.previous, store.data));
        Ok(())
    }
}

fn held(aside: &Mutex<Aside>) -> MutexGuard<'_, Aside> {
    aside.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The tabs on screen and what is known about the ones that aren't.
struct Shown {
    sights: Sights,
    closed: Vec<Position>,
    recent: Vec<String>,
    missing: Vec<Position>,
    order: Vec<String>,
}

impl Shown {
    /// The workspace `before` with these tabs.
    fn over(self, mut before: Workspace) -> Workspace {
        let (mut tabs, mut active) = (self.sights.positions(), self.sights.active);
        for pos in self.missing {
            let roots: Vec<_> = tabs.iter().map(|tab| tab.root.clone()).collect();
            if !roots.iter().any(|root| root.eq_ignore_ascii_case(&pos.root)) {
                let ix = slot(&self.order, &roots, &pos.root);
                active += usize::from(ix <= active);
                tabs.insert(ix, pos)
            }
        }
        before.closed = self.closed;
        before.closed.retain(|closed| {
            !tabs
                .iter()
                .any(|tab| tab.root.eq_ignore_ascii_case(&closed.root))
        });
        before.recent = self.recent;
        before.tabs = tabs;
        before.active = active;
        before
    }
}

/// How long the tabs must stay as they are before they are saved.
const SETTLED: Duration = Duration::from_millis(500);

const FAILED: &str = "Cannot save workspace. Check available space and file permissions.";
const BUSY: &str = "Workspace is busy. Try again.";
const CHANGED: &str = "Another copy of Canopy changed the workspace. Reopen Accounts before saving.";
const COPIED: &str = "Your saved workspaces were just copied from an earlier version of Canopy, so this change was not saved. Reopen Accounts and try again.";

/// Whether saving the same tabs again could work. The other failures last until Accounts reopens.
pub(super) fn can_retry(problem: &str) -> bool {
    ![CHANGED, COPIED].contains(&problem)
}

fn encode(accounts: &BTreeMap<String, Workspace>) -> Check<Vec<u8>> {
    serde_json::to_vec(&NewFile {
        version: VERSION,
        accounts,
    })
    .map_err(|_| FAILED)
}

fn decode(bytes: &[u8]) -> Result<BTreeMap<String, Workspace>, Unreadable> {
    #[derive(Deserialize)]
    struct Numbered {
        version: u32,
    }
    let data: BTreeMap<String, Workspace> = match serde_json::from_slice(bytes) {
        Ok(Numbered { version }) if version > VERSION => return Err(Unreadable::Newer),
        Ok(_) => serde_json::from_slice(bytes)
            .ok()
            .filter(|file: &SavedFile| file.version >= EARLIEST)
            .map(|file| file.accounts),
        Err(_) => serde_json::from_slice(bytes)
            .ok()
            .map(|first: BTreeMap<String, FirstWorkspace>| {
                first.into_iter().map(|(name, w)| (name, w.into())).collect()
            }),
    }
    .ok_or(Unreadable::Damaged)?;
    data.values()
        .all(|w| {
            (w.tabs.is_empty() || w.active < w.tabs.len())
                && w.tabs.iter().all(|p| !p.root.is_empty())
                && w.closed.iter().all(|p| !p.root.is_empty())
                && w.pinned.iter().chain(&w.recent).all(|root| !root.is_empty())
                && w.views.keys().all(|name| !name.trim().is_empty())
        })
        .then_some(data)
        .ok_or(Unreadable::Damaged)
}

fn read(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Store {
    pub(super) fn new(profile: &Profile) -> Self {
        Self {
            profile: profile.clone(),
            previous: None,
            data: BTreeMap::new(),
            restyled: false,
            turn: 0,
            aside: Arc::default(),
        }
    }
    /// Whether the settings file has to be read again.
    pub(super) fn take_restyled(&mut self) -> bool {
        std::mem::take(&mut self.restyled)
    }
    /// Takes over what was saved away from the window, and calls off what is still on its way.
    pub(super) fn claim(&mut self) {
        let mut aside = held(&self.aside);
        self.turn += 1;
        aside.turn = self.turn;
        if let Some(written) = aside.written.take() {
            (self.previous, self.data) = written;
        }
    }
    /// What is saved for `a`, for a change that is about to be saved.
    pub(super) fn latest(&mut self, a: &Account) -> Workspace {
        self.claim();
        self.get(a).cloned().unwrap_or_default()
    }
    pub(super) fn view(&self, a: &Account, name: &str) -> Option<&SavedView> {
        self.get(a)?.views.get(name)
    }
    /// The roots the person has already opened with this account.
    pub(super) fn roots(&self, a: &Account) -> impl Iterator<Item = &String> {
        self.get(a).into_iter().flat_map(|ws| {
            let views = ws.views.values().map(|view| &view.root);
            let tabs = ws.tabs.iter().map(|tab| &tab.root);
            tabs.chain(views).chain(&ws.pinned).chain(&ws.recent)
        })
    }
    pub(super) fn refresh(&mut self) -> Check<()> {
        self.claim();
        self.carry_over()?;
        (self.previous, self.data) = self.current()?;
        self.recover_import();
        Ok(())
    }
    fn current(&self) -> Check<(Option<Vec<u8>>, BTreeMap<String, Workspace>)> {
        let path = self.profile.workspaces();
        let Some(bytes) = read(&path).map_err(|_| self.blocked())? else {
            return Ok(Default::default());
        };
        let data = decode(&bytes).map_err(|problem| {
            let path = path.display();
            intern_name(&match problem {
                Unreadable::Damaged => format!("Your saved workspaces cannot be read because {path} is damaged. The file was left unchanged. New tabs and views will not be saved until you repair the file or move it to another folder. The app checks again each time it opens."),
                Unreadable::Newer => format!("Your saved workspaces cannot be read because a newer version of Canopy wrote {path}. The file was left unchanged. New tabs and views will not be saved in this version. Update Canopy to use your saved workspaces."),
            })
        })?;
        Ok((Some(bytes), data))
    }
    fn blocked(&self) -> &'static str {
        intern_name(&format!(
            "Your saved workspaces cannot be opened at {}. Nothing there was changed. New tabs and views will not be saved until the app can open it. Check the folder's permissions. The app checks again each time it opens.",
            self.profile.workspaces().display()
        ))
    }
    fn not_copied(&self, busy: bool) -> &'static str {
        let path = self.profile.workspaces();
        intern_name(&format!(
            "Your saved workspaces could not be copied to {}{}. The originals were left unchanged. New tabs and views will not be saved until the copy works. {} The app tries again each time it opens.",
            path.parent().unwrap_or(&path).display(),
            if busy {
                " because another copy of the app is using that folder"
            } else {
                ""
            },
            if busy {
                "Close the other copy."
            } else {
                "Check available space and folder permissions."
            }
        ))
    }
    /// The earlier pilot's workspaces, while this profile has no file of its own.
    fn waiting(&self) -> Check<Option<Vec<u8>>> {
        let Some(pilot) = self.profile.pilot_workspaces() else {
            return Ok(None);
        };
        let missing = |path: &Path| match fs::symlink_metadata(path) {
            Ok(_) => Ok(false),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
            Err(e) => Err(e),
        };
        match missing(&self.profile.workspaces()) {
            Ok(true) => {}
            Ok(false) => return Ok(None),
            Err(_) if missing(&pilot).is_ok_and(|missing| missing) => return Err(self.blocked()),
            Err(_) => return Err(self.not_copied(false)),
        }
        let unreadable = || {
            intern_name(&format!(
                "Your saved workspaces were not brought over because {} is damaged or cannot be read. The file was left unchanged. New tabs and views will not be saved until you repair the file or move it to another folder. The app checks again each time it opens.",
                pilot.display()
            ))
        };
        let Some(bytes) = read(&pilot).map_err(|_| unreadable())? else {
            return Ok(None);
        };
        match decode(&bytes) {
            Ok(_) => Ok(Some(bytes)),
            Err(Unreadable::Damaged) => Err(unreadable()),
            Err(Unreadable::Newer) => Err(intern_name(&format!(
                "Your saved workspaces were not brought over because a newer version of Canopy wrote {}. The file was left unchanged. New tabs and views will not be saved in this version. Update Canopy to use your saved workspaces.",
                pilot.display()
            ))),
        }
    }
    /// Returns whether it copied anything.
    fn carry_over(&self) -> Check<bool> {
        if self.waiting()?.is_none() {
            return Ok(false);
        }
        let _lock = self.lock().map_err(|e| self.not_copied(e == BUSY))?;
        let Some(bytes) = self.waiting()? else {
            return Ok(false);
        };
        self.write(&bytes).map_err(|_| self.not_copied(false))?;
        Ok(true)
    }
    fn lock(&self) -> Check<Lock> {
        let path = self.profile.workspaces().with_extension("lock");
        self.profile.lock(&path).map_err(|error| match error {
            TryLockError::WouldBlock => BUSY,
            TryLockError::Error(_) => FAILED,
        })
    }
    /// Takes the lock. If the file can't be read, that says more than that it's busy.
    fn locked(&self) -> Check<Lock> {
        self.lock().or_else(|e| self.current().and(Err(e)))
    }
    /// Takes the lock for a change that the window makes.
    fn own(&mut self) -> Check<Lock> {
        self.claim();
        if self.carry_over()? {
            return Err(COPIED);
        }
        self.locked()
    }
    /// Replaces the workspace file in one step. The caller holds the lock.
    fn write(&self, bytes: &[u8]) -> Check<()> {
        self.profile
            .replace(&self.profile.workspaces(), bytes)
            .map_err(|_| FAILED)
    }
    pub(super) fn get(&self, a: &Account) -> Option<&Workspace> {
        if a.temporary {
            return None;
        }
        self.data.get(&a.name())
    }
    pub(super) fn put(&mut self, a: &Account, workspace: Option<Workspace>) -> Check<()> {
        if a.temporary {
            return Ok(());
        }
        let _lock = self.own()?;
        // A new workspace could pass for the end of an import or an undo that is still open.
        if self.is_changing() {
            self.settle_import()?;
        }
        self.replace(a, workspace)
    }
    /// Changes the saved workspace of `a`, unless something else changed the file. The caller holds
    /// the lock.
    fn replace(&mut self, a: &Account, workspace: Option<Workspace>) -> Check<()> {
        if self.current()?.0 != self.previous {
            return Err(CHANGED);
        }
        let mut next = self.data.clone();
        if let Some(w) = workspace {
            next.insert(a.name(), w);
        } else {
            self.drop_damaged();
            if next.remove(&a.name()).is_none() {
                return Ok(());
            }
        }
        let bytes = encode(&next)?;
        if Some(&bytes) == self.previous.as_ref() {
            return Ok(());
        }
        self.write(&bytes)?;
        self.data = next;
        self.previous = Some(bytes);
        Ok(())
    }
}

pub(super) struct Task {
    account: usize,
    pub(super) root: String,
    pub(super) key: String,
    pub(super) label: String,
}

impl Task {
    /// Finds it among the tasks again after they were read once more.
    pub(super) fn id(&self) -> String {
        format!("{} {} {}", self.account, self.root, self.key)
    }
}

/// A tree and where it came from.
pub(super) struct Opened {
    pub(super) page: Page,
    /// When the provider sent it, if it was read from this computer's disk.
    pub(super) saved: Option<SystemTime>,
    pub(super) turn: Turn,
    session: Option<(Session, Provider)>,
}

/// Reads trees from this computer and from providers.
#[derive(Clone)]
pub(super) struct Source {
    services: Services,
    trees: SavedTrees,
    stop: Stop,
}

impl Source {
    fn stoppable(&self, a: &Account) -> Account {
        Account {
            stop: self.stop.clone(),
            ..a.clone()
        }
    }
    pub(super) fn read(&self, a: &Account, root: &str) -> Check<Opened> {
        let turn = Turn::next();
        let (session, provider, page) = (self.services.open)(&self.stoppable(a), root)?;
        Ok(Opened {
            page,
            saved: None,
            turn,
            session: Some((session, provider)),
        })
    }
    fn saved(&self, a: &Account, root: &str) -> Option<Opened> {
        let (page, saved) = self.trees.get(a, &a.root(root).ok()?)?;
        Some(Opened {
            page,
            saved: Some(saved),
            turn: Turn::default(),
            session: None,
        })
    }
    /// What the provider has now, for a tree that is open already.
    pub(super) fn reread(&self, a: &Account, open: &Page) -> Check<Opened> {
        let mut opened = self.read(a, open.root_key())?;
        opened.page = opened.page.keeping_unread_links(open)?;
        Ok(opened)
    }
    /// The saved tree if there is one that `fits`, and what the provider has otherwise.
    pub(super) fn find(
        &self,
        a: &Account,
        root: &str,
        fits: impl Fn(&Page) -> bool,
    ) -> Check<Opened> {
        match self.saved(a, root).filter(|opened| fits(&opened.page)) {
            Some(opened) => Ok(opened),
            None => self.read(a, root),
        }
    }
}

#[derive(Default)]
struct Found {
    tasks: Vec<Task>,
    unavailable: bool,
    old: bool,
}

/// The saved roots of one account, and leave to save their trees.
struct Roots {
    account: usize,
    a: Account,
    permit: Option<Permit>,
    keys: Vec<String>,
}

fn tasks(roots: Vec<Roots>, source: &Source, now: SystemTime) -> Found {
    let mut found = Found::default();
    for roots in roots {
        let (account, a, permit, keys) = (roots.account, roots.a, roots.permit, roots.keys);
        for root in keys {
            let page = match source.read(&a, &root) {
                Ok(opened) => {
                    if let Some(permit) = &permit
                        && !opened.page.lacks_links()
                    {
                        let _ = source.trees.put(permit, &opened.page, opened.turn, now, true);
                    }
                    opened.page
                }
                Err(_) => match source.saved(&a, &root) {
                    Some(opened) => {
                        found.old = true;
                        opened.page
                    }
                    None => {
                        found.unavailable = true;
                        continue;
                    }
                },
            };
            if page.completeness() != crate::model::Completeness::Complete {
                found.unavailable = true
            }
            for id in page.tasks() {
                let issue = page.issue(id);
                let parents = page
                    .ancestors(id)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|n| page.issue(n).key)
                    .collect::<Vec<_>>()
                    .join(" › ");
                let label = format!(
                    "{}   {}   {}  {}   ·   {}   ·   {}",
                    account_label(&a),
                    parents,
                    issue.key,
                    issue.title,
                    issue.status,
                    issue.who
                );
                found.tasks.push(Task {
                    account,
                    root: root.clone(),
                    key: issue.key,
                    label,
                });
            }
        }
    }
    found
}

pub(super) struct Tab {
    pub(super) opened: Opened,
    pub(super) position: Option<Position>,
}

pub(super) struct Loaded {
    session: Session,
    provider: Provider,
    pub(super) tabs: Vec<Tab>,
    active: usize,
    missing: Vec<Position>,
    /// Roots the provider was already asked for, and why it didn't send them.
    failed: Vec<(String, &'static str)>,
    order: Vec<String>,
}

/// Opens `requested` in front of the saved tabs, or else the saved tabs. Only one tree is ever read
/// from the provider here. Saved tabs that have no tree on this computer are left as missing.
pub(super) fn load(
    a: Account,
    workspace: Workspace,
    requested: Option<(String, Option<Position>)>,
    fits: impl Fn(&Page) -> bool,
    source: &Source,
) -> Check<Loaded> {
    let order = workspace.tabs.iter().map(|tab| tab.root.clone()).collect();
    let mut rest: Vec<_> = workspace.tabs.into_iter().enumerate().collect();
    let mut failed = vec![];
    let (first, first_ix) = match requested {
        Some((root, position)) => {
            let opened = source.find(&a, &root, fits)?;
            let key = opened.page.issue(opened.page.root).key;
            let is_it = |tab: &Position| tab.root.eq_ignore_ascii_case(&key);
            let tab = rest.iter().position(|(_, tab)| is_it(tab));
            let left = tab.map(|ix| rest.remove(ix).1);
            rest.retain(|(_, tab)| !is_it(tab));
            // The place the person left this root in, open or closed.
            let left = left.or_else(|| workspace.closed.into_iter().find(is_it));
            let position = match position {
                Some(position) => Some(position.after(left)),
                None => left,
            };
            (Tab { opened, position }, None)
        }
        None => {
            let mut wanted: Vec<_> = (0..rest.len()).collect();
            wanted.sort_by_key(|ix| *ix != workspace.active);
            let mut found = None;
            for ix in wanted {
                match source.find(&a, &rest[ix].1.root, |_| true) {
                    Ok(opened) => {
                        found = Some((opened, ix));
                        break;
                    }
                    Err(reason) => failed.push((rest[ix].1.root.clone(), reason)),
                }
            }
            let reason = failed.last().map(|(_, reason)| *reason);
            let (opened, ix) = found.ok_or(reason.unwrap_or("No saved roots are available."))?;
            let position = Some(rest.remove(ix).1);
            (Tab { opened, position }, Some(ix))
        }
    };
    let root = first.opened.page.issue(first.opened.page.root).key;
    let (session, provider) = match &first.opened.session {
        Some(used) => used.clone(),
        None => (source.services.connect)(&source.stoppable(&a), &root)?,
    };
    let mut shown = BTreeSet::from([first.opened.page.root]);
    let mut tabs = vec![(first_ix, first)];
    let mut missing = vec![];
    for (ix, position) in rest {
        match source.saved(&a, &position.root) {
            Some(opened) if shown.insert(opened.page.root) => tabs.push((
                Some(ix),
                Tab {
                    opened,
                    position: Some(position),
                },
            )),
            Some(_) => {}
            None => missing.push(position),
        }
    }
    tabs.sort_by_key(|(ix, _)| *ix);
    Ok(Loaded {
        session,
        provider,
        active: tabs.iter().position(|(ix, _)| *ix == first_ix).unwrap_or(0),
        tabs: tabs.into_iter().map(|(_, tab)| tab).collect(),
        missing,
        failed,
        order,
    })
}

impl Workspace {
    /// How many tabs there are, unless there are none.
    pub(super) fn tab_count(&self) -> Option<String> {
        match self.tabs.len() {
            0 => None,
            1 => Some("1 tab".into()),
            count => Some(format!("{count} tabs")),
        }
    }
    /// The saved views by name, and what each shows.
    pub(super) fn views(&self) -> impl Iterator<Item = (&str, String)> {
        self.views.iter().map(|(name, view)| (name.as_str(), view.about()))
    }
    #[cfg(test)]
    pub(super) fn sample(tabs: Vec<Position>, views: &[(&str, &str, &str)]) -> Self {
        let views = views
            .iter()
            .map(|(name, root, query)| {
                let view = SavedView {
                    root: root.to_string(),
                    query: query.to_string(),
                    ..SavedView::default()
                };
                (name.to_string(), view)
            });
        Self {
            tabs,
            views: views.collect(),
            ..Self::default()
        }
    }
    #[cfg(test)]
    pub(super) fn add_tab(&mut self, root: &str) {
        self.tabs
            .push(Position::filtered(root.into(), String::new()));
    }
}

impl Accounts {
    pub(super) fn checkpoint(&mut self, cx: &mut App) -> Check<()> {
        let (Some(i), Some(tree)) = (self.selected, self.tree.as_ref()) else {
            return Ok(());
        };
        let a = &self.book.entries[i];
        if a.temporary {
            return Ok(());
        }
        let shown = self.shown(tree.read(cx));
        let before = self.store.latest(a);
        let result = self.store.put(a, Some(shown.over(before)));
        self.restyle(cx);
        result
    }

    fn shown(&self, tree: &Desk) -> Shown {
        Shown {
            sights: tree.sights(),
            closed: tree.closed.clone(),
            recent: tree.recent.clone(),
            missing: self.missing.clone(),
            order: self.order.clone(),
        }
    }

    /// Saves the tabs once they have stayed as they are for a moment.
    pub(super) fn keep(&mut self, cx: &mut Context<Self>) {
        let (Some(i), Some(tree)) = (self.selected, self.tree.as_ref()) else {
            return;
        };
        let mark = tree.read(cx).mark();
        if self.book.entries[i].temporary || self.kept.as_ref() == Some(&mark) {
            return;
        }
        self.kept = Some(mark);
        // Replacing the task calls off the last one, so a person who is typing isn't interrupted.
        self.keeping = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SETTLED).await;
                let Ok(Some(save)) = this.update(cx, |s, cx| s.save(cx)) else {
                    return;
                };
                if cx.background_spawn(async move { save.run() }).await != Err(BUSY) {
                    return;
                }
            }
        });
    }

    fn save(&self, cx: &App) -> Option<Save> {
        if self.leaves() {
            return None;
        }
        let tree = self.tree.as_ref()?.read(cx);
        Some(Save {
            store: self.store.clone(),
            account: self.book.entries[self.selected?].clone(),
            shown: self.shown(tree),
        })
    }

    pub(super) fn source(&self) -> Source {
        Source {
            services: self.services,
            trees: self.trees.clone(),
            stop: self.stop.clone(),
        }
    }

    pub(super) fn open_workspace(
        &mut self,
        i: usize,
        request: Option<(String, Option<Position>)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let a = self.book.entries[i].clone();
        let ws = self.store.get(&a).cloned().unwrap_or_default();
        let source = self.source();
        let account = a.clone();
        let sought = request.as_ref().and_then(|(_, position)| position.clone());
        let fits = move |page: &Page| sought.as_ref().is_none_or(|position| position.fits(page));
        self.run(
            w,
            cx,
            move || load(a, ws, request, fits, &source),
            move |s, result, w, cx| match result {
                Err(e) => s.problem = Some(s.why(&account, e, cx)),
                Ok(loaded) => s.show_workspace(i, loaded, w, cx),
            },
        );
    }

    pub(super) fn show_workspace(
        &mut self,
        i: usize,
        loaded: Loaded,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = Some(i);
        self.screen = Screen::List;
        self.tasks.clear();
        self.missing = loaded.missing;
        self.order = loaded.order;
        self.stop_refreshing();
        let account = self.book.entries[i].clone();
        let edits = self.services.edits;
        let drafts = self.drafts.clone();
        let saved_roots = self.store.get(&account).cloned().unwrap_or_default();
        let active = loaded.tabs[loaded.active].opened.page.clone();
        let root = active.issue(active.root).key;
        // Following a link must not wait for a refresh, so it has a session of its own.
        let session = (self.services.connect)(&self.source().stoppable(&account), &root)
            .map_or_else(|_| loaded.session.clone(), |(session, _)| session);
        let opened: Vec<_> = loaded
            .tabs
            .iter()
            .map(|Tab { opened, .. }| {
                (opened.page.root_key().to_owned(), opened.saved, opened.turn)
            })
            .collect();
        let tree = cx.new(|cx| {
            let mut desk = Desk::pilot(w, cx, (session, loaded.provider, active));
            desk.refresh_from_window();
            desk.closed = saved_roots.closed;
            desk.recent = saved_roots.recent;
            if !account.temporary {
                desk.allow_live_edits(account.clone(), edits, drafts, cx);
                if loaded.tabs.len() > 1 || loaded.tabs[0].position.is_some() {
                    let tabs = loaded.tabs.into_iter();
                    let tabs = tabs.map(|tab| (tab.opened.page, tab.position)).collect();
                    desk.restore(tabs, loaded.active, w, cx);
                }
            }
            let mut closed = std::mem::take(&mut desk.closed);
            closed.retain(|tab| !desk.has_root(&tab.root));
            desk.closed = closed;
            let root = desk.active_root().to_owned();
            visit(&mut desk.recent, root);
            desk
        });
        self.kept = Some(tree.read(cx).mark());
        cx.observe_in(&tree, w, |s, _, w, cx| {
            palette::changed(cx);
            s.keep(cx);
            s.settle(w, cx);
            s.drive(w, cx);
        })
        .detach();
        cx.subscribe_in(&tree, w, |s, _, ask: &Ask, w, cx| s.answer(*ask, w, cx))
            .detach();
        self.roots_open = false;
        let mut refreshing =
            refreshing::Refreshing::new(&tree, account, loaded.session, &self.trees, w, cx);
        for (root, saved, turn) in opened {
            refreshing.expect(&root, saved, turn);
        }
        refreshing.expect_missing(loaded.failed, self.now(cx));
        self.refreshing = Some(refreshing);
        self.tree = Some(tree);
        if let Err(e) = self.checkpoint(cx) {
            self.problem = also(self.problem, e)
        }
        self.tell_missing();
        self.tick(w, cx);
    }

    pub(super) fn saved_controls(&self, a: &Account, cx: &mut Context<Self>) -> Div {
        let l = look(cx);
        let mut out = div().flex().flex_col().gap(u(l.gap() - 2.));
        if let Some(ws) = self.store.get(a) {
            if let Some(tabs) = ws.tab_count() {
                out = out.child(
                    row()
                        .child(button("resume", Command::Resume.name(), Action::Resume, cx))
                        .child(label(l, tabs)),
                );
            }
            for (i, (name, about)) in ws.views().enumerate() {
                out = out.child(
                    row()
                        .child(button(("view", i), name.to_owned(), Action::View(i), cx))
                        .child(
                            label(l, about.clone())
                                .id(("about-view", i))
                                .role(Role::Label)
                                .aria_label(about),
                        )
                        .child(button(("forget", i), "Remove view", Action::Forget(i), cx)),
                );
            }
        }
        out.child(self.saved_roots(a, cx))
    }
    pub(super) fn view_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        use super::Action::*;
        let Some(i) = self.selected else { return };
        let a = &self.book.entries[i];
        if a.temporary {
            return;
        }
        let mut ws = self.store.latest(a);
        match action {
            NameView => {
                self.view_name = input("View name", String::new(), false, w, cx);
                self.naming = true;
                self.view_name.update(cx, |s, cx| s.focus(w, cx));
            }
            CancelView => self.naming = false,
            SaveView => {
                let name = self.view_name.read(cx).value().trim().to_owned();
                if name.is_empty()
                    || name.len() > 100
                    || name.contains(char::is_control)
                    || ws.views.contains_key(&name)
                {
                    self.problem = Some("Choose a unique, nonempty view name up to 100 bytes.");
                    return;
                }
                let Some(view) = &self.tree else { return };
                let (positions, active) = view.read(cx).capture();
                let position = &positions[active];
                let view = SavedView {
                    root: position.root.clone(),
                    query: position.query.clone(),
                    arrangement: position.arrangement.clone(),
                };
                ws.views.insert(name, view);
                match self.store.put(a, Some(ws)) {
                    Ok(()) => {
                        self.naming = false;
                        self.problem = Some("View saved.")
                    }
                    Err(e) => self.problem = Some(e),
                }
            }
            Forget(index) => {
                if let Some(name) = ws.views.keys().nth(index).cloned() {
                    ws.views.remove(&name);
                    self.problem = self.store.put(a, Some(ws)).err();
                }
            }
            View(index) => {
                let Some(view) = ws.views.values().nth(index) else {
                    return;
                };
                if self.tree.is_some() {
                    self.open_root(view.root.clone(), Some(view.goal()), w, cx)
                } else {
                    let request = (view.root.clone(), Some(view.position()));
                    self.open_workspace(i, Some(request), w, cx)
                }
            }
            _ => unreachable!(),
        }
    }

    pub(super) fn next_tasks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut roots = vec![];
        for (i, a) in self.book.entries.iter().enumerate() {
            if let Some(ws) = self.store.get(a) {
                let mut seen = BTreeSet::new();
                let keys = ws
                    .tabs
                    .iter()
                    .map(|p| &p.root)
                    .chain(ws.views.values().map(|view| &view.root))
                    .filter(|key| seen.insert(key.to_lowercase()))
                    .cloned()
                    .collect();
                roots.push(Roots {
                    account: i,
                    a: a.clone(),
                    // Taken here, because the account may be gone when its turn comes.
                    permit: self.trees.permit(a),
                    keys,
                })
            }
        }
        let (source, now) = (self.source(), self.now(cx));
        self.screen = Screen::Tasks;
        self.focus.focus(w, cx);
        self.run(w, cx, move || Ok(tasks(roots, &source, now)), |s, result, _, _| {
            if let Ok(found) = result {
                s.task_selected = s.tasks.get(s.task_selected)
                    .and_then(|old| found.tasks.iter().position(|t| t.id() == old.id()))
                    .unwrap_or(0);
                s.tasks = found.tasks;
                s.task_scroll.scroll_to_item(s.task_selected);
                if found.old {
                    s.problem = Some("Some trees couldn't be updated. Their tasks come from the copies saved on this computer and may be out of date.");
                }
                if found.unavailable {
                    s.problem = also(s.problem, "Some saved roots are unavailable or incomplete. Showing available tasks.");
                }
            }
        });
    }
    pub(super) fn task_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let mut list = div()
            .id("task-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.task_scroll)
            .flex()
            .flex_col()
            .gap(u(l.gap()));
        if self.tasks.is_empty() {
            let message = "No unfinished issues";
            list = list.child(
                label(l, message)
                    .id("no-tasks")
                    .role(Role::Status)
                    .aria_label(message),
            );
        }
        for (index, t) in self.tasks.iter().enumerate() {
            let selected = index == self.task_selected;
            list = list.child(
                button(
                    ("task", index),
                    if selected {
                        format!("▸ {}", t.label)
                    } else {
                        t.label.clone()
                    },
                    Action::Task(index),
                    cx,
                )
                .aria_label(t.label.clone())
                .aria_selected(selected)
                .when(selected, |d| d.aria_active_descendant())
                .w_full()
                .flex_none(),
            );
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(u(8.))
            .child(
                row()
                    .flex_none()
                    .child(button("done", "‹ Accounts", Action::Cancel, cx))
                    .child(button("reload-tasks", Command::Refresh.name(), Action::Tasks, cx)),
            )
            .child(list)
    }
    pub(super) fn task_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if key == "escape" {
            self.act(Action::Cancel, w, cx);
            return true;
        }
        if self.pending {
            return false;
        }
        let last = self.tasks.len().saturating_sub(1);
        let page = self
            .task_scroll
            .bottom_item()
            .saturating_sub(self.task_scroll.top_item())
            .max(1);
        match key {
            "up" => self.task_selected = self.task_selected.saturating_sub(1),
            "down" => self.task_selected = (self.task_selected + 1).min(last),
            "home" => self.task_selected = 0,
            "end" => self.task_selected = last,
            "pageup" => self.task_selected = self.task_selected.saturating_sub(page),
            "pagedown" => self.task_selected = (self.task_selected + page).min(last),
            "enter" => {
                self.open_task(self.task_selected, w, cx);
                return true;
            }
            _ => return false,
        }
        self.task_scroll.scroll_to_item(self.task_selected);
        cx.notify();
        true
    }
    pub(super) fn open_task(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.tasks.get(index) else {
            return;
        };
        self.task_selected = index;
        self.open_workspace(
            t.account,
            Some((
                t.root.clone(),
                Some(Position::task(t.root.clone(), t.key.clone())),
            )),
            w,
            cx,
        );
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod keeping_tests;
