use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[path = "narrow.rs"]
mod narrow;
pub use narrow::*;

/// An occurrence in one snapshot. Parent handles encode its path through the outline.
pub type Id = usize;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Expired,
    RateLimited,
    Offline,
    Missing,
    Invalid,
}

impl Failure {
    pub fn message(self, provider: Provider) -> &'static str {
        if provider == Provider::Jira {
            return match self {
                Self::Expired => "Access expired. Disconnect and reconnect.",
                Self::RateLimited => "Jira rate limit reached. Retry later.",
                Self::Offline => "Jira is offline. Retry when connected.",
                Self::Missing => "A Jira project or issue is unavailable.",
                Self::Invalid => "Jira returned incomplete issue data.",
            };
        }
        match self {
            Self::Expired => "Access expired. Disconnect and reconnect.",
            Self::RateLimited => "GitHub rate limit reached. Retry later.",
            Self::Offline => "GitHub is offline. Retry when connected.",
            Self::Missing => "A repository or issue is unavailable.",
            Self::Invalid => "GitHub returned incomplete issue data.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Provider {
    Github,
    Jira,
}
impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Github => "GitHub",
            Self::Jira => "Jira",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Connection {
    pub provider: Provider,
    pub account: &'static str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Project {
    pub connection: Connection,
    pub name: &'static str,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Identity {
    pub project: Project,
    pub native_id: String,
}
impl Identity {
    /// Providers keep an issue's ID when it moves to another project.
    fn is_same_issue(&self, other: &Self) -> bool {
        self.native_id == other.native_id && self.project.connection == other.project.connection
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Description {
    Text(String),
    Rich(String),
    Loading,
    Unavailable,
    /// This copy of the issue came from a file that leaves descriptions and comments out.
    NotSaved,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub id: Id,
    pub parent: Id,
    pub identity: Identity,
    pub key: String,
    pub title: String,
    pub status: String,
    pub done: Option<bool>,
    pub priority: Option<String>,
    pub children_unknown: bool,
    pub who: String,
    pub body: Description,
    pub labels: Vec<String>,
    pub comments: Vec<String>,
    pub facts: Facts,
}
impl Issue {
    fn search_text(&self) -> String {
        format!("{} {} {} {}", self.key, self.title, self.status, self.who).to_lowercase()
    }
}
const PROJECT: Project = Project {
    connection: Connection {
        provider: Provider::Github,
        account: "relay",
    },
    name: "relay",
};
macro_rules! issues {
    ($(($id:expr, $parent:expr, $title:expr, $status:expr, $who:expr, $body:expr)),*) => {
        pub static ALL: std::sync::LazyLock<Vec<Issue>> = std::sync::LazyLock::new(|| vec![$(Issue {
            id: $id,
            parent: $parent,
            identity: Identity { project: PROJECT, native_id: stringify!($id).into() },
            key: concat!("#", stringify!($id)).into(),
            title: $title.into(),
            status: $status.into(), done: Some($status == "Done"), priority: None, children_unknown: false,
            who: $who.into(),
            body: Description::Text($body.into()), labels: vec![], comments: vec![], facts: Facts::default(),
        }),*]);
    }
}
issues!(
    (
        400,
        0,
        "Relay 2.4",
        "Active",
        "Mira Chen",
        "Ship reliable uploads and a signed client update."
    ),
    (
        402,
        400,
        "Sync engine",
        "Active",
        "Mira Chen",
        "Keep transfers recoverable across network interruptions."
    ),
    (
        417,
        402,
        "Retry failed uploads",
        "Done",
        "Sam Lee",
        "Retry temporary failures with bounded backoff."
    ),
    (
        419,
        402,
        "Recover interrupted transfers",
        "Blocked",
        "Mira Chen",
        "Resume from the last confirmed chunk after a connection drops. Keep unsent edits on this device."
    ),
    (
        423,
        419,
        "Verify checksum",
        "Open",
        "Jo Kim",
        "Validate every received chunk before confirming a transfer."
    ),
    (
        421,
        402,
        "Preserve local edits on reconnect",
        "Open",
        "Noah Park",
        "Reconcile queued changes without overwriting newer edits."
    ),
    (
        410,
        400,
        "Client updates",
        "Active",
        "Sam Lee",
        "Prepare the signed installer and release announcement."
    ),
    (
        428,
        410,
        "Verify checksum",
        "Done",
        "Ben Wu",
        "Check the installer digest before distribution."
    ),
    (
        431,
        410,
        "Announce release",
        "Open",
        "Sam Lee",
        "Send release notes after rollout finishes."
    ),
    (
        500,
        0,
        "Storage",
        "Active",
        "Jo Kim",
        "Manage the lifetime of offline work."
    ),
    (
        512,
        500,
        "Chunk storage",
        "Active",
        "Jo Kim",
        "Keep resumable chunks until a transfer is confirmed."
    ),
    (
        514,
        512,
        "Persist upload offsets",
        "Open",
        "Jo Kim",
        "Store the last confirmed offset with the upload ID so Relay can resume safely."
    ),
    (
        515,
        512,
        "Expire orphaned chunks",
        "Done",
        "Sam Lee",
        "Delete abandoned chunks after seven days."
    ),
    (
        520,
        500,
        "Cache policy",
        "Open",
        "Noah Park",
        "Set a local storage budget for pending edits."
    ),
    (
        522,
        520,
        "Retain offline drafts",
        "Active",
        "Mira Chen",
        "Keep local changes until a successful sync."
    )
);

#[derive(Clone, Debug)]
pub struct Link {
    pub from: Id,
    pub target: Result<Identity, &'static str>,
    pub label: &'static str,
}
/// The words of a link's label, without the arrow of a Jira link.
fn wording(label: &str) -> &str {
    label.trim_start_matches(['←', '→']).trim()
}
/// Whether a link leads to an issue that blocks the one it belongs to. Jira sites name their own
/// links, so `None` means that the words don't say. Canopy Electron keeps the same names in `linkKind`
/// and `issueRelationships`. “Related” without an arrow is GitHub's own.
fn is_blocker(label: &str) -> Option<bool> {
    if label == "Related" {
        return Some(false);
    }
    match wording(label).to_lowercase().as_str() {
        "blocked by" | "is blocked by" | "depends on" => Some(true),
        "blocks" | "is depended on by" | "is dependend on by" | "relates to" | "is related to"
        | "duplicates" | "is duplicated by" | "clones" | "is cloned by" => Some(false),
        _ => None,
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completeness {
    Complete,
    Partial { next_cursor: Option<&'static str> },
}
#[derive(Clone, PartialEq)]
struct Data {
    issues: BTreeMap<Id, Issue>,
    search_text: BTreeMap<Id, String>,
    identities: BTreeMap<Identity, Id>,
    children: BTreeMap<Id, Vec<Id>>,
    links: BTreeMap<Id, Vec<(Id, &'static str)>>,
    targets: BTreeMap<Id, Result<Identity, &'static str>>,
    previews: BTreeMap<Identity, Issue>,
    /// Issues whose links could not all be read.
    unread: BTreeSet<Id>,
    /// Links from an earlier read, for issues whose links could not all be read since.
    carried: BTreeSet<Id>,
    completeness: Completeness,
    /// The provider has more issues than are here.
    more: bool,
}
impl Data {
    fn place(&self, id: Id) -> Option<Place> {
        if let Some(issue) = self.issues.get(&id) {
            return Some(Place::Issue(id, issue.identity.clone()));
        }
        let target = self.targets.get(&id)?.clone();
        self.links.iter().find_map(|(&source, edges)| {
            let (_, label) = edges.iter().find(|(row, _)| *row == id)?;
            Some(Place::Link {
                source,
                label,
                target: target.clone(),
            })
        })
    }
    fn find(&self, place: &Place) -> Option<Id> {
        match place {
            Place::Issue(id, identity) => {
                let same = |now: &&Issue| now.identity.is_same_issue(identity);
                self.issues.get(id).filter(same).map(|_| *id)
            }
            Place::Named {
                key,
                native_id,
                link: Some((source, label)),
            } => {
                let source = self.issues.values().find(|issue| issue.key == *source)?;
                let same = |target: &Identity| match native_id {
                    Some(id) => target.native_id == *id,
                    None => self.key_of(target) == Some(key),
                };
                let mut edges = self.links.get(&source.id)?.iter();
                edges
                    .find(|(row, now)| {
                        now == label && self.targets[row].as_ref().is_ok_and(same)
                    })
                    .map(|(row, _)| *row)
            }
            Place::Named { key, native_id, .. } => {
                let same = |issue: &&Issue| match native_id {
                    Some(id) => issue.identity.native_id == *id,
                    None => issue.key == *key,
                };
                self.issues.values().find(same).map(|issue| issue.id)
            }
            Place::Link {
                source,
                label,
                target,
            } => {
                let mut edges = self.links.get(source)?.iter();
                edges
                    .find(|(row, now)| now == label && self.targets.get(row) == Some(target))
                    .map(|(row, _)| *row)
            }
        }
    }
    fn key_of(&self, target: &Identity) -> Option<&String> {
        let issue = self.identities.get(target).map(|id| &self.issues[id]);
        Some(&issue.or_else(|| self.previews.get(target))?.key)
    }
    /// The issues above a row. For the row of a link, that includes the one it belongs to.
    fn parents(&self, row: Id) -> Option<BTreeSet<Id>> {
        let mut parents = BTreeSet::new();
        let mut above = match self.place(row)? {
            Place::Link { source, .. } => source,
            _ => self.issues.get(&row)?.parent,
        };
        while let Some(issue) = self.issues.get(&above) {
            if !parents.insert(above) {
                break;
            }
            above = issue.parent;
        }
        Some(parents)
    }
    fn root(&self, n: Id) -> Id {
        let mut current = n;
        let mut positions = BTreeMap::new();
        let mut ancestors = Vec::new();
        loop {
            if let Some(start) = positions.insert(current, ancestors.len()) {
                return *ancestors[start..].iter().min().unwrap();
            }
            ancestors.push(current);
            let parent = self.issues[&current].parent;
            if parent == 0 || !self.issues.contains_key(&parent) {
                return current;
            }
            current = parent;
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub id: Id,
    pub depth: usize,
    pub parent: Id,
    pub relation: Option<&'static str>,
    pub branch: bool,
    /// Whether the search and filters found this row, rather than something below it.
    pub matched: bool,
}
#[derive(Clone)]
pub struct Page {
    pub root: Id,
    pub opened: Option<Id>,
    view: View,
    /// The issue the person selected, while it has no row.
    lost: Option<Lost>,
    data: Arc<Data>,
}
/// Which rows a page shows. Everyone can read it, but only `Page` changes it, because every change
/// can hide the selected issue.
#[derive(Clone, Debug)]
pub struct View {
    pub selected: Id,
    pub folded: BTreeSet<Id>,
    pub query: String,
    pub links: bool,
    pub arrangement: Arrangement,
    /// The row shown whatever hides it, until another one is selected.
    pub revealed: Option<Id>,
    /// The same for an issue that is missing from the tree now, with its key. It may come back.
    pub away: Option<(Place, String)>,
}
impl std::ops::Deref for Page {
    type Target = View;
    fn deref(&self) -> &View {
        &self.view
    }
}
/// How to find a row again in newer data.
#[derive(Clone, Debug)]
pub enum Place {
    Issue(Id, Identity),
    /// An issue known only by its key and perhaps the provider's ID, such as from a file.
    Named {
        key: String,
        native_id: Option<String>,
        /// For the row of a link, the key of the issue it belongs to and the link's label.
        link: Option<(String, String)>,
    },
    /// Row IDs of links are local to one traversal, so the link itself is matched.
    Link {
        source: Id,
        label: &'static str,
        target: Result<Identity, &'static str>,
    },
}
impl Place {
    pub fn is_link(&self) -> bool {
        matches!(self, Self::Link { .. } | Self::Named { link: Some(_), .. })
    }
}
#[derive(Clone)]
struct Lost {
    place: Place,
    key: String,
    hidden: bool,
}

impl Page {
    pub fn new(n: Id) -> Self {
        let links = [
            (419, 514, "Blocked by"),
            (514, 419, "Blocks"),
            (421, 522, "Related"),
            (522, 421, "Related"),
        ]
        .map(|(from, to, label)| Link {
            from,
            target: Ok(ALL.iter().find(|i| i.id == to).unwrap().identity.clone()),
            label,
        });
        Self::from_issues(&ALL, &links, Completeness::Complete, n).unwrap()
    }
    pub fn from_pages(
        pages: &[&[Issue]],
        links: &[Link],
        completeness: Completeness,
        n: Id,
    ) -> Result<Self, &'static str> {
        let mut seen = BTreeMap::new();
        let mut merged = Vec::new();
        for issue in pages.iter().flat_map(|page| page.iter()) {
            if let Some(previous) = seen.insert(issue.id, issue) {
                if previous != issue {
                    return Err("Conflicting issue pages");
                }
            } else {
                merged.push(issue.clone());
            }
        }
        Self::from_issues(&merged, links, completeness, n)
    }
    pub fn from_issues(
        issues: &[Issue],
        links: &[Link],
        completeness: Completeness,
        n: Id,
    ) -> Result<Self, &'static str> {
        let mut data = Data {
            issues: BTreeMap::new(),
            search_text: BTreeMap::new(),
            identities: BTreeMap::new(),
            children: BTreeMap::new(),
            links: BTreeMap::new(),
            targets: BTreeMap::new(),
            previews: BTreeMap::new(),
            unread: BTreeSet::new(),
            carried: BTreeSet::new(),
            completeness,
            more: false,
        };
        let mut paths = BTreeSet::new();
        for issue in issues {
            if issue.id == 0 || data.issues.insert(issue.id, issue.clone()).is_some() {
                return Err("Duplicate or reserved issue handle");
            }
            if !paths.insert((issue.parent, &issue.identity)) {
                return Err("Duplicate issue under the same parent");
            }
            let primary = *data
                .identities
                .entry(issue.identity.clone())
                .or_insert(issue.id);
            let first = &data.issues[&primary];
            if (Issue {
                id: issue.id,
                parent: issue.parent,
                ..first.clone()
            }) != *issue
            {
                return Err("Conflicting occurrences of the same issue");
            }
            data.children
                .entry(issue.parent)
                .or_default()
                .push(issue.id);
        }
        Self::install_links(&mut data, links, &paths)?;
        if !data.issues.contains_key(&n) {
            return Err("Issue unavailable");
        }
        data.search_text = data
            .issues
            .iter()
            .map(|(&id, issue)| (id, issue.search_text()))
            .collect();
        Ok(Self {
            root: data.root(n),
            opened: Some(n),
            view: View {
                selected: n,
                folded: BTreeSet::new(),
                query: String::new(),
                links: true,
                arrangement: Arrangement::default(),
                revealed: None,
                away: None,
            },
            lost: None,
            data: Arc::new(data),
        })
    }
    fn install_links(
        data: &mut Data,
        links: &[Link],
        redundant: &BTreeSet<(Id, &Identity)>,
    ) -> Result<(), &'static str> {
        let mut next = data.issues.keys().next_back().copied().unwrap_or(0);
        let mut seen_links = BTreeSet::new();
        for link in links {
            if !seen_links.insert((link.from, &link.target, link.label)) {
                continue;
            }
            if !data.issues.contains_key(&link.from) {
                return Err("Link source unavailable");
            }
            if link
                .target
                .as_ref()
                .is_ok_and(|target| redundant.contains(&(link.from, target)))
            {
                continue;
            }
            next = next.checked_add(1).ok_or("Occurrence handles exhausted")?;
            data.targets.insert(next, link.target.clone());
            data.links
                .entry(link.from)
                .or_default()
                .push((next, link.label));
        }
        Ok(())
    }

    pub fn with_live_links(
        mut self,
        links: &[Link],
        previews: Vec<Issue>,
        incomplete: bool,
    ) -> Result<Self, &'static str> {
        let data = Arc::make_mut(&mut self.data);
        data.links.clear();
        data.targets.clear();
        data.previews = previews
            .into_iter()
            .map(|i| (i.identity.clone(), i))
            .collect();
        if incomplete {
            data.completeness = Completeness::Partial { next_cursor: None };
        }
        // A dependency on a child is still useful evidence in the live tree.
        Self::install_links(data, links, &BTreeSet::new())?;
        Ok(self)
    }

    /// Notes the issues whose links could not all be read.
    pub fn with_unread_links(mut self, unread: BTreeSet<Id>) -> Self {
        if !unread.is_empty() {
            Arc::make_mut(&mut self.data).unread = unread;
        }
        self
    }

    /// Marks the issues that could not be read in full. `more` says that the provider has issues
    /// beyond the most that are shown. Missing comments alone leave the tree itself complete.
    pub fn with_gaps(mut self, gaps: &BTreeMap<Id, Gaps>, more: bool) -> Self {
        let data = Arc::make_mut(&mut self.data);
        for (id, gaps) in gaps {
            let Some(issue) = data.issues.get_mut(id) else {
                continue;
            };
            issue.children_unknown |= gaps.children || gaps.not_selected;
            issue.facts.gaps = Gaps { children: false, ..*gaps };
            if issue.children_unknown {
                data.completeness = Completeness::Partial { next_cursor: None };
            }
        }
        data.more = more;
        if more {
            data.completeness = Completeness::Partial { next_cursor: None };
        }
        self
    }

    /// Whether the links of some issue could not be read.
    #[cfg(any(feature = "pilot", test))]
    pub(crate) fn lacks_links(&self) -> bool {
        !self.data.unread.is_empty()
    }

    /// Whether the provider has more issues in this tree than are shown.
    pub fn has_more(&self) -> bool {
        self.data.more
    }

    /// The same for its details, in full.
    pub fn gap_note(&self, id: Id) -> Option<String> {
        let id = self.destination(id).ok()?;
        let issue = self.data.issues.get(&id)?;
        if issue.facts.gaps.not_selected {
            return Some(
                "Canopy didn’t read the sub-issues, links and comments of this issue, because its repository isn’t selected for this account."
                    .into(),
            );
        }
        let missing = match (issue.children_unknown, issue.facts.gaps.comments) {
            (true, true) => "sub-issues and comments",
            (true, false) => "sub-issues",
            (false, true) => "comments",
            (false, false) => return None,
        };
        Some(format!("Canopy couldn’t read all {missing} of this issue."))
    }

    /// What to say on the row of an issue that could not be read in full.
    pub fn gap(&self, id: Id) -> Option<&'static str> {
        let issue = self.data.issues.get(&id)?;
        if issue.facts.gaps.not_selected {
            return Some("Repository not selected");
        }
        let some = !self.data.children_of(id).is_empty();
        Some(match (issue.children_unknown, issue.facts.gaps.comments) {
            (true, false) if some => "Some children unavailable",
            (true, false) => "Children unavailable",
            (true, true) if some => "Some children and comments unavailable",
            (true, true) => "Children and comments unavailable",
            (false, true) if issue.comments.is_empty() => "Comments unavailable",
            (false, true) => "Some comments unavailable",
            (false, false) => return None,
        })
    }

    /// Adds the links `before` had for issues whose links could not be read this time, so that a
    /// link that is only missing doesn't look removed.
    #[cfg(feature = "pilot")]
    pub(crate) fn keeping_unread_links(mut self, before: &Self) -> Result<Self, &'static str> {
        let edges = |page: &Self, source: &Id| -> Vec<Link> {
            page.data
                .links
                .get(source)
                .into_iter()
                .flatten()
                .map(|(row, label)| Link {
                    from: *source,
                    target: page.data.targets[row].clone(),
                    label,
                })
                .collect()
        };
        let mut links: Vec<_> = self
            .data
            .links
            .keys()
            .flat_map(|source| edges(&self, source))
            .collect();
        let read = links.len();
        for source in &self.data.unread {
            for link in edges(before, source) {
                if !links[..read].iter().any(|known| {
                    known.from == link.from
                        && known.label == link.label
                        && known.target == link.target
                }) {
                    links.push(link);
                }
            }
        }
        if links.len() == read {
            return Ok(self);
        }
        let data = Arc::make_mut(&mut self.data);
        for link in &links[read..] {
            if let Ok(target) = &link.target
                && let Some(preview) = before
                    .data
                    .previews
                    .get(target)
                    .or_else(|| before.data.issues.get(before.data.identities.get(target)?))
            {
                data.previews
                    .entry(target.clone())
                    .or_insert_with(|| preview.clone());
            }
        }
        data.links.clear();
        data.targets.clear();
        Self::install_links(data, &links, &BTreeSet::new())?;
        // Handles follow the order of `links`.
        data.carried = data.targets.keys().skip(read).copied().collect();
        Ok(self)
    }

    /// Whether both hold the same issues and links, whatever is selected, folded or searched.
    #[cfg(feature = "pilot")]
    pub(crate) fn same_data(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data) || self.data == other.data
    }

    pub fn shares_data(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data)
    }

    /// The issues of this page, the ones only linked to, and every link.
    #[cfg(feature = "pilot")]
    pub(crate) fn contents(&self) -> (Vec<&Issue>, Vec<&Issue>, Vec<Link>) {
        let mut issues = vec![];
        let mut stack = vec![0];
        while let Some(parent) = stack.pop() {
            for child in self.data.children.get(&parent).into_iter().flatten() {
                issues.push(&self.data.issues[child]);
                stack.push(*child);
            }
        }
        let links = self.data.links.iter().flat_map(|(from, edges)| {
            edges.iter().map(|(row, label)| Link {
                from: *from,
                target: self.data.targets[row].clone(),
                label,
            })
        });
        (issues, self.data.previews.values().collect(), links.collect())
    }

    pub fn linked_preview(&self, row: Id) -> Option<&Issue> {
        self.data
            .previews
            .get(self.data.targets.get(&row)?.as_ref().ok()?)
    }

    pub fn formal_id(&self, identity: &Identity) -> Option<Id> {
        self.data.identities.get(identity).copied()
    }

    #[cfg(feature = "pilot")]
    pub(crate) fn format_text(mut self, read: fn(&str) -> String) -> Self {
        let data = Arc::make_mut(&mut self.data);
        for issue in data.issues.values_mut().chain(data.previews.values_mut()) {
            if let Description::Text(text) | Description::Rich(text) = &mut issue.body {
                *text = read(text);
            }
            for comment in &mut issue.comments {
                *comment = read(comment);
            }
        }
        self
    }

    pub fn apply_titles(&mut self, titles: &BTreeMap<Identity, String>) {
        if titles.is_empty() {
            return;
        }
        let data = Arc::make_mut(&mut self.data);
        for (identity, preview) in &mut data.previews {
            if let Some(title) = titles.get(identity) {
                preview.title.clone_from(title);
            }
        }
        for issue in data.issues.values_mut() {
            if let Some(title) = titles.get(&issue.identity) {
                issue.title.clone_from(title);
                data.search_text.insert(issue.id, issue.search_text());
            }
        }
        self.reconcile();
    }

    /// The same tree with one issue changed, wherever it appears. `None` if it isn't here.
    pub fn with_issue(
        &self,
        identity: &Identity,
        change: impl Fn(&mut Issue),
    ) -> Option<Self> {
        let known = |issue: &Issue| issue.identity == *identity;
        let mut issues = self.data.issues.values().chain(self.data.previews.values());
        if !issues.any(known) {
            return None;
        }
        let mut page = self.clone();
        let data = Arc::make_mut(&mut page.data);
        if let Some(preview) = data.previews.get_mut(identity) {
            change(preview);
        }
        for issue in data.issues.values_mut().filter(|issue| known(issue)) {
            change(issue);
            data.search_text.insert(issue.id, issue.search_text());
        }
        Some(page)
    }

    pub fn roots(&self) -> &[Id] {
        self.data
            .children
            .get(&0)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The row of `fresh` that shows what row `id` shows here.
    fn moved(&self, id: Id, fresh: &Self) -> Option<Id> {
        fresh.data.find(&self.data.place(id)?)
    }

    /// Replaces the issues. A selected row that is hidden now gives way to the closest one left.
    pub fn refresh_from(&mut self, fresh: &Self) {
        let before = self.clone();
        let remap = |id| before.moved(id, fresh);
        let wanted = self.wanted();
        self.opened = self.opened.and_then(remap);
        let revealed = self.revealed_place();
        self.view.revealed = revealed.as_ref().and_then(|(place, _)| fresh.data.find(place));
        self.view.away = revealed.filter(|_| self.view.revealed.is_none());
        self.view.folded = self.folded.iter().copied().filter_map(remap).collect();
        self.data = fresh.data.clone();
        self.settle(wanted, Some(&before));
    }

    /// Like `refresh_from`, and returns where row `top` is now. If its issue is gone, that is the
    /// closest row above it that is still there. The second value tells the two apart.
    pub fn refresh_keeping(&mut self, fresh: &Self, top: usize) -> Option<(usize, bool)> {
        let before = self.clone();
        self.refresh_from(fresh);
        let rows = self.rows();
        let above = before.rows().into_iter().take(top + 1).rev();
        above.enumerate().find_map(|(distance, row)| {
            let id = before.moved(row.id, fresh)?;
            let now = rows.iter().position(|row| row.id == id)?;
            Some((now, distance == 0))
        })
    }

    pub fn completeness(&self) -> Completeness {
        self.data.completeness
    }
    pub fn destination(&self, n: Id) -> Result<Id, &'static str> {
        if self.data.issues.contains_key(&n) {
            return Ok(n);
        }
        let target = self
            .data
            .targets
            .get(&n)
            .ok_or("Issue unavailable")?
            .as_ref()
            .map_err(|&error| error)?;
        self.data
            .identities
            .get(target)
            .copied()
            .ok_or("Linked issue unavailable")
    }
    #[cfg(feature = "pilot")]
    pub(crate) fn root_key(&self) -> &str {
        &self.data.issues[&self.root].key
    }
    /// Every loaded issue with its key and title.
    #[cfg(feature = "kit")]
    pub(crate) fn headings(&self) -> impl Iterator<Item = (Id, &str, &str)> {
        let issues = self.data.issues.values();
        issues.map(|issue| (issue.id, issue.key.as_str(), issue.title.as_str()))
    }
    /// The key and title of a loaded issue.
    #[cfg(feature = "kit")]
    pub(crate) fn heading(&self, id: Id) -> (&str, &str) {
        let issue = &self.data.issues[&id];
        (&issue.key, &issue.title)
    }
    #[cfg(feature = "kit")]
    pub(crate) fn status(&self, id: Id) -> &str {
        &self.data.issues[&id].status
    }
    pub fn issue(&self, n: Id) -> Issue {
        if let Ok(id) = self.destination(n) {
            return self.data.issues[&id].clone();
        }
        if let Some(preview) = self.linked_preview(n) {
            return preview.clone();
        }
        Issue {
            id: n,
            parent: 0,
            identity: self
                .data
                .targets
                .get(&n)
                .cloned()
                .and_then(Result::ok)
                .unwrap_or(Identity {
                    project: PROJECT,
                    native_id: "unavailable".into(),
                }),
            key: "Unavailable".into(),
            title: "Issue unavailable".into(),
            status: "Unavailable".into(),
            done: None,
            priority: None,
            children_unknown: false,
            who: "".into(),
            body: Description::Unavailable,
            labels: vec![],
            comments: vec![],
            facts: Facts::default(),
        }
    }
    pub fn links_for(&self, n: Id) -> Vec<(Id, &'static str)> {
        // Link occurrences are terminal, including when their target has links.
        self.data.links.get(&n).cloned().unwrap_or_default()
    }
    pub fn navigate(&self, n: Id) -> Result<Self, &'static str> {
        let id = self.destination(n)?;
        Ok(Self {
            root: self.data.root(id),
            opened: Some(id),
            view: View {
                selected: id,
                folded: BTreeSet::new(),
                query: String::new(),
                links: self.links,
                arrangement: Arrangement {
                    filters: Filters::default(),
                    ..self.arrangement.clone()
                },
                revealed: Some(id),
                away: None,
            },
            lost: None,
            data: self.data.clone(),
        })
    }
    /// The same tree with every row in the provider's order.
    pub fn whole(&self) -> Self {
        let mut whole = self.clone();
        whole.view.folded.clear();
        whole.view.query.clear();
        whole.view.arrangement = Arrangement::default();
        whole.view.revealed = None;
        whole.view.away = None;
        whole.reconcile();
        whole
    }
    pub fn tasks(&self) -> Vec<Id> {
        let mut whole = self.whole();
        whole.view.links = false;
        whole
            .rows()
            .into_iter()
            .filter_map(|row| (self.data.issues[&row.id].done == Some(false)).then_some(row.id))
            .collect()
    }

    pub fn ancestors(&self, mut id: Id) -> Option<Vec<Id>> {
        let mut path = Vec::new();
        while id != self.root {
            id = self.data.issues.get(&id)?.parent;
            if path.len() >= self.data.issues.len() {
                return None;
            }
            path.push(id);
        }
        path.reverse();
        Some(path)
    }

    pub fn reveal_task(&mut self, id: Id) -> bool {
        self.data
            .issues
            .get(&id)
            .is_some_and(|i| i.done == Some(false))
            && self.reveal(id)
    }

    /// Clears the search and shows an issue.
    pub fn reveal(&mut self, id: Id) -> bool {
        self.show(id) && {
            self.view.query.clear();
            true
        }
    }

    /// Selects and opens an issue. It stays visible, even if the search, the filters or Hide done
    /// would hide it, until another row is selected or one of them changes.
    pub fn show(&mut self, id: Id) -> bool {
        let Some(path) = self.ancestors(id) else {
            return false;
        };
        for parent in path {
            self.view.folded.remove(&parent);
        }
        self.view.revealed = Some(id);
        self.choose(id);
        self.opened = Some(id);
        true
    }
    /// Like `show`, but leaves the open details as they are.
    pub fn bring_up(&mut self, id: Id) -> bool {
        let opened = self.opened;
        self.show(id) && {
            self.opened = opened;
            self.reconcile();
            true
        }
    }

    /// What the links of an issue say about what blocks it, for its row in Next tasks.
    pub fn blockers(&self, id: Id) -> String {
        let mut active = Vec::new();
        let mut check = Vec::new();
        let mut others = self.completeness() != Completeness::Complete;
        for (row, label) in self.links_for(id) {
            let blocker = is_blocker(label);
            if blocker == Some(false) {
                continue;
            }
            let target = match self.destination(row) {
                Ok(id) => self.data.issues.get(&id),
                Err(_) => self.linked_preview(row),
            };
            let Some(target) = target else {
                others = true;
                continue;
            };
            let key = target.key.as_str();
            // A link that couldn't be read again may be gone.
            let certain = blocker.is_some() && !self.data.carried.contains(&row);
            match target.done {
                Some(true) => {}
                Some(false) if certain => {
                    if !active.contains(&key) {
                        active.push(key);
                    }
                }
                _ => {
                    if !check.contains(&(wording(label), key)) {
                        check.push((wording(label), key));
                    }
                }
            }
        }
        check.retain(|(_, key)| !active.contains(key));
        let check: Vec<_> = check.iter().map(|(name, key)| format!("“{name}” {key}")).collect();
        let (active, check) = (active.join(", "), check.join(", "));
        let maybe = if others { ", maybe others" } else { "" };
        match (active.is_empty(), check.is_empty()) {
            (false, true) => format!("Blocked by {active}{maybe}"),
            (false, false) => format!("Blocked by {active}{maybe}. Check {check}"),
            (true, false) => format!("Blockers unknown. Check {check}{maybe}"),
            (true, true) if others => "Blockers unknown".into(),
            (true, true) => "No known blockers".into(),
        }
    }

    fn matches_query(&self, n: Id, query: &str) -> bool {
        if let Some(text) = self.data.search_text.get(&n) {
            return text.contains(query);
        }
        // Linked rows share their target's text. Missing targets use the visible placeholder.
        match self.destination(n) {
            Ok(target) => self.data.search_text[&target].contains(query),
            Err(_) => self.issue(n).search_text().contains(query),
        }
    }

    pub fn rows(&self) -> Vec<Row> {
        self.rows_for(&self.query.trim().to_lowercase())
    }

    fn rows_for(&self, query: &str) -> Vec<Row> {
        let shown = self.shown(query);
        let visible = |id: &Id| shown.as_ref().is_none_or(|shown| shown.has(*id));
        let matched = |id| shown.as_ref().is_some_and(|shown| shown.matches(id));
        let expanded = self.is_narrowed();
        let mut out: Vec<Row> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut stack = vec![(self.root, 0, 0, None)];
        if !visible(&self.root) {
            return out;
        }
        while let Some((id, parent, depth, relation)) = stack.pop() {
            if relation.is_none() && !seen.insert(id) {
                continue;
            }
            let mut row = Row {
                id,
                parent,
                depth,
                relation,
                branch: false,
                matched: matched(id),
            };
            // Link occurrences are terminal, including when their target has links.
            if relation.is_none() {
                let children = self.data.children_of(id);
                let links = if self.links { self.data.links_of(id) } else { &[] };
                row.branch = children.iter().any(visible) || links.iter().any(|(id, _)| visible(id));
                if row.branch && (expanded || !self.folded.contains(&id)) {
                    for (target, label) in links.iter().rev().filter(|(id, _)| visible(id)) {
                        stack.push((*target, id, depth + 1, Some(*label)));
                    }
                    for child in self.sorted(children).into_iter().rev().filter(visible) {
                        stack.push((child, id, depth + 1, None));
                    }
                }
            }
            out.push(row);
        }
        out
    }
    /// Selects the issue the person asked for.
    pub fn choose(&mut self, n: Id) {
        self.view.selected = n;
        self.view.away = None;
        self.lost = None;
        if self.revealed.is_none_or(|row| row == n) {
            return;
        }
        // The parents of a revealed row may be shown only because of it.
        let revealed = self.view.revealed.take();
        if !self.rows().iter().any(|row| row.id == n) {
            self.view.revealed = revealed;
        }
        self.reconcile();
    }
    pub fn toggle(&mut self, n: Id) {
        self.choose(n);
        self.opened = if self.opened == Some(n) {
            None
        } else {
            Some(n)
        };
    }
    pub fn fold(&mut self, n: Id) {
        if self.is_narrowed() {
            return;
        }
        if !self.view.folded.remove(&n) {
            self.view.folded.insert(n);
        }
        self.choose(n);
        self.reconcile();
    }
    /// Shows or hides the rows of linked issues.
    pub fn show_links(&mut self, links: bool) {
        self.change(|view| view.links = links);
    }
    pub fn clear_search(&mut self) {
        self.change(|view| view.query.clear());
    }
    /// Clears everything that hides rows, except the folds that don't hide the selected one.
    pub fn reset(&mut self) {
        let wanted = self.wanted();
        let linked = wanted.as_ref().is_some_and(|lost| lost.place.is_link());
        self.unfold_to(wanted.as_ref());
        self.change(|view| {
            view.query.clear();
            view.arrangement.filters = Filters::default();
            view.arrangement.hide_done = false;
            view.links |= linked;
        });
    }
    fn change(&mut self, change: impl FnOnce(&mut View)) {
        let before = self.clone();
        let wanted = self.wanted();
        change(&mut self.view);
        // Folds count again once nothing narrows the tree.
        if before.is_narrowed() && !self.is_narrowed() {
            self.unfold_to(wanted.as_ref());
        }
        self.settle(wanted, Some(&before));
    }
    fn unfold_to(&mut self, wanted: Option<&Lost>) {
        let row = wanted.and_then(|lost| self.data.find(&lost.place));
        for parent in row.and_then(|row| self.data.parents(row)).unwrap_or_default() {
            self.view.folded.remove(&parent);
        }
    }
    /// Shows rows the way they were left earlier, perhaps with older data. `selected` and its key
    /// are what the person had selected.
    pub fn restore(&mut self, view: View, opened: Option<Id>, selected: Option<(Place, String)>) {
        (self.view, self.opened) = (view, opened);
        let wanted = selected.map(|(place, key)| Lost {
            place,
            key,
            hidden: false,
        });
        self.settle(wanted.or_else(|| self.wanted()), None);
    }
    /// Says why the issue the person selected isn't selected now, if so. Until they choose another
    /// one, `selected` only stands in for it.
    pub fn lost(&self) -> Option<String> {
        let Lost { key, hidden, .. } = self.lost.as_ref()?;
        let place = if *hidden { "now hidden" } else { "no longer in this tree" };
        Some(format!("{key} is {place}. Choose another issue."))
    }
    /// The issue the person selected and its key, even while another one stands in for it.
    #[cfg(feature = "pilot")]
    pub(crate) fn wanted_place(&self) -> Option<(Place, String)> {
        self.wanted().map(|lost| (lost.place, lost.key))
    }
    /// The issue that is shown whatever hides it and its key, even while the tree doesn't have it.
    pub(crate) fn revealed_place(&self) -> Option<(Place, String)> {
        let here = self.revealed.and_then(|id| Some((self.data.place(id)?, self.issue(id).key)));
        here.or_else(|| self.away.clone())
    }
    fn wanted(&self) -> Option<Lost> {
        self.lost.clone().or_else(|| {
            Some(Lost {
                place: self.data.place(self.selected)?,
                key: self.issue(self.selected).key,
                hidden: false,
            })
        })
    }
    /// Keeps the selection and the open details on rows that are shown. An issue that comes back is
    /// selected again unless the person has chosen another one.
    pub fn reconcile(&mut self) {
        self.settle(self.wanted(), None);
    }
    /// If the selected row is hidden now, the closest one that was shown `before` stands in for it.
    fn settle(&mut self, wanted: Option<Lost>, before: Option<&Self>) {
        let rows = self.rows();
        let shown = |id: &Id| rows.iter().any(|row| row.id == *id);
        let found = wanted.as_ref().and_then(|lost| self.data.find(&lost.place));
        let selected = found.filter(shown).unwrap_or_else(|| {
            before
                .filter(|before| found.is_some() || before.lost.is_some())
                .and_then(|before| self.closest(before, shown))
                .or(rows.first().map(|row| row.id))
                .unwrap_or(self.root)
        });
        self.opened = self.opened.filter(shown);
        self.view.selected = selected;
        self.lost = wanted.filter(|_| found != Some(selected)).map(|lost| Lost {
            hidden: found.is_some(),
            ..lost
        });
    }
    /// The row closest to the one selected `before`, looking below it first.
    fn closest(&self, before: &Self, shown: impl Fn(&Id) -> bool) -> Option<Id> {
        let rows = before.rows();
        let at = rows.iter().position(|row| row.id == before.selected)?;
        let (above, below) = rows.split_at(at);
        below
            .iter()
            .chain(above.iter().rev())
            .filter_map(|row| before.moved(row.id, self))
            .find(shown)
    }
    pub fn search(&mut self, q: String) {
        self.view.query = q;
        self.opened = None;
        self.lost = None;
        self.view.revealed = None;
        self.view.away = None;
        let query = self.query.trim().to_lowercase();
        let rows = self.rows_for(&query);
        self.view.selected = rows
            .iter()
            .find(|r| r.matched)
            .or(rows.first())
            .map_or(self.root, |r| r.id);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ids(p: &Page) -> Vec<Id> {
        p.rows()
            .iter()
            .map(|r| p.destination(r.id).unwrap())
            .collect()
    }
    fn custom(id: Id, parent: Id) -> Issue {
        Issue {
            id,
            parent,
            identity: Identity {
                project: PROJECT,
                native_id: id.to_string(),
            },
            ..ALL[0].clone()
        }
    }
    #[test]
    fn fixture_folds_search_and_one_hop_navigation() {
        let mut p = Page::new(419);
        assert_eq!(
            ids(&p),
            [400, 402, 417, 419, 423, 514, 421, 522, 410, 428, 431]
        );
        let linked = p.links_for(419)[0].0;
        assert_ne!(linked, 514);
        assert_eq!(p.issue(linked).key, "#514");
        assert_eq!(p.issue(514).title, "Persist upload offsets");
        assert_eq!(p.destination(419), Ok(419));
        assert!(p.links_for(linked).is_empty());
        let other = p.navigate(linked).unwrap();
        assert_eq!(
            (other.root, other.selected, other.opened),
            (500, 514, Some(514))
        );
        assert!(Arc::ptr_eq(&p.data, &other.data));
        assert!(!other.rows().iter().any(|r| r.id == 423));
        p.toggle(419);
        assert_eq!(p.opened, None);
        p.toggle(419);
        p.fold(419);
        assert_eq!(p.opened, Some(419));
        assert_eq!(ids(&p), [400, 402, 417, 419, 421, 522, 410, 428, 431]);
        p.search("CHECKSUM".into());
        assert_eq!(ids(&p), [400, 402, 419, 423, 410, 428]);
        assert_eq!(p.selected, 423);
        p.fold(402);
        assert!(!p.folded.contains(&402));
        p.search("".into());
        assert!(!ids(&p).contains(&423));
        p.search("nothing here".into());
        assert!(p.rows().is_empty());
    }
    #[test]
    fn a_refresh_keeps_the_row_at_the_top_and_follows_moved_issues() {
        let tree = |rows: &[(Id, Id)]| {
            let issues: Vec<_> = rows.iter().map(|(id, parent)| custom(*id, *parent)).collect();
            Page::from_issues(&issues, &[], Completeness::Complete, 1).unwrap()
        };
        let before = || {
            let mut page = tree(&[(1, 0), (2, 1), (3, 1), (4, 3), (5, 3)]);
            page.fold(2);
            page.choose(5);
            page
        };
        let mut page = before();
        let same = tree(&[(1, 0), (2, 1), (3, 1), (4, 3), (5, 3)]);
        assert_eq!(page.refresh_keeping(&same, 3), Some((3, true)));
        // Two rows appear above, and the selected issue moves to another parent.
        let more = tree(&[(1, 0), (6, 1), (7, 6), (2, 1), (3, 1), (4, 3), (5, 6)]);
        assert_eq!(page.refresh_keeping(&more, 3), Some((6, true)));
        assert_eq!((page.selected, page.ancestors(5).unwrap()), (5, vec![1, 6]));
        assert!(page.folded.contains(&2));
        // The top row and the one above it are gone.
        let mut page = before();
        let fewer = tree(&[(1, 0), (2, 1), (5, 2)]);
        assert_eq!(page.refresh_keeping(&fewer, 3), Some((1, false)));
        // An issue that moved to another project is still the same one.
        let mut moved = [custom(1, 0), custom(5, 1)];
        moved[1].identity.project.name = "elsewhere";
        let moved = Page::from_issues(&moved, &[], Completeness::Complete, 1).unwrap();
        let mut page = before();
        page.refresh_from(&moved);
        assert_eq!(page.selected, 5);
        // The ID now belongs to another issue.
        let mut other = [custom(1, 0), custom(5, 1)];
        other[1].identity.native_id = "50".into();
        let other = Page::from_issues(&other, &[], Completeness::Complete, 1).unwrap();
        let mut page = before();
        page.refresh_from(&other);
        assert_eq!(page.selected, 1);
    }
    #[cfg(feature = "pilot")]
    #[test]
    fn only_links_that_could_not_be_read_are_carried_over() {
        let link = |from, to: &Issue, label| Link {
            from,
            target: Ok(to.identity.clone()),
            label,
        };
        let far = custom(9, 0);
        let near = custom(3, 1);
        let tree = |links: &[Link], previews, unread: &[Id]| {
            let issues = [custom(1, 0), custom(2, 1), near.clone()];
            Page::from_issues(&issues, &[], Completeness::Complete, 1)
                .unwrap()
                .with_live_links(links, previews, !unread.is_empty())
                .unwrap()
                .with_unread_links(unread.iter().copied().collect())
        };
        let before = tree(
            &[
                link(1, &far, "blocks"),
                link(2, &far, "blocks"),
                link(2, &near, "blocks"),
            ],
            vec![far.clone()],
            &[],
        );
        let labels = |page: &Page, id| {
            let links = page.links_for(id).into_iter();
            let links = links.map(|(row, label)| (page.issue(row).key, label));
            links.collect::<Vec<_>>()
        };
        let read = tree(&[link(2, &near, "blocks")], vec![], &[2]);
        let kept = read.clone().keeping_unread_links(&before).unwrap();
        assert_eq!(labels(&kept, 1), []);
        assert_eq!(labels(&kept, 2).len(), 2);
        assert!(kept.linked_preview(kept.links_for(2)[1].0).is_some());
        assert!(!kept.same_data(&before));
        let again = read.keeping_unread_links(&kept).unwrap();
        assert!(again.same_data(&kept));
        // Every link was read, so the missing ones are really gone.
        let whole = tree(&[], vec![], &[]);
        let whole = whole.keeping_unread_links(&before).unwrap();
        assert_eq!(labels(&whole, 2), []);
    }
    #[test]
    fn hiding_links_reconciles_occurrence_state() {
        let mut p = Page::new(419);
        let linked = p.links_for(419)[0].0;
        p.toggle(linked);
        p.show_links(false);
        assert_eq!(p.opened, None);
        assert_eq!(p.selected, 421);
        assert_eq!(p.rows().len(), 9);
        let formal = p.navigate(linked).unwrap();
        assert_eq!(formal.selected, 514);
        assert!(!formal.links);
    }
    #[test]
    fn identities_occurrences_cycles_and_missing_results() {
        let mut a = custom(1, 2);
        a.key = "#7".into();
        a.title = "Same title".into();
        let mut b = custom(2, 1);
        b.key = "#7".into();
        b.title = "Same title".into();
        b.identity.project.connection.account = "other";
        b.identity.project.connection.provider = Provider::Jira;
        let c = custom(3, 999);
        let absent = Identity {
            native_id: "missing".into(),
            ..a.identity.clone()
        };
        let edges = [
            Link {
                from: 1,
                target: Ok(b.identity.clone()),
                label: "Child already shown",
            },
            Link {
                from: 1,
                target: Ok(c.identity.clone()),
                label: "Related",
            },
            Link {
                from: 2,
                target: Ok(c.identity.clone()),
                label: "Blocks",
            },
            Link {
                from: 2,
                target: Ok(absent),
                label: "Blocked by",
            },
        ];
        let p = Page::from_issues(
            &[a, b, c.clone()],
            &[
                edges[0].clone(),
                edges[1].clone(),
                edges[1].clone(),
                edges[2].clone(),
                edges[3].clone(),
            ],
            Completeness::Partial {
                next_cursor: Some("page2"),
            },
            1,
        )
        .unwrap();
        assert_eq!(p.root, 1);
        assert_eq!(p.navigate(2).unwrap().root, 1);
        assert_eq!(p.navigate(3).unwrap().root, 3);
        assert_eq!(p.links_for(1).len(), 1);
        assert_eq!(p.rows().iter().filter(|r| r.relation.is_none()).count(), 2);
        let first = p.links_for(1)[0].0;
        let second = p.links_for(2)[0].0;
        assert_ne!(first, second);
        assert_eq!(p.destination(first), Ok(3));
        assert_eq!(p.destination(second), Ok(3));
        assert_eq!(p.issue(1).key, p.issue(2).key);
        assert_ne!(p.issue(1).identity, p.issue(2).identity);
        let unavailable = p.links_for(2)[1].0;
        assert_eq!(p.issue(unavailable).body, Description::Unavailable);
        assert_eq!(p.destination(unavailable), Err("Linked issue unavailable"));
        assert!(p.navigate(unavailable).is_err());
        assert!(p.navigate(9999).is_err());
        assert_eq!(
            p.completeness(),
            Completeness::Partial {
                next_cursor: Some("page2")
            }
        );
        assert_eq!(p.navigate(3).unwrap().completeness(), p.completeness());
        let final_partial =
            Page::from_issues(&[c], &[], Completeness::Partial { next_cursor: None }, 3).unwrap();
        assert_eq!(final_partial.rows().len(), 1);
    }
    #[test]
    fn cycle_root_is_independent_of_entry_path() {
        let issues = [custom(1, 5), custom(5, 6), custom(6, 5)];
        let p = Page::from_issues(&issues, &[], Completeness::Complete, 1).unwrap();
        assert_eq!(p.root, 5);
        assert_eq!(p.navigate(6).unwrap().root, 5);
        assert_eq!(ids(&p), [5, 1, 6]);
    }
    #[test]
    fn overlapping_pages_merge_and_reject_conflicts() {
        let a = custom(1, 0);
        let b = custom(2, 1);
        let c = custom(3, 2);
        let p = Page::from_pages(
            &[&[a.clone(), b.clone()], &[b.clone(), c.clone()]],
            &[],
            Completeness::Partial {
                next_cursor: Some("next"),
            },
            3,
        )
        .unwrap();
        assert_eq!(ids(&p), [1, 2, 3]);
        assert_eq!(
            p.completeness(),
            Completeness::Partial {
                next_cursor: Some("next")
            }
        );
        assert!(
            Page::from_pages(
                &[
                    &[a.clone(), b.clone()],
                    &[Issue {
                        title: "Changed".into(),
                        ..b.clone()
                    }]
                ],
                &[],
                Completeness::Complete,
                1
            )
            .is_err()
        );
        assert!(
            Page::from_pages(
                &[std::slice::from_ref(&a), &[Issue { id: 2, ..a.clone() }]],
                &[],
                Completeness::Complete,
                1
            )
            .is_err()
        );
        let first = custom(7, 1);
        let ordered = Page::from_pages(
            &[&[a.clone(), first.clone()], &[first, b.clone()]],
            &[],
            Completeness::Complete,
            1,
        )
        .unwrap();
        assert_eq!(ids(&ordered), [1, 7, 2]);
        let complete = Page::from_pages(
            &[&[a.clone(), b.clone()], &[b.clone(), c.clone()]],
            &[],
            Completeness::Complete,
            1,
        )
        .unwrap();
        assert_eq!(complete.completeness(), Completeness::Complete);
        assert_eq!(ids(&complete), [1, 2, 3]);
    }
    #[test]
    fn repeated_formal_paths_keep_their_own_selection_and_children() {
        let first = custom(1, 0);
        let second = custom(2, 0);
        let shared = custom(3, 1);
        let repeated = Issue {
            id: 4,
            parent: 2,
            ..shared.clone()
        };
        let child = custom(5, 4);
        let mut p = Page::from_issues(
            &[
                first.clone(),
                second.clone(),
                shared.clone(),
                repeated.clone(),
                child,
            ],
            &[
                Link {
                    from: 2,
                    target: Ok(shared.identity.clone()),
                    label: "Related",
                },
                Link {
                    from: 3,
                    target: Err("Could not load linked issue"),
                    label: "Blocked by",
                },
            ],
            Completeness::Complete,
            4,
        )
        .unwrap();
        assert_eq!(ids(&p), [2, 4, 5]);
        assert_eq!(p.selected, 4);
        p.fold(4);
        assert_eq!(ids(&p), [2, 4]);
        let other = p.navigate(3).unwrap();
        assert_eq!(other.root, 1);
        assert_eq!(other.issue(3).identity, p.issue(4).identity);
        assert_eq!(
            other.navigate(other.links_for(3)[0].0).err(),
            Some("Could not load linked issue")
        );
        assert!(
            Page::from_issues(
                &[
                    first,
                    second,
                    shared,
                    Issue {
                        title: "Different".into(),
                        ..repeated
                    }
                ],
                &[],
                Completeness::Complete,
                1
            )
            .is_err()
        );
    }

    #[test]
    fn search_keys_and_owners_keep_ancestry_and_folds() {
        let mut p = Page::new(419);
        p.fold(402);
        p.search("#423".into());
        assert_eq!(ids(&p), [400, 402, 419, 423]);
        p.search("ben wu".into());
        assert_eq!(ids(&p), [400, 410, 428]);
        p.search(String::new());
        assert!(!ids(&p).contains(&419));
    }

    #[test]
    fn edits_and_refresh_update_search_for_links_and_repeated_issues() {
        let root = custom(1, 0);
        let mut target = custom(2, 0);
        target.title = "Initial title".into();
        let repeat = Issue {
            id: 3,
            parent: 4,
            ..target.clone()
        };
        let links = [Link {
            from: 1,
            target: Ok(target.identity.clone()),
            label: "Blocks",
        }];
        let mut p = Page::from_issues(
            &[root.clone(), target.clone(), repeat, custom(4, 0)],
            &links,
            Completeness::Complete,
            1,
        )
        .unwrap();
        let mut original = p.clone();
        let linked = p.links_for(1)[0].0;
        p.apply_titles(&BTreeMap::from([(
            target.identity.clone(),
            "Révisé".into(),
        )]));
        p.search("  RÉVISÉ  ".into());
        assert_eq!(p.selected, linked);
        assert_eq!(ids(&p), [1, 2]);
        for id in [2, 3] {
            let mut other = p.navigate(id).unwrap();
            other.search("révisé".into());
            assert_eq!(other.selected, id);
            assert_eq!(other.rows().last().unwrap().id, id);
            other.search("initial title".into());
            assert!(other.rows().is_empty());
        }
        original.search("initial title".into());
        assert_eq!(original.selected, linked);
        original.search("révisé".into());
        assert!(original.rows().is_empty());

        target.title = "Reassigned".into();
        target.status = "Triaged".into();
        target.who = "Zoë".into();
        let fresh = Page::from_issues(&[root, target], &links, Completeness::Complete, 1).unwrap();
        p.refresh_from(&fresh);
        assert!(p.rows().is_empty());
        assert_eq!(p.selected, 1);
        p.search("reassigned TRIAGED zoë".into());
        assert_eq!(p.selected, fresh.links_for(1)[0].0);
        assert_eq!(ids(&p), [1, 2]);
    }

    #[test]
    fn unavailable_links_match_only_the_displayed_placeholder() {
        let mut p = Page::from_issues(
            &[custom(1, 0)],
            &[Link {
                from: 1,
                target: Err("private error"),
                label: "Related",
            }],
            Completeness::Complete,
            1,
        )
        .unwrap();
        let linked = p.links_for(1)[0].0;
        p.search("issue unavailable".into());
        assert_eq!(p.selected, linked);
        assert_eq!(p.rows().len(), 2);
        assert_eq!(p.destination(linked), Err("private error"));
        p.search("private error".into());
        assert!(p.rows().is_empty());
    }

    #[test]
    fn refresh_tracks_link_direction_across_reordering_and_removal() {
        let mut p = Page::new(419);
        p.toggle(p.links_for(419)[0].0);
        let old = p.selected;
        let target = p.issue(514).identity;
        let links = ["Related", "Blocked by"].map(|label| Link {
            from: 419,
            target: Ok(target.clone()),
            label,
        });
        let next = Page::from_issues(&ALL, &links, Completeness::Complete, 419).unwrap();
        p.refresh_from(&next);
        assert_ne!(old, p.selected);
        assert_eq!(p.opened, Some(p.selected));
        assert_eq!(p.links_for(419)[1].0, p.selected);
        let removed = Page::from_issues(&ALL, &links[..1], Completeness::Complete, 419).unwrap();
        p.refresh_from(&removed);
        assert_eq!((p.selected, p.opened), (400, None));
    }

    #[test]
    fn deep_formal_tree_is_iterative() {
        let issues: Vec<_> = (1..=20000).map(|id| custom(id, id - 1)).collect();
        let p = Page::from_issues(&issues, &[], Completeness::Complete, 20000).unwrap();
        let rows = p.rows();
        assert_eq!(rows.len(), 20000);
        assert_eq!(rows.last().unwrap().depth, 19999);
    }
    #[test]
    fn invalid_input_refuses_ambiguous_handles_or_identities() {
        let a = custom(1, 0);
        assert!(
            Page::from_issues(&[a.clone(), a.clone()], &[], Completeness::Complete, 1).is_err()
        );
        assert!(
            Page::from_issues(
                &[a.clone(), Issue { id: 2, ..a.clone() }],
                &[],
                Completeness::Complete,
                1
            )
            .is_err()
        );
        assert!(
            Page::from_issues(
                &[Issue { id: 0, ..a.clone() }],
                &[],
                Completeness::Complete,
                0
            )
            .is_err()
        );
        assert!(
            Page::from_issues(std::slice::from_ref(&a), &[], Completeness::Complete, 9).is_err()
        );
        assert!(
            Page::from_issues(
                std::slice::from_ref(&a),
                &[Link {
                    from: 9,
                    target: Ok(a.identity.clone()),
                    label: "Bad"
                }],
                Completeness::Complete,
                1
            )
            .is_err()
        );
        let last = Issue {
            id: usize::MAX,
            ..a.clone()
        };
        assert!(
            Page::from_issues(
                &[last],
                &[Link {
                    from: usize::MAX,
                    target: Ok(Identity {
                        native_id: "absent".into(),
                        ..a.identity.clone()
                    }),
                    label: "Bad"
                }],
                Completeness::Complete,
                usize::MAX
            )
            .is_err()
        );
    }
}

#[cfg(test)]
mod task_tests {
    use super::*;

    #[test]
    fn reveal_only_the_requested_occurrence_and_path() {
        let mut issues = ALL.to_vec();
        let mut duplicate = issues.iter().find(|i| i.id == 423).unwrap().clone();
        duplicate.id = 1001;
        duplicate.parent = 410;
        issues.push(duplicate);
        let mut page = Page::from_issues(&issues, &[], Completeness::Complete, 419).unwrap();
        page.view.folded.extend([402, 410, 419]);
        page.search("nothing".into());
        assert_eq!(page.tasks(), [400, 402, 419, 423, 421, 410, 431, 1001]);
        assert_eq!(page.ancestors(423).unwrap(), [400, 402, 419]);
        assert_eq!(page.ancestors(1001).unwrap(), [400, 410]);
        for id in [514, 417, 9876] {
            assert!(!page.reveal_task(id));
        }
        assert_eq!(page.query, "nothing");
        assert!(page.reveal_task(1001));
        assert_eq!(page.folded, BTreeSet::from([402, 419]));
        assert_eq!((page.selected, page.opened), (1001, Some(1001)));
        assert!(page.query.is_empty());
        assert!(page.rows().iter().any(|r| r.id == 1001));
        assert!(!page.rows().iter().any(|r| r.id == 423));
    }

    #[test]
    fn blocker_evidence_respects_direction_completion_and_coverage() {
        let mut page = Page::new(419);
        page.show_links(false);
        assert_eq!(page.blockers(419), "Blocked by #514");
        assert_eq!(page.blockers(514), "No known blockers");
        let mut issues = ALL.to_vec();
        let target = issues
            .iter()
            .find(|i| i.id == 514)
            .unwrap()
            .identity
            .clone();
        let links = [
            Link {
                from: 419,
                target: Ok(target),
                label: "Blocked by",
            },
            Link {
                from: 419,
                target: Err("inaccessible"),
                label: "Blocked by",
            },
        ];
        let load = |data: &[Issue], links: &[Link], coverage| {
            Page::from_issues(data, links, coverage, 419).unwrap()
        };
        let partial = Completeness::Partial { next_cursor: None };
        let incomplete = load(&issues, &links, partial);
        assert_eq!(incomplete.blockers(419), "Blocked by #514, maybe others");
        assert_eq!(incomplete.blockers(402), "Blockers unknown");
        let unreachable = load(&issues, &links, Completeness::Complete);
        assert_eq!(unreachable.blockers(419), "Blocked by #514, maybe others");
        issues.iter_mut().find(|i| i.id == 514).unwrap().done = None;
        assert_eq!(
            load(&issues, &links, partial).blockers(419),
            "Blockers unknown. Check “Blocked by” #514, maybe others"
        );
        issues.iter_mut().find(|i| i.id == 514).unwrap().done = Some(true);
        assert_eq!(
            load(&issues, &links, Completeness::Complete).blockers(419),
            "Blockers unknown"
        );
        assert_eq!(
            load(&issues, &links[..1], Completeness::Complete).blockers(419),
            "No known blockers"
        );
        issues.iter_mut().find(|i| i.id == 419).unwrap().done = None;
        let unknown = load(&issues, &links, partial);
        assert!(!unknown.tasks().contains(&419));
        assert!(unknown.tasks().contains(&423));
    }
    #[test]
    fn the_words_of_a_link_say_whether_it_blocks() {
        let words = |label, done| {
            let mut issues = ALL.to_vec();
            let target = issues.iter_mut().find(|i| i.id == 514).unwrap();
            target.done = done;
            let target = Ok(target.identity.clone());
            let link = Link { from: 419, target, label };
            Page::from_issues(&issues, &[link], Completeness::Complete, 419)
                .unwrap()
                .blockers(419)
        };
        for label in ["Blocked by", "← is blocked by", "→ Depends On ", "← depends on"] {
            assert_eq!(words(label, Some(false)), "Blocked by #514", "{label}");
            assert_eq!(words(label, Some(true)), "No known blockers", "{label}");
            let name = label.trim_matches(['←', '→', ' ']);
            let check = format!("Blockers unknown. Check “{name}” #514");
            assert_eq!(words(label, None), check);
        }
        for label in [
            "Blocks",
            "→ blocks",
            "← is depended on by",
            "← is dependend on by",
            "Related",
            "→ relates to",
            "← is related to",
            "→ duplicates",
            "← is duplicated by",
            "→ clones",
            "← is cloned by",
        ] {
            for done in [Some(false), Some(true), None] {
                assert_eq!(words(label, done), "No known blockers", "{label}");
            }
        }
        for (label, shown) in [
            ("← is caused by", "is caused by"),
            ("→ wird blockiert durch", "wird blockiert durch"),
            ("→ blocks release of", "blocks release of"),
            ("← related", "related"),
        ] {
            let check = format!("Blockers unknown. Check “{shown}” #514");
            assert_eq!(words(label, Some(false)), check);
            assert_eq!(words(label, Some(true)), "No known blockers", "{label}");
            assert_eq!(words(label, None), check);
        }
    }
    #[cfg(feature = "pilot")]
    #[test]
    fn a_blocker_that_was_not_read_again_is_only_worth_a_check() {
        let mut issues = ALL.to_vec();
        for issue in &mut issues {
            if [417, 423].contains(&issue.id) {
                issue.done = Some(false);
            }
        }
        let blocker = |id| Link {
            from: 419,
            target: Ok(issues.iter().find(|i| i.id == id).unwrap().identity.clone()),
            label: "← is blocked by",
        };
        let read = |links: &[Link], unread: &[Id]| {
            Page::from_issues(&issues, &[], Completeness::Complete, 419)
                .unwrap()
                .with_live_links(links, vec![], !unread.is_empty())
                .unwrap()
                .with_unread_links(unread.iter().copied().collect())
        };
        let before = read(&[blocker(417), blocker(423)], &[]);
        assert_eq!(before.blockers(419), "Blocked by #417, #423");
        let mut page = before;
        for _ in 0..2 {
            page = read(&[blocker(423)], &[419]).keeping_unread_links(&page).unwrap();
            assert_eq!(
                page.blockers(419),
                "Blocked by #423, maybe others. Check “is blocked by” #417"
            );
        }
        page = read(&[blocker(417)], &[]).keeping_unread_links(&page).unwrap();
        assert_eq!(page.blockers(419), "Blocked by #417");
    }
}
