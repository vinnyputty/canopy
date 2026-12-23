pub(crate) mod edit;
#[cfg(all(test, feature = "pilot"))]
mod filter_timing;
pub(crate) mod focus_list;
#[cfg(feature = "pilot")]
pub(crate) mod freshness;
mod help;
mod narrowing;
#[cfg(feature = "pilot")]
pub(crate) use narrowing::arrangement_summary;
#[cfg(feature = "pilot")]
pub(crate) mod position;
mod tasks;
mod trial;
use crate::model::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    component::{
        Sizable,
        input::{Input, InputEvent, InputState},
    },
    *,
};
use std::collections::HashMap;
const BG: u32 = 0x141c22;
const PANEL: u32 = 0x1b262e;
const EDGE: u32 = 0x30414b;
const SOFT: u32 = 0xa1b5c1;
const INK: u32 = 0xe6eef1;
const TEAL: u32 = 0x80ddcd;
const PURPLE: u32 = 0xc4affb;
fn color(s: &str) -> u32 {
    match s {
        "Blocked" => 0xffac79,
        "Active" => 0x7cc7fd,
        "Closed" | "Done" => 0x75d1a7,
        _ => SOFT,
    }
}
#[derive(Clone, Copy)]
enum DeskAction {
    Help,
    Edit(edit::Action),
    Toggle(Id),
    Fold(Id),
    Jump(Id),
    Tab(Id),
    Back,
    Forward,
    CloseTab,
    Refresh,
    TrialSetup,
    JiraSetup,
    Connect,
    CancelTrial,
    Disconnect,
    Graph(bool),
    Links,
    Filter(Id),
    ResetFilters,
    Menu(narrowing::Menu),
    HideDone,
    SortBy(crate::model::SortBy),
    SortDescending(bool),
    /// Something the window around the tree does.
    #[cfg(feature = "pilot")]
    Ask(position::Ask),
    Tasks,
    RevealTask(Id),
    Close,
    Move(Id),
}
#[derive(Clone)]
struct Snapshot {
    page: Page,
    top: ListOffset,
    pan: Point<Pixels>,
    body: Point<Pixels>,
    graph: bool,
}

/// Where `columns` keeps the row of tools. No issue has this ID.
#[cfg(test)]
const TOOLS: Id = 0;

pub struct Desk {
    #[cfg(test)]
    columns: std::rc::Rc<std::cell::RefCell<HashMap<Id, Vec<Bounds<Pixels>>>>>,
    help: bool,
    trial: trial::Trial,
    editor: Option<edit::Editor>,
    tasks: Option<tasks::Tasks>,
    reveal_node: bool,
    page: Page,
    graph: bool,
    focus: FocusHandle,
    input: Entity<InputState>,
    menu: Option<narrowing::Menu>,
    find_filter: Entity<InputState>,
    options: focus_list::FocusList,
    orders: focus_list::FocusList,
    /// The tabs closed last, newest first.
    #[cfg(feature = "pilot")]
    pub(crate) closed: Vec<position::Position>,
    /// The roots shown last, newest first.
    #[cfg(feature = "pilot")]
    pub(crate) recent: Vec<String>,
    _sub: Subscription,
    history: Vec<Snapshot>,
    forward: Vec<Snapshot>,
    tabs: Vec<Id>,
    notice: Option<&'static str>,
    body_scroll: ScrollHandle,
    /// Where the open details were scrolled to, while their text is still to be loaded.
    body_waits: Option<Point<Pixels>>,
    saved: HashMap<Id, Snapshot>,
    list: ListState,
    rows: Vec<Row>,
    pan: ScrollHandle,
}
fn bar() -> Div {
    div().flex().items_center().gap(px(9.))
}
/// The top of each issue in the graph, and the height of all of them.
fn graph_rows(rows: &[Row]) -> (HashMap<Id, f32>, f32) {
    let mut ys = HashMap::new();
    let mut leaf = 0.;
    for r in rows {
        if !rows.iter().any(|a| a.parent == r.id) {
            ys.insert(r.id, leaf + 11.);
            leaf += 67.;
        }
    }
    for r in rows.iter().rev() {
        let kids = rows
            .iter()
            .filter(|a| a.parent == r.id)
            .map(|a| ys[&a.id])
            .collect::<Vec<f32>>();
        if !kids.is_empty() {
            ys.insert(r.id, (kids[0] + kids[kids.len() - 1]) / 2.);
        }
    }
    (ys, leaf)
}
fn text(t: impl Into<SharedString>, c: u32, s: f32) -> Div {
    div().text_color(rgb(c)).text_size(px(s)).child(t.into())
}
impl Desk {
    #[cfg(any(not(any(feature = "review", feature = "pilot")), feature = "capture"))]
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_trial(w, cx, trial::Trial::default(), Page::new(419))
    }

    #[cfg(feature = "pilot")]
    pub fn pilot(
        w: &mut Window,
        cx: &mut Context<Self>,
        (session, provider, page): (crate::pilot::Session, Provider, Page),
    ) -> Self {
        Self::with_trial(w, cx, trial::Trial::pilot(session, provider), page)
    }

    #[cfg(feature = "review")]
    pub fn review(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let (trial, page) = trial::Trial::review();
        Self::with_trial(w, cx, trial, page)
    }

    fn with_trial(w: &mut Window, cx: &mut Context<Self>, trial: trial::Trial, page: Page) -> Self {
        // A live tree is part of the Accounts window, which asks before it closes.
        if !trial.is_live() {
            let view = cx.weak_entity();
            w.on_window_should_close(cx, move |w, cx| {
                view.update(cx, |s: &mut Desk, cx| s.request_close(w, cx))
                    .unwrap_or(true)
            });
        }
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("Find issues or people"));
        let sub = cx.subscribe_in(&input, w, |s: &mut Self, state, event, w, cx| match event {
            InputEvent::Change => {
                let mut query = state.read(cx).value().to_string();
                if query.trim().is_empty() {
                    query.clear();
                }
                if query == s.page.query {
                    return;
                }
                s.cancel_follow();
                s.notice = None;
                s.page.search(query);
                s.scroll_body(Point::default());
                s.refresh(None);
                s.reveal_selection();
                s.reveal_node = true;
                cx.notify()
            }
            InputEvent::PressEnter { .. } if !s.rows.is_empty() => {
                s.do_it(DeskAction::Toggle(s.page.selected), w, cx)
            }
            _ => {}
        });
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        let rows = page.rows();
        let tabs = page.roots().to_vec();
        Self {
            page,
            #[cfg(test)]
            columns: Default::default(),
            help: false,
            trial,
            editor: None,
            tasks: None,
            rows: rows.clone(),
            graph: false,
            reveal_node: false,
            focus,
            input,
            menu: None,
            find_filter: cx.new(|cx| InputState::new(w, cx).placeholder("Find a filter")),
            options: focus_list::FocusList::new(cx),
            orders: focus_list::FocusList::new(cx),
            #[cfg(feature = "pilot")]
            closed: vec![],
            #[cfg(feature = "pilot")]
            recent: vec![],
            _sub: sub,
            history: vec![],
            forward: vec![],
            tabs,
            notice: None,
            body_scroll: ScrollHandle::new(),
            body_waits: None,
            saved: HashMap::new(),
            list: ListState::new(rows.len(), ListAlignment::Top, px(250.)),
            pan: ScrollHandle::new(),
        }
    }
    fn refresh(&mut self, top: Option<ListOffset>) {
        self.reset_rows(self.page.rows(), top);
    }
    fn reset_rows(&mut self, rows: Vec<Row>, top: Option<ListOffset>) {
        self.rows = rows;
        self.list.reset(self.rows.len());
        if let Some(t) = top {
            if t.item_ix < self.rows.len() {
                self.list.scroll_to(t)
            }
        }
    }
    fn reveal_selection(&self) {
        if let Some(ix) = self
            .rows
            .iter()
            .position(|row| row.id == self.page.selected)
        {
            self.list.scroll_to_reveal_item(ix);
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            page: self.page.clone(),
            top: self.list.logical_scroll_top(),
            pan: self.pan.offset(),
            body: self.body_waits.unwrap_or(self.body_scroll.offset()),
            graph: self.graph,
        }
    }
    /// Scrolls the open details. If their text isn't there yet, they go to `offset` once it is.
    fn scroll_body(&mut self, offset: Point<Pixels>) {
        let opened = self.page.opened.map(|id| self.page.issue(id).body);
        self.body_waits = matches!(opened, Some(Description::NotSaved)).then_some(offset);
        self.body_scroll.set_offset(offset);
    }
    fn navigate(&mut self, action: DeskAction) -> Result<ListOffset, &'static str> {
        use DeskAction::*;
        let current = self.snapshot();
        let start = |id| {
            self.page.navigate(id).map(|page| Snapshot {
                page,
                top: ListOffset::default(),
                pan: Point::default(),
                body: Point::default(),
                graph: self.graph,
            })
        };
        let tab = |id| self.saved.get(&id).cloned().map_or_else(|| start(id), Ok);
        let next = match action {
            Back => self.history.pop(),
            Forward => self.forward.pop(),
            Jump(id) if self.trial.is_live() => {
                let identity = self.page.issue(self.page.destination(id)?).identity;
                Some(
                    self.live_destination(&identity)
                        .ok_or("Issue unavailable")?,
                )
            }
            Jump(id) => Some(start(id)?),
            Tab(id) if id == self.page.root => None,
            Tab(id) => Some(tab(id)?),
            CloseTab => {
                let id = self
                    .tabs
                    .iter()
                    .find(|&&id| id != self.page.root)
                    .ok_or("Keep one tab open")?;
                Some(tab(*id)?)
            }
            _ => unreachable!(),
        };
        let Some(next) = next else {
            return Ok(current.top);
        };
        let top = next.top;
        self.record_navigation(action, current, &next.page);
        self.page = next.page;
        self.graph = next.graph;
        self.pan.set_offset(next.pan);
        self.scroll_body(next.body);
        Ok(top)
    }

    fn live_destination(&self, identity: &Identity) -> Option<Snapshot> {
        std::iter::once(self.snapshot())
            .chain(
                self.tabs
                    .iter()
                    .filter(|&&id| id != self.page.root)
                    .filter_map(|id| self.saved.get(id).cloned()),
            )
            .find_map(|mut view| {
                let id = view.page.formal_id(identity)?;
                if !view.page.reveal(id) {
                    return None;
                }
                // Resetting the list discards measured heights, so a pixel-based reveal can miss a distant row.
                view.top = ListOffset {
                    item_ix: view.page.rows().iter().position(|row| row.id == id)?,
                    offset_in_item: px(0.),
                };
                view.body = Point::default();
                Some(view)
            })
    }

    fn record_navigation(&mut self, action: DeskAction, current: Snapshot, next: &Page) {
        use DeskAction::*;
        self.trial.switch_root(self.page.root, next.root);
        if matches!(action, CloseTab) {
            #[cfg(feature = "pilot")]
            self.remember_closed(&current);
            self.tabs.retain(|&id| id != self.page.root);
            self.saved.remove(&self.page.root);
        } else {
            self.saved.insert(self.page.root, current.clone());
        }
        if !matches!(action, Back | Forward) {
            self.forward.clear();
        }
        let stack = if matches!(action, Back) {
            &mut self.forward
        } else {
            &mut self.history
        };
        if stack.len() == 100 {
            stack.remove(0);
        }
        stack.push(current);
        if !self.tabs.contains(&next.root) {
            self.tabs.push(next.root);
        }
        #[cfg(feature = "pilot")]
        position::visit(&mut self.recent, next.issue(next.root).key);
    }

    fn do_it(&mut self, a: DeskAction, w: &mut Window, cx: &mut Context<Self>) {
        use DeskAction::*;
        if let Edit(action) = a {
            self.edit_action(action, w, cx);
            return;
        }
        if self.editor.is_some() {
            return;
        }
        if matches!(
            a,
            TrialSetup | JiraSetup | Connect | CancelTrial | Disconnect
        ) || (matches!(a, Refresh) && self.trial.connected())
        {
            self.trial_action(a, w, cx);
            return;
        }
        match a {
            Menu(menu) => return self.toggle_menu(Some(menu), w, cx),
            HideDone => return self.arrange(|a| a.hide_done = !a.hide_done, cx),
            SortBy(by) => return self.arrange(|a| a.sort.by = by, cx),
            SortDescending(on) => return self.arrange(|a| a.sort.descending = on, cx),
            Filter(n) => {
                let status = self.page.issue(n).status;
                if !status.is_empty() {
                    self.toggle_filter(Facet::Status, Choice::Name(status), cx);
                }
                self.focus.focus(w, cx);
                return;
            }
            #[cfg(feature = "pilot")]
            Ask(ask) => return cx.emit(ask),
            _ => {}
        }
        self.menu = None;
        self.cancel_follow();
        #[cfg(feature = "pilot")]
        if let Jump(id) = a
            && self.trial.is_live()
            && self.page.destination(id).is_err()
            && let Some(target) = self.page.linked_preview(id).cloned()
        {
            self.follow_live(id, target, w, cx);
            return;
        }
        if matches!(a, Help) {
            self.help = !self.help;
            self.focus.focus(w, cx);
            cx.notify();
            return;
        }
        if matches!(a, Tasks) {
            self.tasks = if self.tasks.is_some() {
                None
            } else {
                Some(tasks::Tasks::new(&self.page, self.focus.clone()))
            };
            self.focus.focus(w, cx);
            cx.notify();
            return;
        }
        self.notice = None;
        let mut top = Some(self.list.logical_scroll_top());
        let opened = self.page.opened;
        let mut reveal = false;
        match a {
            TrialSetup | JiraSetup | Connect | CancelTrial | Disconnect => unreachable!(),
            Help | Tasks | Edit(_) => unreachable!(),
            #[cfg(feature = "pilot")]
            Ask(_) => unreachable!(),
            Menu(_) | HideDone | SortBy(_) | SortDescending(_) | Filter(_) => unreachable!(),
            RevealTask(id) => {
                if !self.page.reveal_task(id) {
                    return;
                }
                self.tasks = None;
                self.graph = false;
                top = None;
                reveal = true;
            }
            ResetFilters => {
                self.page.reset();
                top = None;
                reveal = true;
            }
            Toggle(n) => {
                self.page.toggle(n);
                reveal = self.page.opened.is_some()
            }
            Close => self.page.opened = None,
            Move(n) => {
                self.page.choose(n);
                reveal = true
            }
            Fold(n) => self.page.fold(n),
            Links => {
                let previous = self.page.selected;
                self.page.show_links(!self.page.links);
                reveal = self.page.selected != previous;
            }
            Graph(g) => {
                self.graph = g;
                reveal = true
            }
            Refresh => {
                let previous = self.page.selected;
                self.page.reconcile();
                reveal = self.page.selected != previous;
            }
            Jump(_) | Tab(_) | Back | Forward | CloseTab => match self.navigate(a) {
                Ok(offset) => {
                    top = Some(offset);
                    reveal = matches!(a, Jump(_));
                }
                Err(message) => {
                    self.notice = Some(message);
                    cx.notify();
                    return;
                }
            },
        }
        if opened != self.page.opened && !matches!(a, Tab(_) | Jump(_) | Back | Forward | CloseTab)
        {
            self.scroll_body(Point::default());
        }
        if self.input.read(cx).value().as_ref() != self.page.query.as_str() {
            self.input
                .update(cx, |s, cx| s.set_value(self.page.query.clone(), w, cx))
        }
        self.focus.focus(w, cx);
        let old = &self.rows;
        let current = self.page.rows();
        if !old.iter().map(|r| r.id).eq(current.iter().map(|r| r.id))
            || matches!(
                a,
                Tab(_)
                    | Back
                    | Forward
                    | CloseTab
                    | Jump(_)
                    | ResetFilters
                    | RevealTask(_)
                    | Links
                    | Refresh
            )
        {
            if matches!(a, Refresh | Fold(_) | Links) {
                if let Some(anchor) = &mut top {
                    if let Some(row) = old.get(anchor.item_ix) {
                        if let Some(ix) = current.iter().position(|r| r.id == row.id) {
                            anchor.item_ix = ix;
                        } else {
                            top = None;
                            reveal = true;
                        }
                    }
                }
            }
            self.reset_rows(current, top);
        } else if opened != self.page.opened {
            for n in [opened, self.page.opened].into_iter().flatten() {
                if let Some(i) = old.iter().position(|r| r.id == n) {
                    self.list.splice(i..i + 1, 1)
                }
            }
            if let Some(t) = top {
                self.list.scroll_to(t)
            }
        }
        self.reveal_node = self.graph && (reveal || matches!(a, Links | Fold(_)));
        if reveal && !self.graph {
            self.reveal_selection();
        }
        cx.notify()
    }
    fn btn(
        &self,
        key: impl Into<ElementId>,
        label: impl Into<SharedString>,
        a: DeskAction,
        c: u32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = label.into();
        div()
            .id(key)
            .role(Role::Button)
            .aria_label(label.clone())
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .px(px(8.))
            .h(px(26.))
            .text_size(px(12.))
            .text_color(rgb(c))
            .hover(|d| d.bg(rgb(EDGE)))
            .child(label)
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                s.do_it(a, w, cx)
            }))
    }
    fn details(&self, n: Id, wide: bool, cx: &mut Context<Self>) -> Div {
        let i = self.page.issue(n);
        let mut meta = bar().when(!wide, |d| d.flex_wrap());
        if self.graph {
            meta = meta.child(text(i.key.clone(), INK, 12.))
        }
        meta = meta.child(text(i.who.clone(), TEAL, 12.).font_weight(FontWeight::SEMIBOLD));
        if let Some(priority) = &i.priority {
            meta = meta.child(text(format!("Priority: {priority}"), SOFT, 12.));
        }
        if self.trial.is_live() && self.page.destination(n) != Ok(n) {
            meta = meta.child(self.btn("jump", "Follow", DeskAction::Jump(n), PURPLE, cx));
        } else if self.trial.is_live() && !self.page.query.is_empty() {
            meta = meta.child(self.btn("reveal", "Reveal in tree", DeskAction::Jump(n), TEAL, cx));
        } else if self.page.destination(n) != Ok(n) {
            let label = match self.page.navigate(n) {
                Ok(page) => format!("Open in {}  ↗", page.issue(page.root).title),
                Err(message) => message.to_string(),
            };
            meta = meta.child(self.btn("jump", label, DeskAction::Jump(n), PURPLE, cx));
        } else {
            for (dst, relation) in self.page.links_for(n) {
                let target = self.page.issue(dst);
                meta = meta.child(self.btn(
                    ("jump", dst),
                    if wide {
                        format!("{relation}  {} ↗", target.key)
                    } else {
                        format!("{relation}  {}   {}  ↗", target.key, target.title)
                    },
                    DeskAction::Jump(dst),
                    PURPLE,
                    cx,
                ));
            }
        }
        let (mut description, role) = match i.body {
            Description::Loading => ("Loading description…".to_owned(), Role::Status),
            Description::Unavailable => ("Description unavailable".to_owned(), Role::Alert),
            Description::NotSaved => (
                "This computer keeps no descriptions or comments. They appear once the tree updates."
                    .to_owned(),
                Role::Paragraph,
            ),
            Description::Text(t) | Description::Rich(t) if t.trim().is_empty() => {
                ("No description".to_owned(), Role::Paragraph)
            }
            Description::Text(t) | Description::Rich(t) => (t, Role::Paragraph),
        };
        if !i.labels.is_empty() {
            description.push_str(&format!("\nLabels: {}", i.labels.join(", ")));
        }
        for comment in i.comments {
            description.push('\n');
            description.push_str(&comment);
        }
        let body = div()
            .id(("description", n))
            .role(role)
            .aria_label(description.clone())
            .aria_description(format!("Owner: {}", i.who))
            .min_w_0()
            .max_h(px(95.))
            .overflow_y_scroll()
            .track_scroll(&self.body_scroll)
            .child(
                text(description, 0xd2e1e5, 13.)
                    .line_height(px(19.))
                    .w_full(),
            );
        let close = self.btn("close", "Close  ×", DeskAction::Close, SOFT, cx);
        if wide {
            return meta
                .bg(rgb(0x1b3036))
                .border_l_2()
                .border_color(rgb(TEAL))
                .px(px(16.))
                .py(px(5.))
                .child(body.flex_1())
                .child(close);
        }
        div()
            .flex()
            .flex_col()
            .bg(rgb(0x1b3036))
            .border_l_2()
            .border_color(rgb(TEAL))
            .pl(px(28.))
            .pr(px(12.))
            .pt(px(3.))
            .pb(px(10.))
            .child(meta.child(div().flex_1()).child(close))
            .child(body.mt(px(3.)))
    }
    fn row(&self, ix: usize, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let r = self.rows[ix];
        let n = r.id;
        let i = self.page.issue(n);
        let active = self.page.selected == n;
        let link = r.relation.is_some();
        let title = if i.children_unknown && !link {
            format!("Children unavailable · {}", i.title)
        } else {
            i.title.clone()
        };
        let col = if link { PURPLE } else { INK };
        let line = div();
        #[cfg(test)]
        let line = {
            let columns = self.columns.clone();
            line.on_children_prepainted(move |bounds, _, _| {
                columns.borrow_mut().insert(n, bounds);
            })
        };
        let mut line = line
            .id(("row", n))
            .role(Role::TreeItem)
            .aria_label(format!(
                "{} {} {}{}",
                i.key,
                title,
                i.status,
                r.relation.map_or(String::new(), |r| format!(" {r}"))
            ))
            .aria_level(r.depth + 1)
            .aria_selected(active)
            .when(active, |d| d.aria_active_descendant())
            .when(r.branch, |d| {
                d.aria_expanded(self.page.is_narrowed() || !self.page.folded.contains(&n))
            })
            .h(px(35.))
            .flex()
            .items_center()
            .pl(px(9. + r.depth.min(10) as f32 * 19.))
            .pr(px(10.))
            .border_l_2()
            .border_color(rgb(if active { TEAL } else { BG }))
            .bg(rgb(if active { 0x264448 } else { BG }))
            .hover(|s| s.bg(rgb(0x243740)))
            .cursor_pointer()
            .on_click(cx.listener(move |s, _, w, cx| s.do_it(DeskAction::Toggle(n), w, cx)));
        if r.branch && !self.page.is_narrowed() {
            line = line.child(
                self.btn(
                    ("fold", n),
                    if self.page.folded.contains(&n) {
                        "▶"
                    } else {
                        "▼"
                    },
                    DeskAction::Fold(n),
                    SOFT,
                    cx,
                )
                .aria_label(format!("Toggle children of {}", i.key))
                .w(px(26.)),
            )
        } else {
            line = line.child(
                text(
                    if link { "↗" } else { "└" },
                    if link { PURPLE } else { SOFT },
                    13.,
                )
                .w(px(26.))
                .pl(px(7.)),
            )
        }
        line = line.child(
            text(i.key.clone(), if link { PURPLE } else { SOFT }, 12.)
                .w(px(if self.trial.connected() { 148. } else { 50. }))
                .flex_none()
                .mr(px(8.))
                .truncate(),
        );
        if let Some(rel) = r.relation {
            line = line.child(text(rel, PURPLE, 12.).mr(px(10.)))
        }
        line = line
            .child(
                text(title, col, 14.)
                    .font_weight(if r.depth == 0 || active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .child(
                self.btn(
                    ("status", n),
                    format!(
                        "{}  {}",
                        match i.status.as_str() {
                            "Closed" | "Done" => "✓",
                            "Blocked" => "◆",
                            "Active" => "◐",
                            _ => "○",
                        },
                        i.status
                    ),
                    DeskAction::Filter(n),
                    color(&i.status),
                    cx,
                )
                .aria_label(format!("Filter by {}", i.status))
                .w(px(92.))
                .justify_start(),
            );
        let mut block = div().flex().flex_col().w_full().child(line);
        if self.page.opened == Some(n) {
            block = block.child(self.details(n, wide, cx))
        }
        block.into_any_element()
    }
    fn graph(&mut self, w: &Window, cx: &mut Context<Self>) -> Div {
        let cols = self.rows.iter().map(|r| r.depth).max().unwrap_or(0) + 1;
        let width = (f32::from(w.viewport_size().width) - 26.)
            .max(cols as f32 * if self.trial.connected() { 230. } else { 190. });
        let step = width / cols as f32;
        let (ys, leaf) = graph_rows(&self.rows);
        let mut map = div()
            .relative()
            .w(px(width))
            .h(px(leaf + 20.))
            .flex_shrink_0();
        for r in &self.rows {
            let n = r.id;
            let i = self.page.issue(n);
            let y = ys[&n];
            let x = 12. + r.depth as f32 * step;
            let selected = n == self.page.selected;
            let linked = r.relation.is_some();
            if selected && self.reveal_node {
                self.reveal_node = false;
                let previous = self.pan.offset();
                let fit = |before: Pixels, start: f32, end: f32, viewport: Pixels| {
                    before
                        .max(px(0. - start))
                        .min(viewport - px(end))
                        .min(px(0.))
                };
                let room = w.viewport_size();
                self.pan.set_offset(point(
                    fit(previous.x, x - 6., x + step - 18., room.width),
                    fit(
                        previous.y,
                        y - 6.,
                        y + 65.,
                        room.height
                            - px(if self.page.opened.is_some() {
                                190.
                            } else {
                                128.
                            }),
                    ),
                ));
            }
            if r.parent != 0 {
                let py = ys[&r.parent] + 29.;
                let cy = y + 29.;
                let c = if linked { PURPLE } else { 0x587480 };
                for (l, t, a, b) in [
                    (x - 24., py, 12., 1.),
                    (x - 12., py.min(cy), 1., (py - cy).abs() + 1.),
                    (x - 12., cy, 12., 1.),
                ] {
                    map = map.child(
                        div()
                            .absolute()
                            .left(px(l))
                            .top(px(t))
                            .w(px(a))
                            .h(px(b))
                            .bg(rgb(c)),
                    )
                }
            }
            let key = if let Some(rel) = r.relation {
                format!("{}   ↗ {rel}", i.key)
            } else {
                format!("{}   {}", i.key, i.status)
            };
            map = map.child(
                div()
                    .id(("node", n))
                    .role(Role::TreeItem)
                    .aria_level(r.depth + 1)
                    .aria_selected(selected)
                    .aria_label(format!("{} {} {}", key, i.title, i.status))
                    .when(selected, |d| d.aria_active_descendant())
                    .when(r.branch, |d| {
                        d.aria_expanded(
                            self.page.is_narrowed() || !self.page.folded.contains(&n),
                        )
                    })
                    .absolute()
                    .top(px(y))
                    .left(px(x))
                    .w(px(step - 24.))
                    .h(px(59.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(rgb(if selected {
                        TEAL
                    } else if linked {
                        PURPLE
                    } else {
                        0x7798a4
                    }))
                    .bg(rgb(if selected { 0x244346 } else { PANEL }))
                    .hover(|s| s.bg(rgb(EDGE)))
                    .px(px(9.))
                    .py(px(4.))
                    .cursor_pointer()
                    .child(text(
                        key,
                        if linked { PURPLE } else { color(&i.status) },
                        11.,
                    ))
                    .child(text(i.title, INK, 12.).line_height(px(16.)))
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.do_it(DeskAction::Toggle(n), w, cx)),
                    ),
            );
        }
        div().flex_1().min_h_0().flex().flex_col().child(
            div()
                .id("issue-graph")
                .role(Role::Tree)
                .aria_label("Issue graph")
                .flex_1()
                .min_h_0()
                .overflow_scroll()
                .track_scroll(&self.pan)
                .child(map),
        )
    }
}
impl Render for Desk {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use DeskAction::*;
        if self.editor.is_some() {
            return self.editor_panel(cx).into_any_element();
        }
        if self.help {
            return self.help_panel(cx).into_any_element();
        }
        if self.tasks.is_some() {
            return self.task_panel(cx).into_any_element();
        }
        let wide = w.viewport_size().width >= px(980.) && !self.graph && !self.trial.connected();
        let active = |b| if b { TEAL } else { SOFT };
        let compact = w.viewport_size().width < px(800.);
        let mut head = bar()
            .h(px(51.))
            .flex_none()
            .px(px(14.))
            .bg(rgb(PANEL))
            .child(
                text(if compact { "⑂" } else { "⑂  Canopy" }, INK, 16.)
                    .font_weight(FontWeight::BOLD),
            )
            .child(
                self.btn(
                    "back",
                    if compact { "←" } else { "← Back" },
                    Back,
                    active(!self.history.is_empty()),
                    cx,
                )
                .aria_label("Back"),
            )
            .child(
                self.btn(
                    "forward",
                    if compact { "→" } else { "Forward →" },
                    Forward,
                    active(!self.forward.is_empty()),
                    cx,
                )
                .aria_label("Forward"),
            );
        let mut tabs = bar()
            .id("tabs")
            .when(self.trial.is_live(), |d| d.min_w_0().overflow_x_scroll())
            .role(Role::TabList)
            .aria_label("Issue roots");
        for &n in &self.tabs {
            let on = self.page.root == n;
            tabs = tabs.child(
                self.btn(
                    ("tab", n),
                    if self.trial.is_live()
                        && n != self.page.root
                        && let Some(tab) = self.saved.get(&n)
                    {
                        tab.page.issue(n).key
                    } else if self.trial.is_live()
                        || (self.trial.review && option_env!("CANOPY_LARGE_TREE").is_some())
                    {
                        self.page.issue(n).key
                    } else {
                        self.page.issue(n).title
                    },
                    Tab(n),
                    active(on),
                    cx,
                )
                .role(Role::Tab)
                .aria_selected(on)
                .bg(rgb(if on { EDGE } else { PANEL })),
            );
        }
        head = head.child(tabs);
        if self.tabs.len() > 1 {
            head = head.child(
                self.btn("close-tab", "×", CloseTab, SOFT, cx)
                    .aria_label(format!("Close {}", self.page.issue(self.page.root).title)),
            );
        }
        head = head
            .child(div().flex_1())
            .child(
                self.btn("help", if compact { "?" } else { "Help" }, Help, SOFT, cx)
                    .aria_label("Help"),
            )
            .child(
                div().w(px(if compact { 176. } else { 220. })).child(
                    Input::new(&self.input)
                        .role(Role::SearchInput)
                        .aria_label("Find issues or people")
                        .small()
                        .cleanable(true),
                ),
            );
        let strip = self.narrowing_strip(cx);
        let tools = bar();
        #[cfg(test)]
        let tools = {
            let columns = self.columns.clone();
            tools.on_children_prepainted(move |bounds, _, _| {
                columns.borrow_mut().insert(TOOLS, bounds);
            })
        };
        let tools = tools
            .h(px(44.))
            .flex_none()
            .px(px(14.))
            .border_b_1()
            .border_color(rgb(EDGE))
            .child(
                self.btn("outline", "Outline", Graph(false), active(!self.graph), cx)
                    .aria_toggled(if self.graph {
                        Toggled::False
                    } else {
                        Toggled::True
                    })
                    .bg(rgb(if self.graph { BG } else { EDGE })),
            )
            .child(
                self.btn("graph", "Graph", Graph(true), active(self.graph), cx)
                    .aria_toggled(if self.graph {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .bg(rgb(if self.graph { EDGE } else { BG })),
            )
            .child(self.btn("next-tasks", "Next tasks", Tasks, TEAL, cx))
            .children(self.narrowing_tools(cx))
            .child(div().flex_1())
            // The sample's switch for linked issues needs the room in a small window.
            .when(strip.is_none() && (!compact || self.trial.is_live()), |d| {
                d.child(text(
                    if self.trial.is_live() && self.rows.iter().all(|row| row.relation.is_none()) {
                        format!("{} in tree", self.rows.len())
                    } else {
                        format!(
                            "{} in tree   ·   {} linked",
                            self.rows.iter().filter(|r| r.relation.is_none()).count(),
                            self.rows.iter().filter(|r| r.relation.is_some()).count()
                        )
                    },
                    SOFT,
                    12.,
                ))
            })
            .when(!self.trial.is_live(), |d| {
                d.child(
                    self.btn(
                        "links",
                        if self.page.links {
                            "✓  Linked issues"
                        } else {
                            "+  Linked issues"
                        },
                        Links,
                        if self.page.links { PURPLE } else { SOFT },
                        cx,
                    )
                    .aria_label("Linked issues")
                    .aria_toggled(if self.page.links {
                        Toggled::True
                    } else {
                        Toggled::False
                    }),
                )
            });
        let mut panel = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(INK))
            .text_size(px(13.))
            .line_height(px(19.))
            .id("workspace")
            .role(Role::Group)
            .aria_label("Canopy workspace")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let k = e.keystroke.key.as_str();
                if s.focus.is_focused(w) {
                    if s.trial.confirming() && matches!(k, "escape" | "enter") {
                        s.do_it(if k == "escape" { CancelTrial } else { Connect }, w, cx);
                        return;
                    }
                    if e.keystroke.modifiers.platform
                        && e.keystroke.modifiers.shift
                        && matches!(k, "g" | "j")
                    {
                        s.do_it(
                            if s.trial.connected() {
                                Disconnect
                            } else if k == "j" {
                                JiraSetup
                            } else {
                                TrialSetup
                            },
                            w,
                            cx,
                        );
                        return;
                    }
                }
                #[cfg(feature = "pilot")]
                if let Some(ask) = position::Ask::from_key(&e.keystroke, cx)
                    && (ask == position::Ask::Reopen || s.focus.is_focused(w))
                {
                    return s.do_it(Ask(ask), w, cx);
                }
                if k == "/" && s.focus.is_focused(w) {
                    s.cancel_follow();
                    s.input.update(cx, |i, cx| i.focus(w, cx));
                    return;
                }
                if !s.focus.is_focused(w) {
                    if k == "escape" {
                        s.focus.focus(w, cx)
                    }
                    return;
                }
                let n = s.page.selected;
                let ix = s.rows.iter().position(|r| r.id == n);
                let modifiers = e.keystroke.modifiers;
                let a = match (k, ix) {
                    ("left", _) if modifiers.alt => Back,
                    ("right", _) if modifiers.alt => Forward,
                    ("[", _) if modifiers.platform => Back,
                    ("]", _) if modifiers.platform => Forward,
                    ("w", _) if modifiers.platform => CloseTab,
                    ("r", _) if modifiers.platform => Refresh,
                    ("1" | "2", _) if modifiers.platform => {
                        let Some(&id) = s.tabs.get(usize::from(k == "2")) else {
                            return;
                        };
                        Tab(id)
                    }
                    _ if modifiers.platform || modifiers.control || modifiers.alt => return,
                    ("f1" | "h", _) => Help,
                    ("e", _) => Edit(edit::Action::Open),
                    ("n", _) => Tasks,
                    ("r", _) => ResetFilters,
                    ("g", _) => Graph(!s.graph),
                    ("l", _) if !s.trial.is_live() => Links,
                    ("s", Some(_)) => Filter(n),
                    ("f", _) => Menu(narrowing::Menu::Filters),
                    ("t", _) => Menu(narrowing::Menu::Sort),
                    ("d", _) => HideDone,
                    ("o", Some(_)) if s.trial.is_live() && !s.page.query.is_empty() => Jump(n),
                    ("o", Some(_)) => {
                        if s.page.destination(n) != Ok(n) {
                            Jump(n)
                        } else if let Some(&(dst, _)) = s.page.links_for(n).first() {
                            Jump(dst)
                        } else {
                            return;
                        }
                    }
                    ("pageup" | "pagedown", _) if s.page.opened.is_some() => {
                        let scroll = &s.body_scroll;
                        let dy = if k == "pageup" { px(76.) } else { px(-76.) };
                        scroll.set_offset(point(
                            px(0.),
                            (scroll.offset().y + dy).clamp(-scroll.max_offset().y, px(0.)),
                        ));
                        cx.notify();
                        return;
                    }
                    ("home", Some(_)) => Move(s.rows[0].id),
                    ("end", Some(_)) => Move(s.rows[s.rows.len() - 1].id),
                    ("escape", _) => Close,
                    ("enter", Some(_)) => Toggle(n),
                    ("backspace", _) => Back,
                    ("up", Some(i)) if i > 0 => Move(s.rows[i - 1].id),
                    ("down", Some(i)) if i + 1 < s.rows.len() => Move(s.rows[i + 1].id),
                    ("left", Some(i))
                        if s.rows[i].branch
                            && !s.page.folded.contains(&n)
                            && !s.page.is_narrowed() =>
                    {
                        Fold(n)
                    }
                    ("left", Some(i)) if i > 0 => Move(s.rows[i].parent),
                    ("right", Some(i))
                        if s.rows[i].branch
                            && s.page.folded.contains(&n)
                            && !s.page.is_narrowed() =>
                    {
                        Fold(n)
                    }
                    ("right", Some(i)) if s.rows.get(i + 1).is_some_and(|r| r.parent == n) => {
                        Move(s.rows[i + 1].id)
                    }
                    _ => return,
                };
                s.do_it(a, w, cx)
            }))
            .child(head)
            .child(tools)
            .children(strip);
        if self.rows.is_empty() {
            panel = panel.child(self.empty_tree(cx))
        } else if self.graph {
            panel = panel.child(self.graph(w, cx));
            if let Some(n) = self.page.opened {
                panel = panel.child(self.details(n, wide, cx))
            }
        } else {
            let v = cx.entity();
            panel = panel.child(
                div()
                    .id("issue-outline")
                    .role(Role::Tree)
                    .aria_label("Issue outline")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        list(self.list.clone(), move |i, _, cx| {
                            v.update(cx, |s, cx| s.row(i, wide, cx))
                        })
                        .size_full(),
                    ),
            )
        }
        let lost = self.page.lost();
        // What just happened may be why the issue is hidden, so both are said.
        let both = self.notice.zip(lost.as_deref()).map(|(said, lost)| {
            let stop = if said.ends_with(char::is_alphanumeric) { "." } else { "" };
            format!("{said}{stop} {lost}")
        });
        let notice = both
            .as_deref()
            .or(self.notice)
            .or(lost.as_deref())
            .or(self.trial.stale)
            .or_else(|| match self.page.completeness() {
                Completeness::Complete => None,
                Completeness::Partial { .. } => Some(if self.trial.is_live() {
                    "Some issues or links are unavailable"
                } else {
                    "Some issues are unavailable"
                }),
            });
        let hint = if compact {
            "↑ ↓ Select   ↵ Details   / Find   G View   O Follow"
        } else {
            "↑ ↓ Select    ↵ Details    ← → Branch    / Find    G View    O Follow    S Status    L Links"
        };
        #[cfg(feature = "pilot")]
        let panel = panel.children(self.freshness_strip());
        panel
            .child(self.trial_footer(compact, hint, notice, cx))
            .into_any_element()
    }
}

#[cfg(feature = "capture")]
pub mod replay;

#[cfg(test)]
mod tests {
    use super::Desk;
    use gpui_kit::{AppContext, TestAppContext, VisualTestContext, base, px, size};

    #[gpui_kit::test]
    fn blank_query_is_not_a_search(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut desk = None;
        let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let view = cx.new(|cx| Desk::new(w, cx));
            desk = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let desk = desk.unwrap();
        let mut v = VisualTestContext::from_window(window.into(), cx);
        let state = |v: &mut VisualTestContext| {
            v.run_until_parked();
            v.update(|_, cx| {
                let page = &desk.read(cx).page;
                (page.query.clone(), page.selected, page.opened)
            })
        };
        let before = state(&mut v);
        assert_eq!(before, (String::new(), 419, Some(419)));
        v.simulate_keystrokes("/ space space");
        assert_eq!(state(&mut v), before);
        v.simulate_keystrokes("c h e c k");
        assert_eq!(state(&mut v).0, "  check");
        v.simulate_keystrokes("secondary-a space");
        assert!(state(&mut v).0.is_empty());
    }
}
