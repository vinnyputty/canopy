use super::*;
use std::collections::{BTreeSet, HashSet};

/// What the person asked the window around the tree for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ask {
    /// Pins the root on screen, or unpins it.
    Pin,
    /// The menu of pinned, recent and closed roots.
    Roots,
    /// Opens the tab closed last.
    Reopen,
}
impl EventEmitter<Ask> for Desk {}

pub(crate) const MOST_CLOSED: usize = 20;
pub(crate) const MOST_RECENT: usize = 20;

/// Puts `root` in front of the roots shown before it.
pub(crate) fn visit(recent: &mut Vec<String>, root: String) {
    recent.retain(|known| !known.eq_ignore_ascii_case(&root));
    recent.insert(0, root);
    recent.truncate(MOST_RECENT);
}

#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct Occurrence {
    key: String,
    /// The provider's own ID, which the issue keeps when its key changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    parent: String,
    relation: Option<String>,
}

impl Occurrence {
    /// The row `place` leads to, whether or not `page` has it.
    fn at((place, key): (Place, String), page: &Page) -> Self {
        let (id, link) = match place {
            Place::Issue(_, issue) => (Some(issue.native_id), None),
            Place::Named {
                native_id, link, ..
            } => (native_id, link),
            Place::Link {
                source,
                label,
                target,
            } => (
                target.ok().map(|issue| issue.native_id),
                Some((page.issue(source).key, label.to_owned())),
            ),
        };
        let (parent, relation) = link.unzip();
        Self {
            key,
            id,
            parent: parent.unwrap_or_default(),
            relation,
        }
    }
    fn place(self) -> (Place, String) {
        let place = Place::Named {
            key: self.key.clone(),
            native_id: self.id,
            link: self.relation.map(|label| (self.parent, label)),
        };
        (place, self.key)
    }
    /// An issue has one row of its own, wherever it moves. A linked row belongs to its parent.
    fn is_same(&self, other: &Self) -> bool {
        let same = match (&self.id, &other.id) {
            (Some(id), Some(other)) => id == other,
            _ => self.key == other.key,
        };
        same && self.relation == other.relation
            && (self.relation.is_none() || self.parent == other.parent)
    }
}

/// A place in Electron's outline. Only the tree can tell which rows it means.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ElectronPlace {
    /// Issues whose children were shown. Those of all others were not.
    pub(crate) expanded: Vec<String>,
    /// How many rows were above the top of the window.
    pub(crate) rows: f32,
}

impl ElectronPlace {
    /// The issues to fold, given the one that has to stay in sight.
    fn folded(&self, page: &Page, selected: Option<Id>) -> BTreeSet<Id> {
        let expanded: HashSet<_> = self.expanded.iter().map(|key| key.to_lowercase()).collect();
        let above = selected.and_then(|id| page.ancestors(id)).unwrap_or_default();
        let whole = page.whole();
        let rows = whole.rows();
        let own = rows.iter().filter(|row| row.relation.is_none());
        let parents: BTreeSet<_> = own.map(|row| row.parent).collect();
        rows.iter()
            .filter(|row| row.relation.is_none() && parents.contains(&row.id))
            .map(|row| row.id)
            .filter(|id| !expanded.contains(&page.issue(*id).key.to_lowercase()))
            .filter(|id| !above.contains(id))
            .collect()
    }
    /// The row at the top. Electron's outline has no rows for linked issues.
    fn top(&self, page: &Page) -> Option<Id> {
        let rows = page.rows();
        let own: Vec<_> = rows.iter().filter(|row| row.relation.is_none()).collect();
        let at = (self.rows as usize).min(own.len().checked_sub(1)?);
        Some(own[at].id)
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Position {
    pub(crate) root: String,
    pub(crate) query: String,
    selected: Option<Occurrence>,
    opened: Option<Occurrence>,
    folded: Vec<Occurrence>,
    top: Option<Occurrence>,
    offset: f32,
    pan: [f32; 2],
    body: [f32; 2],
    graph: bool,
    links: bool,
    task: Option<String>,
    #[serde(default)]
    pub(crate) arrangement: Arrangement,
    /// The row shown whatever hides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    revealed: Option<Occurrence>,
    /// Where the person was in Electron, until the tree is shown for the first time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    electron: Option<ElectronPlace>,
}

fn occurrences(page: &Page) -> Vec<(Id, Occurrence)> {
    page.whole()
        .rows()
        .into_iter()
        .map(|row| {
            let issue = page.issue(row.id);
            (
                row.id,
                Occurrence {
                    key: issue.key,
                    id: Some(issue.identity.native_id),
                    parent: page.issue(row.parent).key.clone(),
                    relation: row.relation.map(str::to_owned),
                },
            )
        })
        .collect()
}

impl Position {
    pub(crate) fn filtered(root: String, query: String) -> Self {
        Self {
            root,
            query,
            selected: None,
            opened: None,
            folded: Vec::new(),
            top: None,
            offset: 0.,
            pan: [0.; 2],
            body: [0.; 2],
            graph: false,
            links: true,
            task: None,
            arrangement: Arrangement::default(),
            revealed: None,
            electron: None,
        }
    }
    pub(crate) fn from_electron(self, selected: Option<String>, place: Option<ElectronPlace>) -> Self {
        Self {
            selected: selected.map(|key| Occurrence {
                key,
                id: None,
                parent: String::new(),
                relation: None,
            }),
            electron: place,
            ..self
        }
    }
    pub(crate) fn arranged(self, arrangement: Arrangement) -> Self {
        Self {
            arrangement,
            ..self
        }
    }
    pub(crate) fn task(root: String, key: String) -> Self {
        Self {
            task: Some(key),
            ..Self::filtered(root, String::new())
        }
    }
    /// The place the person `left` this root in. A task is shown there, in the outline.
    pub(crate) fn after(self, left: Option<Self>) -> Self {
        match left {
            Some(left) if self.task.is_some() => Self {
                task: self.task,
                graph: false,
                offset: 0.,
                body: [0.; 2],
                ..left
            },
            _ => self,
        }
    }
    /// Whether `page` contains the issue this position leads to.
    pub(crate) fn fits(&self, page: &Page) -> bool {
        self.task
            .as_ref()
            .is_none_or(|key| Goal::Issue(key.clone()).is_in(page))
    }
    fn capture(snapshot: &Snapshot) -> Self {
        let page = &snapshot.page;
        let identities = occurrences(page);
        let get = |id| {
            identities
                .iter()
                .find(|(n, _)| *n == id)
                .map(|(_, identity)| identity.clone())
        };
        Self {
            root: page.issue(page.root).key.clone(),
            query: page.query.clone(),
            selected: page.wanted_place().and_then(|wanted| {
                if page.lost().is_none() {
                    return get(page.selected);
                }
                // Resume must not take the row that stands in for the one that is hidden or gone.
                Some(Occurrence::at(wanted, page))
            }),
            opened: page.opened.and_then(get),
            folded: page.folded.iter().filter_map(|id| get(*id)).collect(),
            top: page
                .rows()
                .get(snapshot.top.item_ix)
                .and_then(|r| get(r.id)),
            offset: snapshot.top.offset_in_item.into(),
            pan: [snapshot.pan.x.into(), snapshot.pan.y.into()],
            body: [snapshot.body.x.into(), snapshot.body.y.into()],
            graph: snapshot.graph,
            links: page.links,
            task: None,
            arrangement: page.arrangement.clone(),
            revealed: page.revealed.and_then(get).or_else(|| {
                let away = page.away.clone()?;
                Some(Occurrence::at(away, page))
            }),
            electron: None,
        }
    }
    pub(super) fn apply(self, mut page: Page) -> Snapshot {
        let identities = occurrences(&page);
        let resolve = |occurrence: &Occurrence| {
            identities
                .iter()
                .find(|(_, i)| i.is_same(occurrence))
                .map(|(id, _)| *id)
        };
        let selected = self.selected.as_ref().and_then(resolve);
        let gone = self.selected.clone().filter(|_| selected.is_none()).map(Occurrence::place);
        let revealed = self.revealed.as_ref().and_then(resolve);
        let folded = match &self.electron {
            Some(place) => place.folded(&page, selected),
            None => self.folded.iter().filter_map(resolve).collect(),
        };
        let view = crate::model::View {
            selected: selected.unwrap_or(page.root),
            folded,
            query: self.query,
            links: self.links,
            arrangement: self.arrangement,
            revealed,
            away: self.revealed.filter(|_| revealed.is_none()).map(Occurrence::place),
        };
        page.restore(view, self.opened.as_ref().and_then(resolve), gone);
        let task_requested = self.task.is_some();
        if let Some(key) = self.task {
            if let Some((id, _)) = identities
                .iter()
                .find(|(_, i)| i.key == key && i.relation.is_none())
            {
                page.show(*id);
            }
        }
        let top_id = if task_requested {
            Some(page.selected)
        } else if let Some(place) = &self.electron {
            place.top(&page)
        } else {
            self.top.as_ref().and_then(resolve)
        };
        let item_ix = page
            .rows()
            .iter()
            .position(|r| Some(r.id) == top_id)
            .unwrap_or(0);
        Snapshot {
            page,
            top: ListOffset {
                item_ix,
                offset_in_item: px(self.offset),
            },
            pan: point(px(self.pan[0]), px(self.pan[1])),
            body: point(px(self.body[0]), px(self.body[1])),
            graph: self.graph,
        }
    }
}

/// Every tab as it is now. Working out its positions takes a while in a large tree, so that can
/// happen away from the window.
pub(crate) struct Sights {
    tabs: Vec<Snapshot>,
    pub(crate) active: usize,
}

impl Sights {
    pub(crate) fn positions(&self) -> Vec<Position> {
        self.tabs.iter().map(Position::capture).collect()
    }
}

/// What is saved soon after it changes. Scrolling and moving through the issues are not part of it.
#[derive(Clone, PartialEq)]
pub(crate) struct Mark {
    root: Id,
    graph: bool,
    query: String,
    folded: std::collections::BTreeSet<Id>,
    arrangement: Arrangement,
}

/// What to show in a tree that is opened from outside the window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Goal {
    Issue(String),
    View(String, Arrangement),
}

impl Goal {
    pub(crate) fn is_in(&self, page: &Page) -> bool {
        self.find(page).is_some()
    }
    fn find(&self, page: &Page) -> Option<Id> {
        let Self::Issue(key) = self else {
            return Some(page.root);
        };
        occurrences(page)
            .into_iter()
            .find(|(_, found)| found.relation.is_none() && found.key.eq_ignore_ascii_case(key))
            .map(|(id, _)| id)
    }
    /// Keeps the tab's search, filters and Hide done. The issue shows even if they hide it.
    fn apply(&self, page: &mut Page) -> bool {
        let Some(id) = self.find(page) else {
            return false;
        };
        if let Self::View(query, arrangement) = self {
            page.arrange(|a| a.clone_from(arrangement));
            page.search(query.clone());
            return true;
        }
        page.bring_up(id)
    }
}

impl Desk {
    pub(super) fn remember_closed(&mut self, tab: &Snapshot) {
        let tab = Position::capture(tab);
        self.closed
            .retain(|closed| !closed.root.eq_ignore_ascii_case(&tab.root));
        self.closed.insert(0, tab);
        self.closed.truncate(MOST_CLOSED);
    }
    /// The place a closed tab was left in.
    fn left(&self, root: &str) -> Option<Position> {
        let mut closed = self.closed.iter();
        closed.find(|tab| tab.root.eq_ignore_ascii_case(root)).cloned()
    }
    /// Opens a root that has no tab, the way its tab was if it had one.
    pub(crate) fn reopen(
        &mut self,
        root: &str,
        page: Page,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let left = self.left(root);
        self.closed.retain(|closed| !closed.root.eq_ignore_ascii_case(root));
        let position = left.unwrap_or_else(|| Position::filtered(root.into(), String::new()));
        let view = position.apply(page);
        self.cancel_follow();
        self.tasks = None;
        self.help = false;
        self.menu = None;
        self.open_link(view.page.selected, view, w, cx);
    }
    #[cfg(test)]
    pub(crate) fn rearrange(&mut self, arrangement: Arrangement, cx: &mut Context<Self>) {
        self.arrange(|a| *a = arrangement, cx);
    }
    #[cfg(test)]
    pub(crate) fn place(&self) -> (String, String) {
        let key = |id| self.page.issue(id).key;
        (key(self.page.root), key(self.page.selected))
    }
    /// Shows the tab of an open root as it was left.
    pub(crate) fn switch_to(&mut self, root: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.tree(root).map(|page| page.root) {
            self.tasks = None;
            self.help = false;
            self.do_it(DeskAction::Tab(id), w, cx);
        }
    }
    pub(crate) fn has_root(&self, root: &str) -> bool {
        self.tree(root).is_some()
    }
    /// Shows `goal` in the tab of `root`, or in a new tab with the `loaded` tree at the place it was
    /// left. Changes nothing and returns false when the tree does not contain it.
    pub(crate) fn show(
        &mut self,
        root: &str,
        goal: &Goal,
        loaded: Option<Page>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let saved = self
            .tabs
            .iter()
            .filter_map(|id| self.saved.get(id).cloned());
        let open = std::iter::once(self.snapshot())
            .chain(saved)
            .find(|tab| tab.page.issue(tab.page.root).key.eq_ignore_ascii_case(root));
        let added = loaded
            .filter(|page| !self.tabs.contains(&page.root))
            .map(|page| match self.left(root) {
                Some(left) => left.apply(page),
                None => Snapshot {
                    page,
                    top: ListOffset::default(),
                    pan: Point::default(),
                    body: Point::default(),
                    graph: self.graph,
                },
            });
        let Some(mut view) = open.or(added) else {
            return false;
        };
        if !goal.apply(&mut view.page) {
            return false;
        }
        let selected = view.page.selected;
        view.top = ListOffset {
            item_ix: view
                .page
                .rows()
                .iter()
                .position(|row| row.id == selected)
                .unwrap_or(0),
            offset_in_item: px(0.),
        };
        self.closed.retain(|closed| !closed.root.eq_ignore_ascii_case(root));
        self.cancel_follow();
        self.tasks = None;
        self.help = false;
        self.open_link(selected, view, w, cx);
        true
    }
    pub(crate) fn capture(&self) -> (Vec<Position>, usize) {
        let sights = self.sights();
        (sights.positions(), sights.active)
    }
    pub(crate) fn sights(&self) -> Sights {
        let active = self.tabs.iter().position(|id| *id == self.page.root);
        let tab = |id: &Id| match *id == self.page.root {
            true => Some(self.snapshot()),
            false => self.saved.get(id).cloned(),
        };
        Sights {
            tabs: self.tabs.iter().filter_map(tab).collect(),
            active: active.unwrap_or(0),
        }
    }
    pub(crate) fn mark(&self) -> Mark {
        Mark {
            root: self.page.root,
            graph: self.graph,
            query: self.page.query.clone(),
            folded: self.page.folded.clone(),
            arrangement: self.page.arrangement.clone(),
        }
    }
    pub(crate) fn restore(
        &mut self,
        tabs: Vec<(Page, Option<Position>)>,
        active: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if tabs.is_empty() {
            return;
        }
        let snapshots: Vec<_> = tabs
            .into_iter()
            .map(|(page, position)| {
                position
                    .unwrap_or_else(|| {
                        Position::filtered(page.issue(page.root).key.clone(), String::new())
                    })
                    .apply(page)
            })
            .collect();
        let current = snapshots[active.min(snapshots.len() - 1)].clone();
        self.tabs = snapshots.iter().map(|s| s.page.root).collect();
        self.saved = snapshots.into_iter().map(|s| (s.page.root, s)).collect();
        self.history.clear();
        self.forward.clear();
        self.page = current.page;
        self.graph = current.graph;
        self.pan.set_offset(current.pan);
        self.scroll_body(current.body);
        self.input
            .update(cx, |s, cx| s.set_value(self.page.query.clone(), w, cx));
        self.refresh(Some(current.top));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Desk, ElectronPlace, Id, Occurrence, Page, Position, base, px, size, visit};
    use gpui_kit::{AppContext, TestAppContext};

    #[test]
    fn an_issue_is_found_by_its_id_or_else_by_its_key() {
        let issue = |key: &str, id: Option<&str>, parent: &str, relation: Option<&str>| Occurrence {
            key: key.into(),
            id: id.map(str::to_owned),
            parent: parent.into(),
            relation: relation.map(str::to_owned),
        };
        let now = issue("T-2", Some("2"), "T-1", None);
        assert!(now.is_same(&issue("T-2", None, "T-9", None)));
        assert!(now.is_same(&issue("OLD-2", Some("2"), "T-9", None)));
        assert!(!now.is_same(&issue("T-2", Some("3"), "T-1", None)));
        assert!(!now.is_same(&issue("T-2", Some("2"), "T-1", Some("blocks"))));
        let link = issue("T-2", Some("2"), "T-1", Some("blocks"));
        assert!(!link.is_same(&issue("T-2", Some("2"), "T-9", Some("blocks"))));
        // Files from before the ID was stored can still be read.
        let old = r#"{"key":"T-2","parent":"T-9","relation":null}"#;
        assert!(now.is_same(&serde_json::from_str(old).unwrap()));
    }

    #[gpui_kit::test]
    fn position_roundtrip(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let view = cx.new(|cx| {
                let mut desk = Desk::new(w, cx);
                desk.page.fold(402);
                desk.page.opened = Some(desk.page.selected);
                desk.graph = true;
                let (positions, active) = desk.capture();
                let encoded = serde_json::to_string(&positions).unwrap();
                let positions: Vec<Position> = serde_json::from_str(&encoded).unwrap();
                let expected = desk.page.clone();
                desk.restore(
                    vec![(Page::new(419), Some(positions[0].clone()))],
                    active,
                    w,
                    cx,
                );
                assert_eq!(desk.page.selected, expected.selected);
                assert_eq!(desk.page.opened, expected.opened);
                assert_eq!(desk.page.folded, expected.folded);
                assert!(desk.graph);
                desk.restore(Vec::new(), 99, w, cx);
                assert_eq!(desk.page.root, expected.root);
                let page = Page::new(419).whole();
                let target = page.rows().last().unwrap().id;
                let key = page.issue(target).key.clone();
                let root = page.issue(page.root).key.clone();
                desk.restore(vec![(page, Some(Position::task(root, key)))], 99, w, cx);
                assert_eq!(desk.page.selected, target);
                assert_eq!(desk.page.opened, Some(target));
                assert!(desk.rows.iter().any(|r| r.id == target));
                let restored = desk.snapshot();
                assert_eq!(desk.rows[restored.top.item_ix].id, target);
                desk
            });
            base::Root::new(view, w, cx)
        });
    }

    #[gpui_kit::test]
    fn a_place_from_electron_is_found_in_the_tree(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let view = cx.new(|cx| {
                let mut desk = Desk::new(w, cx);
                let whole = Page::new(419).whole();
                let key = |id: Id| whole.issue(id).key;
                let root = key(whole.root);
                let deep = |id: Id| whole.ancestors(id).map_or(0, |above| above.len());
                let rows = whole.rows();
                let own = || rows.iter().filter(|row| row.relation.is_none());
                let deepest = own().max_by_key(|row| deep(row.id)).unwrap().id;
                assert!(deep(deepest) > 1);
                let mut show = |selected: Option<Id>, expanded: Vec<String>, rows| {
                    let place = ElectronPlace { expanded, rows };
                    let position = Position::filtered(root.clone(), String::new())
                        .from_electron(selected.map(key), Some(place));
                    let text = serde_json::to_string(&position).unwrap();
                    assert!(position == serde_json::from_str(&text).unwrap());
                    desk.restore(vec![(Page::new(419), Some(position))], 0, w, cx);
                    let shown: Vec<_> = desk.page.rows();
                    let shown = shown.iter().filter(|row| row.relation.is_none());
                    let shown: Vec<_> = shown.map(|row| row.id).collect();
                    let top = desk.rows[desk.snapshot().top.item_ix].id;
                    let captured = desk.capture().0.remove(0);
                    assert_eq!(captured.electron, None, "the place is native from now on");
                    (shown, top, desk.page.selected)
                };

                let first: Vec<_> = own().filter(|row| deep(row.id) <= 1).map(|row| row.id).collect();
                let (shown, top, selected) = show(None, vec![root.to_uppercase()], 1.5);
                assert_eq!(shown, first, "only the root is unfolded");
                assert_eq!((top, selected), (first[1], whole.root));

                // The selected issue stays in sight, whatever was folded around it.
                let (shown, _, selected) = show(Some(deepest), vec![], 0.);
                assert_eq!(selected, deepest);
                assert!(shown.contains(&deepest) && shown.len() < own().count());

                let all: Vec<_> = own().map(|row| row.id).collect();
                let (shown, top, _) = show(None, all.iter().map(|id| key(*id)).collect(), 1e6);
                assert_eq!(shown, all);
                assert_eq!(top, *all.last().unwrap(), "the tree is shorter than it was");
                desk
            });
            base::Root::new(view, w, cx)
        });
    }

    #[test]
    fn recent_roots_are_kept_once_and_only_the_newest() {
        let mut recent = vec![];
        for n in 0..25 {
            visit(&mut recent, format!("TEAM-{n}"));
        }
        visit(&mut recent, "team-20".into());
        assert_eq!(recent.len(), 20);
        assert_eq!(recent[..3], ["team-20", "TEAM-24", "TEAM-23"]);
        assert_eq!(recent[19], "TEAM-5");
        assert!(!recent.contains(&"TEAM-20".into()));
    }

    #[gpui_kit::test]
    fn closed_tabs_are_kept_once_and_only_the_newest(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let view = cx.new(|cx| {
                let mut desk = Desk::new(w, cx);
                let mut tab = desk.snapshot();
                desk.remember_closed(&tab);
                tab.page.search("later".into());
                desk.remember_closed(&tab);
                assert_eq!(desk.closed.len(), 1);
                assert_eq!(desk.closed[0].query, "later");
                let others = (0..25).map(|n| Position::filtered(format!("x#{n}"), String::new()));
                desk.closed = others.collect();
                desk.remember_closed(&tab);
                assert_eq!(desk.closed.len(), 20);
                assert_eq!(desk.closed[0].query, "later");
                desk
            });
            base::Root::new(view, w, cx)
        });
    }
}
