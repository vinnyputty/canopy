//! The last loaded tree of each root, for when the provider can't be reached.

use crate::{
    accounts::Account,
    live::{Check, intern_name},
    model::{
        Completeness, Connection, Description, Facts, Identity, Issue, Link, Page, Project,
    },
    profile::Profile,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, DirBuilder, File},
    io::{ErrorKind, Read},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const VERSION: u32 = 1;
const MOST_TREES: usize = 32;
const LARGEST_TREE: u64 = 2 * 1024 * 1024;
const LARGEST_TOTAL: u64 = 16 * 1024 * 1024;
/// An unchanged tree is written again after this long, so its age is never off by more.
const RENEWED: Duration = Duration::from_secs(5 * 60);

pub const NOT_SAVED: &str = "Not saved for offline use. Check the space left on the disk and the folder's permissions.";
pub const TOO_LARGE: &str = "Too large to save for offline use.";

#[derive(Serialize, Deserialize)]
struct SavedIssue {
    id: usize,
    parent: usize,
    project: String,
    native_id: String,
    key: String,
    title: String,
    status: String,
    done: Option<bool>,
    priority: Option<String>,
    children_unknown: bool,
    who: String,
    labels: Vec<String>,
    #[serde(default)]
    facts: Facts,
}

#[derive(Serialize, Deserialize)]
struct SavedLink {
    from: usize,
    label: String,
    /// The project and ID of the linked issue, or why it is unavailable.
    target: Result<(String, String), String>,
}

#[derive(Serialize, Deserialize)]
struct SavedTree {
    version: u32,
    account: String,
    root: String,
    /// Seconds since 1970, when the provider sent this tree.
    loaded: u64,
    complete: bool,
    #[serde(default)]
    more: bool,
    issues: Vec<SavedIssue>,
    linked: Vec<SavedIssue>,
    links: Vec<SavedLink>,
}

impl SavedIssue {
    fn new(issue: &Issue) -> Self {
        Self {
            id: issue.id,
            parent: issue.parent,
            project: issue.identity.project.name.into(),
            native_id: issue.identity.native_id.clone(),
            key: issue.key.clone(),
            title: issue.title.clone(),
            status: issue.status.clone(),
            done: issue.done,
            priority: issue.priority.clone(),
            children_unknown: issue.children_unknown,
            who: issue.who.clone(),
            labels: issue.labels.clone(),
            facts: issue.facts.clone(),
        }
    }
    fn restore(self, connection: Connection) -> Issue {
        Issue {
            id: self.id,
            parent: self.parent,
            identity: identity(connection, &self.project, self.native_id),
            key: self.key,
            title: self.title,
            status: self.status,
            done: self.done,
            priority: self.priority,
            children_unknown: self.children_unknown,
            who: self.who,
            body: Description::NotSaved,
            labels: self.labels,
            comments: vec![],
            facts: self.facts,
        }
    }
}

fn identity(connection: Connection, project: &str, native_id: String) -> Identity {
    Identity {
        project: Project {
            connection,
            name: intern_name(project),
        },
        native_id,
    }
}

fn encode(account: &str, page: &Page, loaded: SystemTime) -> Option<Vec<u8>> {
    let (issues, linked, links) = page.contents();
    serde_json::to_vec(&SavedTree {
        version: VERSION,
        account: account.into(),
        root: page.issue(page.root).key,
        loaded: loaded.duration_since(UNIX_EPOCH).ok()?.as_secs(),
        complete: page.completeness() == Completeness::Complete,
        more: page.has_more(),
        issues: issues.into_iter().map(SavedIssue::new).collect(),
        linked: linked.into_iter().map(SavedIssue::new).collect(),
        links: links
            .into_iter()
            .map(|link| SavedLink {
                from: link.from,
                label: link.label.into(),
                target: link
                    .target
                    .map(|to| (to.project.name.into(), to.native_id))
                    .map_err(str::to_owned),
            })
            .collect(),
    })
    .ok()
}

fn decode(
    bytes: &[u8],
    account: &str,
    connection: Connection,
    root: &str,
) -> Option<(Page, SystemTime)> {
    let tree: SavedTree = serde_json::from_slice(bytes).ok()?;
    if tree.version != VERSION || tree.account != account || !tree.root.eq_ignore_ascii_case(root) {
        return None;
    }
    let restore = |issues: Vec<SavedIssue>| -> Vec<Issue> {
        issues
            .into_iter()
            .map(|issue| issue.restore(connection))
            .collect()
    };
    let issues = restore(tree.issues);
    let first = issues.first()?;
    if first.parent != 0 || !first.key.eq_ignore_ascii_case(root) {
        return None;
    }
    let links: Vec<_> = tree
        .links
        .into_iter()
        .map(|link| Link {
            from: link.from,
            label: intern_name(&link.label),
            target: link
                .target
                .map(|(project, native_id)| identity(connection, &project, native_id))
                .map_err(|reason| intern_name(&reason)),
        })
        .collect();
    let page = Page::from_issues(&issues, &[], Completeness::Complete, first.id)
        .and_then(|page| page.with_live_links(&links, restore(tree.linked), !tree.complete))
        .map(|page| page.with_gaps(&BTreeMap::new(), tree.more))
        .ok()?;
    let shown = page.rows();
    if shown.iter().filter(|row| row.relation.is_none()).count() != issues.len() {
        return None;
    }
    Some((
        page,
        UNIX_EPOCH.checked_add(Duration::from_secs(tree.loaded))?,
    ))
}

/// A name for a file or folder that stands for `text`, whatever is in it.
pub(crate) fn folder(text: &str) -> String {
    let digest = Sha256::digest(text.to_ascii_lowercase());
    digest[..12].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Says which of two trees is newer: the one that was asked for later. Saving a title takes a turn
/// as well. The computer's clock can't tell, because it may be moved back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Turn(u64);

impl Turn {
    /// To be taken before the read starts.
    pub fn next() -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self(LAST.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

/// Allows saving files for one account until that account is disconnected.
#[derive(Clone)]
pub struct Permit {
    pub(crate) account: String,
    connection: u64,
}

/// How often each account has been disconnected since the app started. Never locked while the disk
/// is busy.
#[derive(Clone, Default)]
pub(crate) struct Permits(Arc<Mutex<BTreeMap<String, u64>>>);

impl Permits {
    fn disconnected(&self) -> MutexGuard<'_, BTreeMap<String, u64>> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    /// Session-only accounts get none.
    pub(crate) fn give(&self, account: &Account) -> Option<Permit> {
        let name = account.name();
        (!account.temporary).then(|| Permit {
            connection: *self.disconnected().get(&name).unwrap_or(&0),
            account: name,
        })
    }
    pub(crate) fn allows(&self, permit: &Permit) -> bool {
        self.disconnected().get(&permit.account).unwrap_or(&0) == &permit.connection
    }
    pub(crate) fn end(&self, account: &str) {
        *self.disconnected().entry(account.into()).or_default() += 1;
    }
}

/// Every copy uses the same files and waits for the others.
#[derive(Clone)]
pub struct SavedTrees {
    /// Locked while the disk is busy, so the window must stay away from it.
    files: Arc<Mutex<Files>>,
    permits: Permits,
}

struct Files {
    profile: Profile,
    /// When the tree in each file came from the provider.
    loaded: BTreeMap<PathBuf, SystemTime>,
    /// The newest tree that was to be saved in each file.
    newest: BTreeMap<PathBuf, Turn>,
}

impl SavedTrees {
    pub fn new(profile: &Profile) -> Self {
        let files = Files {
            profile: profile.clone(),
            loaded: BTreeMap::new(),
            newest: BTreeMap::new(),
        };
        Self {
            files: Arc::new(Mutex::new(files)),
            permits: Permits::default(),
        }
    }

    fn files(&self) -> MutexGuard<'_, Files> {
        self.files.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Session-only accounts get none. This never waits for the disk.
    pub fn permit(&self, account: &Account) -> Option<Permit> {
        self.permits.give(account)
    }

    /// The saved tree of `root` and when the provider sent it. A file that can't be used counts as
    /// none, and the next good load replaces it.
    pub fn get(&self, account: &Account, root: &str) -> Option<(Page, SystemTime)> {
        if account.temporary {
            return None;
        }
        let name = account.name();
        let mut files = self.files();
        let path = files.path(&name, root);
        let mut bytes = vec![];
        let file = File::open(&path).ok()?;
        (&file)
            .take(LARGEST_TREE + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > LARGEST_TREE {
            return None;
        }
        let (page, loaded) = decode(&bytes, &name, account.connection(), root)?;
        // Showing a tree counts as using it.
        let _ = file.set_modified(SystemTime::now());
        files.loaded.insert(path, loaded);
        Some((page, loaded))
    }

    /// Saves a tree the provider sent at `loaded`, unless a newer one came first. `changed` is false
    /// if it equals the last one.
    pub fn put(
        &self,
        permit: &Permit,
        page: &Page,
        turn: Turn,
        loaded: SystemTime,
        changed: bool,
    ) -> Check<()> {
        let mut files = self.files();
        if !self.permits.allows(permit) {
            return Ok(());
        }
        let path = files.path(&permit.account, &page.issue(page.root).key);
        let newest = files.newest.entry(path.clone()).or_default();
        if turn < *newest {
            return Ok(());
        }
        *newest = turn;
        // A clock that was moved back makes the last save look later than this one.
        if let Some(saved) = files.loaded.get(&path)
            && !changed
            && (*saved..*saved + RENEWED).contains(&loaded)
        {
            return Ok(());
        }
        // Until this one is written, even an unchanged tree is worth another try.
        files.loaded.remove(&path);
        let bytes = encode(&permit.account, page, loaded).ok_or(NOT_SAVED)?;
        if bytes.len() as u64 > LARGEST_TREE {
            let _ = fs::remove_file(&path);
            return Err(TOO_LARGE);
        }
        files.make_room(&path, bytes.len() as u64);
        let parent = path.parent().unwrap_or(&path);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .and_then(|_| files.profile.replace(&path, &bytes))
            .map_err(|_| NOT_SAVED)?;
        files.loaded.insert(path, loaded);
        Ok(())
    }

    /// Deletes the account's trees. Reads that are still under way won't bring them back.
    pub fn disconnect(&self, account: &Account) -> Check<()> {
        let name = account.name();
        // A save that already has the files ends before they are deleted. A later one sees this.
        self.permits.end(&name);
        let mut files = self.files();
        let folder = files.folder(&name);
        files.loaded.retain(|path, _| !path.starts_with(&folder));
        match fs::remove_dir_all(&folder) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(intern_name(&format!(
                "Its saved issue trees were not removed. Delete the folder {}.",
                folder.display()
            ))),
            _ => Ok(()),
        }
    }
}

impl Files {
    fn folder(&self, account: &str) -> PathBuf {
        self.profile.trees().join(folder(account))
    }
    fn path(&self, account: &str, root: &str) -> PathBuf {
        self.folder(account).join(folder(root)).with_extension("json")
    }

    /// Drops the trees used longest ago until `bytes` more at `path` stay within the limits.
    fn make_room(&mut self, path: &Path, bytes: u64) {
        let entries = |folder: &Path| fs::read_dir(folder).into_iter().flatten().flatten();
        let mut saved: Vec<_> = entries(&self.profile.trees())
            .flat_map(|account| entries(&account.path()))
            .filter_map(|file| {
                let about = file.metadata().ok()?;
                Some((about.modified().ok()?, about.len(), file.path()))
            })
            .filter(|(_, _, other)| other != path)
            .collect();
        saved.sort();
        let mut count = saved.len();
        let mut total: u64 = saved.iter().map(|(_, size, _)| size).sum();
        for (_, size, oldest) in saved {
            if count < MOST_TREES && total + bytes <= LARGEST_TOTAL {
                return;
            }
            let _ = fs::remove_file(&oldest);
            self.loaded.remove(&oldest);
            count -= 1;
            total -= size;
        }
    }
}

#[cfg(test)]
#[path = "saved_trees_tests.rs"]
mod tests;
