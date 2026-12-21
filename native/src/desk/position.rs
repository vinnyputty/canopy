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
    fn apply(self, mut page: Page) -> Snapshot {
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
        if !page.rows().iter().any(|r| r.id == page.selected) {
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

impl Desk {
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
        self.body_scroll.set_offset(current.body);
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
