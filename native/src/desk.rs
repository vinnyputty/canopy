pub(crate) mod edit;
#[cfg(all(test, feature = "pilot"))]
mod filter_timing;
pub(crate) mod focus_list;
#[cfg(feature = "pilot")]
pub(crate) mod freshness;
mod fields;
mod help;
mod offers;
mod narrowing;
#[cfg(all(test, feature = "pilot"))]
mod resize_tests;
#[cfg(feature = "pilot")]
pub(crate) use narrowing::arrangement_summary;
#[cfg(feature = "pilot")]
pub(crate) mod position;
mod tasks;
mod trial;
mod writing;
use crate::{
    commands::{Area, Command, pressed},
    look::{Look, look, u},
    model::*,
    settings,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    component::{
        Sizable,
        input::{Input, InputEvent, InputState},
    },
    *,
};
use std::{cell::Cell, collections::HashMap, rc::Rc};
#[derive(Clone, Copy)]
enum DeskAction {
    Help,
    Edit(edit::Action),
    Toggle(Id),
    Fold(Id),
    Jump(Id),
    /// Goes to an issue in the tab of a root.
    Show(Id, Id),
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
    Search,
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

impl Snapshot {
    /// The same tab with one of its issues in sight, once `show` made its page show that.
    fn at(mut self, id: Id, show: fn(&mut Page, Id) -> bool) -> Option<Self> {
        if !show(&mut self.page, id) {
            return None;
        }
        // Resetting the list discards measured heights, so a pixel-based reveal can miss a distant row.
        self.top = ListOffset {
            item_ix: self.page.rows().iter().position(|row| row.id == id)?,
            offset_in_item: px(0.),
        };
        self.body = Point::default();
        Some(self)
    }
}

/// Where `columns` keeps the row of tools. No issue has this ID.
#[cfg(test)]
const TOOLS: Id = 0;
const MORE: &str = "This tree has more than 1,000 issues. Canopy shows the first 1,000.";

pub struct Desk {
    #[cfg(test)]
    columns: std::rc::Rc<std::cell::RefCell<HashMap<Id, Vec<Bounds<Pixels>>>>>,
    help: bool,
    help_scroll: ScrollHandle,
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
    /// How far down the open details to scroll once they are drawn at a new size, from 0 to 1.
    body_part: Rc<Cell<Option<f32>>>,
    /// Where the open details were scrolled to, while their text is still to be loaded.
    body_waits: Option<Point<Pixels>>,
    saved: HashMap<Id, Snapshot>,
    list: ListState,
    rows: Vec<Row>,
    pan: ScrollHandle,
    /// The look everything was last measured for.
    look: Look,
    _look: Subscription,
}
fn bar() -> Div {
    div().flex().items_center().gap(u(9.))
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
    div().text_color(rgb(c)).text_size(u(s)).child(t.into())
}
/// What a folded row says about the open issues it hides, to see and to hear. The number is all of
/// them only if `whole`.
fn open_note((open, whole): (usize, bool)) -> (String, String) {
    match (open, whole) {
        (_, true) => (format!("{open} open"), format!("{open} open under it")),
        (0, false) => ("? open".into(), "unknown how many are open under it".into()),
        (_, false) => (format!("{open}+ open"), format!("at least {open} open under it")),
    }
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
            crate::palette::serve(|s: &mut Desk, _, cx| Some(s.offers(cx)), cx);
        }
        let input = cx.new(|cx| InputState::new(w, cx).placeholder(Command::Search.name()));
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
            help_scroll: ScrollHandle::new(),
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
            body_part: Rc::default(),
            body_waits: None,
            saved: HashMap::new(),
            list: ListState::new(rows.len(), ListAlignment::Top, px(250.)),
            pan: ScrollHandle::new(),
            look: look(cx),
            _look: cx.observe_global::<Look>(Self::resize),
        }
    }
    /// Measures again for a new text size or row spacing, at the same place in every tab.
    fn resize(&mut self, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.look, look(cx));
        cx.notify();
        if (old.text, old.spacing) == (self.look.text, self.look.spacing) {
            return;
        }
        self.list.remeasure();
        if let Some(tasks) = &self.tasks {
            tasks.remeasure();
        }
        let by = self.look.scale() / old.scale();
        self.pan.set_offset(self.pan.offset() * by);
        for view in self
            .history
            .iter_mut()
            .chain(&mut self.forward)
            .chain(self.saved.values_mut())
        {
            view.pan = view.pan * by;
            view.body = view.body * by;
            // The row that was first stays first. How far into it the old view was no longer fits.
            view.top.offset_in_item = px(0.);
        }
        self.body_waits = self.body_waits.map(|at| at * by);
        let (at, end) = (self.body_scroll.offset().y, self.body_scroll.max_offset().y);
        if end > px(0.) {
            self.body_part.set(Some(at / end));
        }
    }
    #[cfg(all(test, feature = "pilot"))]
    pub(crate) fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.refresh(None);
        cx.notify();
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
    /// Replaces the data of every view for which `renewed` has newer data. Selection, folds, search,
    /// scroll, focus, open details and history stay as they are.
    fn renew(&mut self, renewed: impl Fn(&Page) -> Option<Page>, cx: &mut Context<Self>) {
        for view in self
            .history
            .iter_mut()
            .chain(&mut self.forward)
            .chain(self.saved.values_mut())
        {
            let Some(fresh) = renewed(&view.page) else {
                continue;
            };
            let opened = view.page.opened.is_some();
            view.top = keep_place(&mut view.page, &fresh, view.top);
            if opened && view.page.opened.is_none() {
                view.body = Point::default();
            }
        }
        if let Some(fresh) = renewed(&self.page) {
            if let Some(tasks) = &mut self.tasks {
                tasks.reload(&self.page, &fresh);
            }
            let opened = self.page.opened.is_some();
            let selected = self.page.selected;
            let before = self.graph.then(|| graph_rows(&self.rows).0);
            let top = keep_place(&mut self.page, &fresh, self.list.logical_scroll_top());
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
        self.body_part.set(None);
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
            Show(root, id) if self.trial.is_live() => {
                Some(self.sight(root, id).ok_or("Issue unavailable")?)
            }
            Jump(id) | Show(_, id) => Some(start(id)?),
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
            .find_map(|view| {
                let id = view.page.formal_id(identity)?;
                view.at(id, Page::reveal)
            })
    }

    /// An issue in the tab of one root, which keeps its search and filters.
    fn sight(&self, root: Id, id: Id) -> Option<Snapshot> {
        if root == self.page.root {
            return self.snapshot().at(id, Page::bring_up);
        }
        self.saved.get(&root)?.clone().at(id, Page::bring_up)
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
            Search => {
                self.cancel_follow();
                self.input.update(cx, |input, cx| input.focus(w, cx));
                return;
            }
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
            self.help_scroll.set_offset(Point::default());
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
            Search | Menu(_) | HideDone | SortBy(_) | SortDescending(_) | Filter(_) => {
                unreachable!()
            }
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
            Jump(_) | Show(..) | Tab(_) | Back | Forward | CloseTab => match self.navigate(a) {
                Ok(offset) => {
                    top = Some(offset);
                    reveal = matches!(a, Jump(_) | Show(..));
                }
                Err(message) => {
                    self.notice = Some(message);
                    cx.notify();
                    return;
                }
            },
        }
        if opened != self.page.opened
            && !matches!(a, Tab(_) | Jump(_) | Show(..) | Back | Forward | CloseTab)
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
                    | Show(..)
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
        self.btn_over(key, label, a, c, look(cx).hover, cx)
    }
    /// A button that turns `over` while the pointer is on it.
    fn btn_over(
        &self,
        key: impl Into<ElementId>,
        label: impl Into<SharedString>,
        a: DeskAction,
        c: u32,
        over: u32,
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
            .rounded(u(5.))
            .px(u(8.))
            .min_h(u(26.))
            .text_size(u(12.))
            .text_color(rgb(c))
            .max_w_full()
            .hover(move |d| d.bg(rgb(over)))
            .child(div().min_w_0().child(label))
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                s.do_it(a, w, cx)
            }))
    }
    fn press(&mut self, key: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let place = if self.trial.confirming() && pressed(key, Area::Trial, cx).is_some() {
            Area::Trial
        } else {
            Area::Tree
        };
        let command = pressed(key, place, cx);
        if !self.focus.is_focused(w) {
            // This one works while typing in the search field too.
            if command == Some(Command::ReopenTab) {
                self.command(Command::ReopenTab, key, w, cx)
            } else if key.key == "escape" {
                self.focus.focus(w, cx)
            }
            return;
        }
        if let Some(command) = command {
            self.command(command, key, w, cx)
        }
    }

    /// Does what the shortcut of `command` does, which for some depends on the `key`.
    fn command(
        &mut self,
        command: Command,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use DeskAction::*;
        let key = key.key.as_str();
        let n = self.page.selected;
        let ix = self.rows.iter().position(|row| row.id == n);
        let folds = |s: &Self| {
            let narrowed = s.page.is_narrowed();
            ix.filter(|ix| s.rows[*ix].branch && !narrowed)
                .map(|_| s.page.folded.contains(&n))
        };
        let act = match (command, ix) {
            (Command::ScrollDetails, _) => {
                if self.page.opened.is_some() {
                    self.turn_page(key == "pagedown", w);
                    cx.notify();
                }
                return;
            }
            (Command::SwitchTab, _) => {
                let number: usize = key.parse().unwrap_or(0);
                self.tabs.get(number.wrapping_sub(1)).map(|id| Tab(*id))
            }
            (Command::SelectEnd, Some(_)) => {
                let end = if key == "home" { 0 } else { self.rows.len() - 1 };
                Some(Move(self.rows[end].id))
            }
            (Command::Select, Some(ix)) => {
                let next = if key == "up" { ix.checked_sub(1) } else { Some(ix + 1) };
                next.and_then(|ix| self.rows.get(ix)).map(|row| Move(row.id))
            }
            (Command::Fold, Some(_)) if folds(self) == Some(false) => Some(Fold(n)),
            (Command::Fold, Some(ix)) if ix > 0 => Some(Move(self.rows[ix].parent)),
            (Command::Unfold, Some(_)) if folds(self) == Some(true) => Some(Fold(n)),
            (Command::Unfold, Some(ix)) => {
                let child = self.rows.get(ix + 1).filter(|row| row.parent == n);
                child.map(|row| Move(row.id))
            }
            (Command::OpenDetails, Some(_)) => Some(Toggle(n)),
            (Command::CloseDetails, _) => Some(Close),
            _ => self.plan(command).and_then(|plan| plan.act),
        };
        if let Some(act) = act {
            self.do_it(act, w, cx)
        }
    }

    fn details(&self, n: Id, wide: bool, cx: &mut Context<Self>) -> Div {
        let l = look(cx);
        let i = self.page.issue(n);
        let mut meta = bar().when(!wide, |d| d.flex_wrap());
        if self.graph {
            meta = meta.child(
                text(format!("{}   {}", i.key, i.title), l.ink, 12.)
                    .id("details-title")
                    .role(Role::Label)
                    .aria_label(i.title.clone())
                    .min_w_0(),
            )
        }
        let editable = self.page.selected == n && self.editable();
        if editable {
            meta = meta.children(self.field_buttons(&i, cx));
        } else {
            meta = meta.child(text(i.who.clone(), l.accent, 12.).font_weight(FontWeight::SEMIBOLD));
            if let Some(priority) = &i.priority {
                meta = meta.child(text(format!("Priority: {priority}"), l.soft, 12.));
            }
        }
        if self.page.selected == n && self.writable() {
            meta = meta.children(self.writing_buttons(&i, cx));
        }
        if self.trial.is_live() && self.page.destination(n) != Ok(n) {
            meta = meta.child(self.btn("jump", "Follow", DeskAction::Jump(n), l.link, cx));
        } else if self.trial.is_live() && !self.page.query.is_empty() {
            meta = meta.child(self.btn("reveal", "Reveal in tree", DeskAction::Jump(n), l.accent, cx));
        } else if self.page.destination(n) != Ok(n) {
            let label = match self.page.navigate(n) {
                Ok(page) => format!("Open in {}  ↗", page.issue(page.root).title),
                Err(message) => message.to_string(),
            };
            meta = meta.child(self.btn("jump", label, DeskAction::Jump(n), l.link, cx));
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
                    l.link,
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
        if !i.labels.is_empty() && !editable {
            description.push_str(&format!("\nLabels: {}", i.labels.join(", ")));
        }
        for comment in i.comments {
            description.push('\n');
            description.push_str(&comment);
        }
        if let Some(note) = self.page.gap_note(n) {
            description.push('\n');
            description.push_str(&note);
        }
        let body = div()
            .id(("description", n))
            .role(role)
            .aria_label(description.clone())
            .aria_description(format!("Owner: {}", i.who))
            .min_w_0()
            .when(!self.graph, |body| {
                body.max_h(u(95.))
                    .overflow_y_scroll()
                    .track_scroll(&self.body_scroll)
            })
            .child(
                text(description, l.ink, 13.)
                    .line_height(u(19.))
                    .w_full(),
            );
        let place = (!self.graph).then(|| self.body_place());
        let close = self.btn("close", "Close  ×", DeskAction::Close, l.soft, cx);
        if wide {
            return meta
                .bg(rgb(l.panel))
                .border_l_2()
                .border_color(rgb(l.accent))
                .px(u(16.))
                .py(u(5.))
                .child(body.flex_1())
                .children(place)
                .child(close);
        }
        div()
            .flex()
            .flex_col()
            .bg(rgb(l.panel))
            .border_l_2()
            .border_color(rgb(l.accent))
            .pl(u(28.))
            .pr(u(12.))
            .pt(u(3.))
            .pb(u(10.))
            .child(meta.child(div().flex_1()).child(close))
            .child(body.mt(u(3.)))
            .children(place)
    }
    /// Puts the description back where it was read. Goes after the part that scrolls, whose height
    /// is known by then.
    fn body_place(&self) -> impl IntoElement + use<> {
        let (part, scroll) = (self.body_part.clone(), self.body_scroll.clone());
        canvas(
            move |_, w, cx| {
                if let Some(part) = part.take() {
                    let end = scroll.max_offset().y;
                    scroll.set_offset(point(scroll.offset().x, end * part));
                    w.defer(cx, |w, _| w.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
    }
    /// Reads on in the open issue, or back. The description may only be partly in sight itself.
    fn turn_page(&self, on: bool, w: &Window) {
        let line = u(19.).to_pixels(w.rem_size());
        let page = |room: Pixels| (room - line).max(line);
        let body = &self.body_scroll;
        let (at, end) = (body.offset().y, -body.max_offset().y);
        let row = self.rows.iter().position(|row| Some(row.id) == self.page.opened);
        if let Some(row) = row.filter(|_| !self.graph)
            && let Some(row) = self.list.bounds_for_item(row)
        {
            let list = self.list.viewport_bounds();
            let hidden = match on {
                true => row.bottom() - list.bottom(),
                false => list.top() - row.top(),
            };
            if hidden > px(0.5) && (on || at >= px(0.)) {
                let by = hidden.min(page(list.size.height));
                return self.list.scroll_by(if on { by } else { -by });
            }
        }
        let by = page(body.bounds().size.height);
        let to = if on { at - by } else { at + by };
        body.set_offset(point(px(0.), to.clamp(end, px(0.))));
    }
    fn row(&self, ix: usize, wide: bool, w: &Window, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let r = self.rows[ix];
        let n = r.id;
        let i = self.page.issue(n);
        let active = self.page.selected == n;
        let open = self.page.opened == Some(n);
        let link = r.relation.is_some();
        let title = match self.page.gap(n) {
            Some(gap) => format!("{gap} · {}", i.title),
            None => i.title.clone(),
        };
        let folded = !self.page.is_narrowed() && self.page.folded.contains(&n);
        let under = folded.then(|| self.page.open_under(n)).flatten().map(open_note);
        let indent = 9. + r.depth.min(10) as f32 * 19.;
        let key = if self.trial.connected() { 148. } else { 50. };
        // Fold, status and gaps take 138. The title needs 120 of the rest, and the number 62.
        let room = f32::from(w.viewport_size().width) / l.scale() - indent - key;
        let fits = room >= 138. + 120. + 62.;
        let col = if link { l.link } else { l.ink };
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
                "{} {} {}{}{}",
                i.key,
                title,
                i.status,
                r.relation.map_or(String::new(), |r| format!(" {r}")),
                under.as_ref().map_or(String::new(), |(_, aloud)| format!(", {aloud}"))
            ))
            .aria_level(r.depth + 1)
            .aria_selected(active)
            .when(active, |d| d.aria_active_descendant())
            .when(r.branch, |d| {
                d.aria_expanded(self.page.is_narrowed() || !self.page.folded.contains(&n))
            })
            .min_h(px(l.row()))
            .flex()
            .items_center()
            .pl(u(indent))
            .pr(u(10.))
            .border_l_2()
            .border_color(rgb(if active { l.accent } else { l.bg }))
            .bg(rgb(if active { l.selected } else { l.bg }))
            .hover(|s| s.bg(rgb(l.hover)))
            .cursor_pointer()
            .on_click(cx.listener(move |s, _, w, cx| s.do_it(DeskAction::Toggle(n), w, cx)));
        if r.branch && !self.page.is_narrowed() {
            line = line.child(
                self.btn_over(
                    ("fold", n),
                    if self.page.folded.contains(&n) {
                        "▶"
                    } else {
                        "▼"
                    },
                    DeskAction::Fold(n),
                    l.soft,
                    l.bg,
                    cx,
                )
                .aria_label(format!("Toggle children of {}", i.key))
                .w(u(26.)),
            )
        } else {
            line = line.child(
                text(
                    if link { "↗" } else { "└" },
                    if link { l.link } else { l.soft },
                    13.,
                )
                .w(u(26.))
                .pl(u(7.)),
            )
        }
        line = line.child(
            text(i.key.clone(), if link { l.link } else { l.soft }, 12.)
                .w(u(key))
                .flex_none()
                .mr(u(8.))
                .when(!open, |d| d.truncate()),
        );
        if let Some(rel) = r.relation {
            line = line.child(text(rel, l.link, 12.).mr(u(10.)))
        }
        line = line
            .child(
                text(title, col, l.title())
                    .font_weight(if r.depth == 0 || active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .flex_1()
                    .min_w_0()
                    // An open row has room for all of a long title.
                    .when(!open, |d| d.truncate()),
            )
            .children(
                under
                    .filter(|_| fits)
                    .map(|(shown, _)| text(shown, l.soft, 12.).flex_none().mx(u(10.))),
            )
            .child(
                self.btn_over(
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
                    l.status(&i.status),
                    l.bg,
                    cx,
                )
                .aria_label(format!("Filter by {}", i.status))
                .w(u(92.))
                .flex_none()
                .justify_start()
                .when(!open, |d| d.truncate()),
            );
        let mut block = div().flex().flex_col().w_full().child(line);
        if open {
            block = block.child(self.details(n, wide, cx))
        }
        block.into_any_element()
    }
    fn graph(&mut self, w: &Window, cx: &mut Context<Self>) -> Div {
        let l = look(cx);
        let cols = self.rows.iter().map(|r| r.depth).max().unwrap_or(0) + 1;
        let by = l.scale();
        let width = (f32::from(w.viewport_size().width) - 26.)
            .max(cols as f32 * by * if self.trial.connected() { 230. } else { 190. });
        let step = width / cols as f32;
        let (ys, leaf) = graph_rows(&self.rows);
        let mut map = div()
            .relative()
            .w(px(width))
            .h(u(leaf + 20.))
            .flex_shrink_0();
        for r in &self.rows {
            let n = r.id;
            let i = self.page.issue(n);
            let y = ys[&n] * by;
            let x = 12. * by + r.depth as f32 * step;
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
                let below = if self.page.opened.is_some() { 190. } else { 128. };
                let mut height = room.height - px(by * below);
                // Before the graph is first drawn it has no height of its own.
                let drawn = self.pan.bounds().size.height;
                if drawn > px(0.) {
                    height = height.min(drawn);
                }
                self.pan.set_offset(point(
                    fit(previous.x, x - 6. * by, x + step - 18. * by, room.width),
                    fit(previous.y, y - 6. * by, y + 65. * by, height),
                ));
            }
            if r.parent != 0 {
                let py = (ys[&r.parent] + 29.) * by;
                let cy = y + 29. * by;
                let c = if linked { l.link } else { l.outline };
                for (l, t, a, b) in [
                    (x - 24. * by, py, 12. * by, 1.),
                    (x - 12. * by, py.min(cy), 1., (py - cy).abs() + 1.),
                    (x - 12. * by, cy, 12. * by, 1.),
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
                    .w(px(step - 24. * by))
                    .h(u(59.))
                    .rounded(u(7.))
                    .border_1()
                    .border_color(rgb(if selected {
                        l.accent
                    } else if linked {
                        l.link
                    } else {
                        l.outline
                    }))
                    .bg(rgb(if selected { l.selected } else { l.panel }))
                    .hover(|s| s.bg(rgb(l.hover)))
                    .px(u(9.))
                    .py(u(4.))
                    .cursor_pointer()
                    .child(
                        text(
                            key,
                            if linked { l.link } else { l.status(&i.status) },
                            11.,
                        )
                        .truncate(),
                    )
                    .child(
                        text(i.title, l.ink, 12.)
                            .line_height(u(16.))
                            .line_clamp(2)
                            .text_ellipsis(),
                    )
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
impl Focusable for Desk {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for Desk {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use DeskAction::*;
        crate::over::hold(&self.focus, w, cx);
        if self.editor.is_some() {
            return self.editor_panel(w, cx);
        }
        if self.help {
            return self.help_panel(cx).into_any_element();
        }
        if self.tasks.is_some() {
            return self.task_panel(cx).into_any_element();
        }
        let l = look(cx);
        let wide = w.viewport_size().width >= px(980.) && !self.graph && !self.trial.connected();
        let active = |b| if b { l.accent } else { l.soft };
        let compact = w.viewport_size().width < px(800.);
        // With large text, the tabs need the room its label would take.
        let short = w.viewport_size().width < u(1000.).to_pixels(w.rem_size());
        let mut head = bar()
            .min_h(u(51.))
            .flex_none()
            .px(u(14.))
            .bg(rgb(l.panel))
            .when(!compact, |d| {
                d.child(text("⑂  Canopy", l.ink, 16.).font_weight(FontWeight::BOLD))
            })
            .child(
                self.btn(
                    "back",
                    if compact { "←" } else { "← Back" },
                    Back,
                    active(!self.history.is_empty()),
                    cx,
                )
                .aria_label(Command::Back.name()),
            )
            .child(
                self.btn(
                    "forward",
                    if compact { "→" } else { "Forward →" },
                    Forward,
                    active(!self.forward.is_empty()),
                    cx,
                )
                .aria_label(Command::Forward.name()),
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
                .bg(rgb(if on { l.hover } else { l.panel })),
            );
        }
        head = head.child(tabs);
        if self.tabs.len() > 1 {
            head = head.child(
                self.btn("close-tab", "×", CloseTab, l.soft, cx)
                    .aria_label(format!("Close {}", self.page.issue(self.page.root).title)),
            );
        }
        head = head
            .child(div().flex_1())
            .child(
                self.btn("help", if compact { "?" } else { Command::Help.name() }, Help, l.soft, cx)
                    .aria_label(Command::Help.name()),
            )
            .child(crate::palette::button(short))
            .child(settings::button(compact))
            .child(
                div().flex_none().w(u(if compact { 164. } else { 220. })).child(
                    Input::new(&self.input)
                        .bg(rgb(l.bg))
                        .role(Role::SearchInput)
                        .aria_label(Command::Search.name())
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
            .min_h(u(44.))
            .py(u(4.))
            .flex_wrap()
            .gap_y(u(2.))
            .flex_none()
            .px(u(14.))
            .border_b_1()
            .border_color(rgb(l.edge))
            .child(
                self.btn("outline", Command::Outline.name(), Graph(false), active(!self.graph), cx)
                    .aria_toggled(if self.graph {
                        Toggled::False
                    } else {
                        Toggled::True
                    })
                    .bg(rgb(if self.graph { l.bg } else { l.hover })),
            )
            .child(
                self.btn("graph", Command::Graph.name(), Graph(true), active(self.graph), cx)
                    .aria_toggled(if self.graph {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .bg(rgb(if self.graph { l.hover } else { l.bg })),
            )
            .child(self.btn("next-tasks", Command::NextTasks.name(), Tasks, l.accent, cx))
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
                    l.soft,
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
                        if self.page.links { l.link } else { l.soft },
                        cx,
                    )
                    .aria_label(Command::LinkedIssues.name())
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
            .bg(rgb(l.bg))
            .text_color(rgb(l.ink))
            .text_size(u(13.))
            .line_height(u(19.))
            .id("workspace")
            .role(Role::Group)
            .aria_label("Canopy workspace")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| s.press(&e.keystroke, w, cx)))
            .child(head)
            .child(tools)
            .children(strip);
        if self.rows.is_empty() {
            panel = panel.child(self.empty_tree(cx))
        } else if self.graph {
            let graph = self.graph(w, cx);
            // Tall details scroll, and leave the graph half of the room.
            let details = self.page.opened.map(|n| {
                div()
                    .id("graph-details")
                    .flex_none()
                    .max_h(relative(0.5))
                    .overflow_y_scroll()
                    .track_scroll(&self.body_scroll)
                    .child(self.details(n, wide, cx))
            });
            let place = details.is_some().then(|| self.body_place());
            panel = panel.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(graph)
                    .children(details)
                    .children(place),
            );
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
                        list(self.list.clone(), move |i, w, cx| {
                            v.update(cx, |s, cx| s.row(i, wide, w, cx))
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
                Completeness::Partial { .. } if self.page.has_more() => Some(MORE),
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
