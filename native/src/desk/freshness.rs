//! Shows how current a live tree is, and takes in newer data without moving the reader.

use super::{position::Position, *};
use crate::saved_trees::Turn;

/// The person asked for the tree on screen to be read again.
pub(crate) struct RefreshAsked;
impl EventEmitter<RefreshAsked> for Desk {}

/// Following a link opened the tree of another root.
pub(crate) struct Followed {
    pub(crate) page: Page,
    pub(crate) turn: Turn,
}
impl EventEmitter<Followed> for Desk {}

pub(crate) const UNCHANGED: &str = "Up to date. Nothing changed.";
pub(crate) const CHANGED: &str = "Updated with changes.";
pub(crate) const FAILED: &str = "Refresh failed.";

/// Whether `message` says that a refresh went as it should.
pub(super) fn is_news(message: &str) -> bool {
    [CHANGED, UNCHANGED].contains(&message)
}

/// What the window knows about one open root.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Freshness {
    /// Changes every minute, so a screen reader finds it but never announces it.
    pub(crate) age: String,
    pub(crate) problem: Option<&'static str>,
    /// When the next read is allowed. This also changes every minute.
    pub(crate) next: Option<String>,
    pub(crate) old: bool,
    pub(crate) failed: bool,
}

/// Where the row that was at `top` is after `page` took in `fresh`.
fn keep_place(page: &mut Page, fresh: &Page, top: ListOffset) -> ListOffset {
    match page.refresh_keeping(fresh, top.item_ix) {
        Some((item_ix, true)) => ListOffset { item_ix, ..top },
        Some((item_ix, false)) => ListOffset {
            item_ix,
            offset_in_item: px(0.),
        },
        None => ListOffset::default(),
    }
}

/// Where the tab of `root` belongs among `tabs`, given the order they were saved in.
pub(crate) fn slot(order: &[String], tabs: &[String], root: &str) -> usize {
    let rank = |root: &str| order.iter().position(|o| o.eq_ignore_ascii_case(root));
    rank(root)
        .and_then(|own| tabs.iter().position(|tab| rank(tab) > Some(own)))
        .unwrap_or(tabs.len())
}

impl Desk {
    /// From here on the window decides when this tree is read.
    pub(crate) fn refresh_from_window(&mut self) {
        self.trial.refreshed_by_window = true;
    }
    fn root_page(&self, id: Id) -> Option<&Page> {
        if id == self.page.root {
            Some(&self.page)
        } else {
            self.saved.get(&id).map(|tab| &tab.page)
        }
    }
    pub(crate) fn roots(&self) -> Vec<String> {
        let pages = self.tabs.iter().filter_map(|id| self.root_page(*id));
        pages.map(|page| page.root_key().to_owned()).collect()
    }
    pub(crate) fn active_root(&self) -> &str {
        self.page.root_key()
    }
    pub(crate) fn tree(&self, root: &str) -> Option<&Page> {
        self.tabs
            .iter()
            .filter_map(|id| self.root_page(*id))
            .find(|page| page.root_key().eq_ignore_ascii_case(root))
    }

    pub(crate) fn show_freshness(
        &mut self,
        roots: impl IntoIterator<Item = (String, Freshness)>,
        cx: &mut Context<Self>,
    ) {
        let freshness: HashMap<_, _> = roots
            .into_iter()
            .filter_map(|(root, freshness)| Some((self.tree(&root)?.root, freshness)))
            .collect();
        if self.trial.freshness != freshness {
            self.trial.freshness = freshness;
            cx.notify();
        }
    }

    /// Says how a refresh of `root` that the person asked for went, if they are still looking at it.
    pub(crate) fn announce(&mut self, root: &str, message: &'static str, cx: &mut Context<Self>) {
        if !self.active_root().eq_ignore_ascii_case(root)
            || (is_news(message) && self.page.lost().is_some())
        {
            return;
        }
        (self.notice, self.trial.announced) = (Some(message), Some(message));
        cx.notify();
    }

    /// Takes back what was announced about `root` after another read of it, except
    /// what is still true.
    pub(crate) fn retract(&mut self, root: &str, still_true: &[&str], cx: &mut Context<Self>) {
        if self.active_root().eq_ignore_ascii_case(root)
            && self.notice == self.trial.announced
            && self.notice.is_some_and(|said| !still_true.contains(&said))
        {
            self.notice = None;
            cx.notify();
        }
    }

    /// Replaces the data of every view of this root. Selection, folds, search, scroll, focus, open
    /// details and history stay as they are.
    pub(crate) fn receive(&mut self, fresh: &Page, cx: &mut Context<Self>) {
        for view in self
            .history
            .iter_mut()
            .chain(&mut self.forward)
            .chain(self.saved.values_mut())
            .filter(|view| view.page.root == fresh.root)
        {
            let opened = view.page.opened.is_some();
            view.top = keep_place(&mut view.page, fresh, view.top);
            if opened && view.page.opened.is_none() {
                view.body = Point::default();
            }
        }
        if self.page.root == fresh.root {
            if let Some(tasks) = &mut self.tasks {
                tasks.reload(&self.page, fresh);
            }
            let opened = self.page.opened.is_some();
            let selected = self.page.selected;
            let before = self.graph.then(|| graph_rows(&self.rows).0);
            let top = keep_place(&mut self.page, fresh, self.list.logical_scroll_top());
            if opened && self.page.opened.is_none() {
                self.scroll_body(Point::default());
            } else if let Some(offset) = self.body_waits {
                self.scroll_body(offset);
            }
            self.refresh(Some(top));
            if let Some(before) = before {
                let after = graph_rows(&self.rows).0;
                if let (Some(old), Some(new)) = (before.get(&selected), after.get(&selected)) {
                    let mut pan = self.pan.offset();
                    pan.y = (pan.y + px((old - new) * self.look.scale())).min(px(0.));
                    self.pan.set_offset(pan);
                }
            }
        }
        cx.notify();
    }

    /// Adds the tab of a root that could not be shown until now. The tab on screen stays.
    pub(crate) fn add_tab(
        &mut self,
        page: Page,
        position: Position,
        order: &[String],
        cx: &mut Context<Self>,
    ) {
        if self.tabs.contains(&page.root) {
            return;
        }
        let ix = slot(order, &self.roots(), &position.root);
        self.tabs.insert(ix, page.root);
        self.saved.insert(page.root, position.apply(page));
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn go_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.do_it(DeskAction::Back, w, cx);
    }
    #[cfg(test)]
    pub(crate) fn body_offset(&self) -> f32 {
        self.body_scroll.offset().y.into()
    }

    pub(super) fn freshness_strip(&self) -> Option<Stateful<Div>> {
        let freshness = self.trial.freshness.get(&self.page.root)?;
        let problem = freshness.problem?;
        let l = self.look;
        Some(
            bar()
                .id("freshness-problem")
                .flex_none()
                .flex_wrap()
                .gap_y(u(0.))
                .px(u(14.))
                .py(u(5.))
                .border_t_1()
                .border_color(rgb(l.edge))
                .child(
                    text(problem, l.warning, 12.)
                        .id("tree-problem")
                        .role(Role::Status)
                        .aria_label(problem),
                )
                .children(freshness.next.clone().map(|next| {
                    text(next.clone(), l.soft, 12.)
                        .id("next-update")
                        .role(Role::Label)
                        .aria_label(next)
                })),
        )
    }

    pub(super) fn freshness_age(&self) -> Option<Stateful<Div>> {
        let age = self.trial.freshness.get(&self.page.root)?.age.clone();
        let l = self.look;
        Some(
            text(age.clone(), l.soft, 12.)
                .id("tree-age")
                .role(Role::Label)
                .aria_label(age)
                .flex_none(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Desk, Page, Point, Provider, Snapshot, slot};
    use crate::{live::jira_page, pilot::Session};
    use gpui_kit::{
        AppContext, Entity, ListOffset, TestAppContext, VisualTestContext, base::Root, point, px,
        size,
    };
    use serde_json::json;

    /// `T-1` with `count` children. `T-1000` and up come first.
    fn page(count: usize, more: usize) -> Page {
        let row = |n: usize| {
            json!({
                "id": n.to_string(), "key": format!("T-{n}"), "parent": (n > 1).then_some("T-1"),
                "title": "Harbor", "status": "Active", "done": false, "who": "Sam",
                "priority": null, "body": "Text",
            })
        };
        let first = std::iter::once(1).chain(1000..1000 + more);
        let rows = first.chain(2..2 + count).map(row).collect();
        jira_page(serde_json::from_value(rows).unwrap()).unwrap()
    }

    fn open(cx: &mut TestAppContext, page: Page) -> (Entity<Desk>, VisualTestContext) {
        cx.update(gpui_kit::init);
        let mut desk = None;
        let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
            let session = Session::new(|| panic!("the window decides when to read"));
            let view = cx.new(|cx| Desk::pilot(w, cx, (session, Provider::Jira, page)));
            view.update(cx, |desk, _| desk.refresh_from_window());
            desk = Some(view.clone());
            Root::new(view, w, cx)
        });
        (desk.unwrap(), VisualTestContext::from_window(window.into(), cx))
    }

    fn draw(v: &mut VisualTestContext) {
        v.run_until_parked();
        v.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }

    #[gpui_kit::test]
    fn the_same_rows_stay_in_view_everywhere(cx: &mut TestAppContext) {
        let (desk, mut v) = open(cx, page(100, 0));
        let key = |desk: &Desk, top: ListOffset| desk.page.issue(desk.page.rows()[top.item_ix].id).key;
        v.update(|_, cx| {
            desk.update(cx, |desk, cx| {
                desk.page.choose(60);
                let top = ListOffset {
                    item_ix: 50,
                    offset_in_item: px(7.),
                };
                desk.list.scroll_to(top);
                let old = Snapshot {
                    top,
                    ..desk.snapshot()
                };
                desk.history = vec![old.clone()];
                desk.forward = vec![old];
                let before = key(desk, top);
                desk.receive(&page(100, 3), cx);
                for top in [
                    desk.list.logical_scroll_top(),
                    desk.history[0].top,
                    desk.forward[0].top,
                ] {
                    assert_eq!((top.item_ix, top.offset_in_item), (53, px(7.)));
                    assert_eq!(key(desk, top), before);
                }
                assert_eq!(desk.page.selected, 60);
                assert_eq!(desk.history[0].page.rows().len(), 104);
                // The top row goes away, so the last one above it that is left takes its place.
                desk.page.opened = Some(60);
                desk.body_scroll.set_offset(point(px(0.), px(-40.)));
                desk.history = vec![desk.snapshot()];
                desk.receive(&page(20, 0), cx);
                let top = desk.list.logical_scroll_top();
                assert_eq!((top.item_ix, top.offset_in_item), (20, px(0.)));
                assert_eq!((desk.page.selected, desk.page.opened), (1, None));
                assert_eq!(desk.body_scroll.offset(), Point::default());
                assert_eq!(desk.history[0].body, Point::default());
                assert_eq!(desk.history[0].top.item_ix, 20);
            })
        });
        draw(&mut v);
    }

    #[gpui_kit::test]
    fn the_graph_does_not_move_under_the_selected_issue(cx: &mut TestAppContext) {
        let (desk, mut v) = open(cx, page(40, 0));
        v.update(|_, cx| {
            desk.update(cx, |desk, cx| {
                desk.graph = true;
                desk.page.choose(30);
                desk.pan.set_offset(point(px(0.), px(-1500.)));
                desk.receive(&page(40, 2), cx);
                assert_eq!(desk.pan.offset().y, px(-1500. - 2. * 67.));
            })
        });
        draw(&mut v);
    }

    #[gpui_kit::test]
    fn other_roots_are_left_alone(cx: &mut TestAppContext) {
        let (desk, mut v) = open(cx, page(3, 0));
        v.update(|_, cx| {
            desk.update(cx, |desk, cx| {
                let mut other = page(1, 0);
                other.root = 2;
                desk.receive(&other, cx);
                assert_eq!(desk.page.rows().len(), 4);
            })
        });
    }

    #[test]
    fn a_late_tab_takes_its_saved_place() {
        let names = |text: &str| text.chars().map(String::from).collect::<Vec<_>>();
        let order = names("abcd");
        for (tabs, root, expected) in [
            ("bd", "a", 0),
            ("bd", "C", 1),
            ("ab", "d", 2),
            ("xb", "a", 1),
            ("ab", "x", 2),
            ("", "a", 0),
        ] {
            assert_eq!(slot(&order, &names(tabs), root), expected, "{root} among {tabs}");
        }
    }
}
