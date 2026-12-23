use super::*;

#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct Occurrence {
    key: String,
    parent: String,
    relation: Option<String>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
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
}

fn occurrences(page: &Page) -> Vec<(Id, Occurrence)> {
    let mut all = page.clone();
    all.query.clear();
    all.folded.clear();
    all.rows()
        .into_iter()
        .map(|row| {
            (
                row.id,
                Occurrence {
                    key: page.issue(row.id).key.clone(),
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
        }
    }
    pub(crate) fn task(root: String, key: String) -> Self {
        Self {
            task: Some(key),
            ..Self::filtered(root, String::new())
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
            selected: get(page.selected),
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
        }
    }
    pub(super) fn apply(self, mut page: Page) -> Snapshot {
        page.links = self.links;
        let identities = occurrences(&page);
        let resolve = |identity: &Occurrence| {
            identities
                .iter()
                .find(|(_, i)| i == identity)
                .map(|(id, _)| *id)
        };
        page.folded = self.folded.iter().filter_map(resolve).collect();
        page.selected = self
            .selected
            .as_ref()
            .and_then(resolve)
            .unwrap_or(page.root);
        page.opened = self.opened.as_ref().and_then(resolve);
        page.query = self.query;
        let task_requested = self.task.is_some();
        if let Some(key) = self.task {
            if let Some((id, _)) = identities
                .iter()
                .find(|(_, i)| i.key == key && i.relation.is_none())
            {
                page.reveal(*id);
            }
        }
        let visible = page.rows().iter().any(|r| r.id == page.selected);
        if let Some(was) = self.selected.as_ref().filter(|_| !task_requested) {
            let exists = resolve(was).is_some();
            if !exists || !visible {
                page.lost = Some(crate::model::lost(&was.key, exists));
            }
        }
        if !visible {
            page.selected = page.rows().first().map_or(page.root, |r| r.id);
        }
        let top_id = if task_requested {
            Some(page.selected)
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

/// What to show in a tree that is opened from outside the window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Goal {
    Issue(String),
    Search(String),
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
    /// Keeps the tab's search unless it hides the issue.
    fn apply(&self, page: &mut Page) -> bool {
        let Some(id) = self.find(page) else {
            return false;
        };
        if let Self::Search(query) = self {
            page.search(query.clone());
            return true;
        }
        for parent in page.ancestors(id).unwrap_or_default() {
            page.folded.remove(&parent);
        }
        if !page.rows().iter().any(|row| row.id == id) {
            page.query.clear();
        }
        page.choose(id);
        true
    }
}

impl Desk {
    #[cfg(test)]
    pub(crate) fn place(&self) -> (String, String) {
        let key = |id| self.page.issue(id).key;
        (key(self.page.root), key(self.page.selected))
    }
    pub(crate) fn has_root(&self, root: &str) -> bool {
        self.tree(root).is_some()
    }
    /// Shows `goal` in the tab of `root`, or in a new tab with the `loaded` tree. Changes nothing
    /// and returns false when the tree does not contain it.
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
            .map(|page| Snapshot {
                page,
                top: ListOffset::default(),
                pan: Point::default(),
                body: Point::default(),
                graph: self.graph,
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
        self.cancel_follow();
        self.tasks = None;
        self.help = false;
        self.open_link(selected, view, w, cx);
        true
    }
    pub(crate) fn capture(&self) -> (Vec<Position>, usize) {
        let active = self
            .tabs
            .iter()
            .position(|id| *id == self.page.root)
            .unwrap_or(0);
        let tabs = self
            .tabs
            .iter()
            .filter_map(|id| {
                if *id == self.page.root {
                    Some(Position::capture(&self.snapshot()))
                } else {
                    self.saved.get(id).map(Position::capture)
                }
            })
            .collect();
        (tabs, active)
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
    use super::{Desk, Page, Position, base, px, size};
    use gpui_kit::{AppContext, TestAppContext};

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
                let mut page = Page::new(419);
                page.folded.clear();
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
}
