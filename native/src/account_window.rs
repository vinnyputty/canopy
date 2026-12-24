#[cfg(test)]
mod going_back_tests;
#[cfg(test)]
pub(crate) mod harness;
mod importing;
mod leaving;
#[cfg(test)]
mod holding_tests;
#[cfg(test)]
mod look_tests;
mod offers;
#[cfg(test)]
mod offers_tests;
mod opening;
#[cfg(test)]
mod refresh_timing;
mod refreshing;
mod roots;
mod workspace;
use crate::{
    accounts::{self, Account, Book, Credentials, Edits},
    commands::{Area, Command, pressed},
    desk::Desk,
    drafts::Drafts,
    handoff::Queue,
    live::Check,
    look::{Look, look, u},
    model::{Page, Provider},
    over, palette,
    pilot::{Session, Stop},
    placement::Placement,
    profile::Profile,
    saved_trees::{Permit, SavedTrees, Turn},
    settings,
};
use gpui_kit::{
    component::input::{Input, InputState},
    prelude::FluentBuilder as _,
    *,
};
use leaving::Choice;
pub(crate) use leaving::offer_quit;
pub use opening::Event;
use serde_json::Value;
use std::{cell::RefCell, rc::Rc, time::SystemTime};
pub type Tree = (Session, Provider, Page);

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Tasks,
    List,
    Form { jira: bool, replace: Option<usize> },
    Confirm(usize),
    /// Bringing a workspace along, or undoing that.
    Import,
    SaveFailed,
    Saving,
    Loading,
}
#[derive(Clone, Copy)]
enum Action {
    Resume,
    Tasks,
    Task(usize),
    NameView,
    CancelView,
    LeaveUnsaved,
    SaveView,
    View(usize),
    Forget(usize),
    Add(bool),
    Select(usize),
    Reconnect(usize),
    Remove(usize),
    Confirm(usize),
    Cancel,
    TokenType,
    Connect,
    Temporary,
    Open,
    Retry,
    Leave(leaving::Choice),
    /// Pins the root on screen, or unpins it.
    Pin,
    Unpin(usize),
    Pinned(usize),
    Recent(usize),
    /// The menu of roots above a tree.
    Roots,
    /// Opens the tab closed last.
    Reopen,
    Import(importing::Do),
}

#[derive(Clone, Copy)]
pub(crate) struct Services {
    /// Reads the tree that the command line describes.
    pub(crate) tree: fn() -> Check<Tree>,
    pub(crate) load: fn(&Profile) -> Check<Book>,
    pub(crate) save: fn(Book, &Profile) -> Check<Book>,
    pub(crate) verify: fn(Credentials) -> Check<Account>,
    /// Reads a tree, and returns the session that did for later reads.
    pub(crate) open: fn(&Account, &str) -> Check<Tree>,
    /// Prepares a session without reading.
    pub(crate) connect: fn(&Account, &str) -> Check<(Session, Provider)>,
    pub(crate) online: fn() -> bool,
    pub(crate) now: fn(&App) -> SystemTime,
    pub(crate) edits: Edits,
    /// Asks the reader what a workspace of Canopy Electron says.
    pub(crate) workspace: fn(&Value) -> Check<Value>,
}

impl Default for Services {
    fn default() -> Self {
        Self {
            tree: crate::pilot::connect,
            load: Book::load,
            save: Book::save,
            verify: Account::verify,
            open: Account::session,
            connect: Account::connect,
            online: crate::network::online,
            now: |_| SystemTime::now(),
            edits: Edits::LIVE,
            workspace: accounts::read_workspace,
        }
    }
}

pub struct Accounts {
    profile: Profile,
    store: workspace::Store,
    trees: SavedTrees,
    drafts: Drafts,
    /// Whether the account that may be disconnected has drafts, once that is known.
    has_drafts: Option<bool>,
    counting: Task<()>,
    saves: refreshing::Saves,
    refreshing: Option<refreshing::Refreshing>,
    /// Saved tabs whose trees could not be shown yet.
    missing: Vec<crate::desk::position::Position>,
    /// The saved tabs, in order.
    order: Vec<String>,
    roots_open: bool,
    roots: crate::desk::focus_list::FocusList,
    tasks: Vec<workspace::Task>,
    task_selected: usize,
    task_scroll: ScrollHandle,
    view_name: Entity<InputState>,
    naming: bool,
    unsaved: bool,
    services: Services,
    fallback: Option<Account>,
    book: Book,
    selected: Option<usize>,
    tree: Option<Entity<Desk>>,
    screen: Screen,
    writable: bool,
    commands: Queue,
    placement: Option<Placement>,
    moved: Task<()>,
    /// The tabs that were last saved, or will be soon.
    kept: Option<crate::desk::position::Mark>,
    keeping: Task<()>,
    leaving: Option<leaving::Leaving>,
    stopping: bool,
    pending: bool,
    /// Ends the reads of the open tree and of the one that is being opened.
    stop: Stop,
    generation: u64,
    problem: Option<&'static str>,
    /// Good news, until the next thing the person does.
    notice: Option<&'static str>,
    importing: importing::Importing,
    scoped: bool,
    scope: Entity<InputState>,
    email: Entity<InputState>,
    token: Entity<InputState>,
    root: Entity<InputState>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    account_rows: Rc<RefCell<Vec<Bounds<Pixels>>>>,
}

fn input(
    placeholder: &'static str,
    value: String,
    secret: bool,
    w: &mut Window,
    cx: &mut Context<Accounts>,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(w, cx)
            .placeholder(placeholder)
            .masked(secret)
            .default_value(value)
    })
}

fn without_whitespace(value: &str) -> String {
    value.split_whitespace().collect()
}

/// Adds `message` to what is shown, unless it is there already.
fn also(shown: Option<&'static str>, message: &'static str) -> Option<&'static str> {
    Some(match shown {
        Some(shown) if shown.contains(message) => shown,
        Some(shown) => crate::live::intern_name(&format!("{shown} {message}")),
        None => message,
    })
}

/// Takes `message` out of what is shown and leaves the rest.
fn without(shown: Option<&'static str>, message: &str) -> Option<&'static str> {
    let rest: Vec<_> = shown?
        .split(message)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    (!rest.is_empty()).then(|| crate::live::intern_name(&rest.join(" ")))
}

const TREES_GONE: &str = "This account is still connected, but its issue trees saved on this computer were removed. They're saved again when you next open them.";

impl Accounts {
    fn empty(profile: Profile, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let trees = SavedTrees::new(&profile);
        palette::serve(|s: &mut Self, _, cx| s.offers(cx), cx);
        Self {
            store: workspace::Store::new(&profile),
            saves: refreshing::Saves::new(&trees, cx),
            trees,
            drafts: Drafts::new(&profile),
            has_drafts: None,
            counting: Task::ready(()),
            refreshing: None,
            profile,
            missing: vec![],
            order: vec![],
            roots_open: false,
            roots: crate::desk::focus_list::FocusList::new(cx),
            tasks: vec![],
            task_selected: 0,
            task_scroll: ScrollHandle::new(),
            naming: false,
            unsaved: false,
            view_name: input("", String::new(), false, w, cx),
            services: Services::default(),
            fallback: None,
            book: Book::default(),
            selected: None,
            tree: None,
            screen: Screen::List,
            writable: true,
            commands: Queue::default(),
            placement: None,
            moved: Task::ready(()),
            kept: None,
            keeping: Task::ready(()),
            leaving: None,
            stopping: false,
            pending: false,
            stop: Stop::default(),
            generation: 0,
            problem: None,
            notice: None,
            importing: importing::Importing::new(cx),
            scoped: true,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            account_rows: Rc::default(),
            scope: input("", String::new(), false, w, cx),
            email: input("", String::new(), false, w, cx),
            token: input("", String::new(), true, w, cx),
            root: input("Issue key or URL", String::new(), false, w, cx),
        }
    }
    /// One tree for this session. Nothing is saved.
    pub fn tree(profile: Profile, tree: Tree, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut s = Self::empty(profile, w, cx);
        s.tree = Some(cx.new(|cx| Desk::pilot(w, cx, tree)));
        s.guard_exits(w, cx);
        s
    }
    /// The saved accounts and workspaces of a profile this process holds.
    pub(crate) fn workspace(
        profile: Profile,
        mut placement: Placement,
        services: Services,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut s = Self::empty(profile, w, cx);
        placement.opened(w);
        s.services = services;
        s.placement = Some(placement);
        s.guard_exits(w, cx);
        s.watch(w, cx);
        cx.observe_global::<settings::Settings>(Self::settings_changed)
            .detach();
        cx.observe_window_activation(w, |s, w, cx| s.tick(w, cx))
            .detach();
        s.reload(w, cx);
        s
    }
    fn reload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.tree.is_some() {
            return;
        }
        self.writable = false;
        self.problem = self.refresh_store(cx).err();
        self.screen = Screen::Loading;
        self.fallback = None;
        let (load, profile) = (self.services.load, self.profile.clone());
        let load = move || load(&profile);
        self.run(w, cx, load, |s, result, w, cx| {
            s.screen = Screen::List;
            s.writable = result.is_ok();
            match result {
                Ok(mut b) => {
                    for a in s.book.entries.iter().filter(|a| a.temporary) {
                        if b.put(a.clone(), None).is_err() {
                            s.problem = also(
                                s.problem,
                                "The saved account replaced its session-only connection.",
                            );
                        }
                    }
                    s.book = b;
                    s.select((!s.book.entries.is_empty()).then_some(0), w, cx);
                }
                Err(e) => {
                    s.book.entries.retain(|a| a.temporary);
                    s.select((!s.book.entries.is_empty()).then_some(0), w, cx);
                    s.problem = also(s.problem, e);
                }
            }
            s.look_for_import(cx);
        });
    }
    fn run<T: Send + 'static>(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Check<T> + Send + 'static,
        finish: impl FnOnce(&mut Self, Check<T>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.pending = true;
        self.generation += 1;
        let generation = self.generation;
        let work = cx.background_spawn(async move { crate::live::guarded(job) });
        cx.spawn_in(w, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |s, w, cx| {
                if s.generation != generation {
                    return;
                }
                s.pending = false;
                finish(s, result, w, cx);
                cx.notify()
            });
        })
        .detach()
    }
    /// Closes the open tree and stops reading for it and for anything that was to replace it.
    fn end_reads(&mut self) {
        self.tree = None;
        std::mem::take(&mut self.stop).end();
    }
    fn select(&mut self, i: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.end_reads();
        self.screen = Screen::List;
        self.selected = i;
        self.root = input("Issue key or URL", String::new(), false, w, cx);
        if i.is_some() {
            self.root.update(cx, |s, cx| s.focus(w, cx));
        } else {
            self.focus.focus(w, cx)
        }
    }
    fn account_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.pending || self.book.entries.is_empty() || !self.focus.is_focused(w) {
            return false;
        }
        let last = self.book.entries.len() - 1;
        let next = match (key, self.selected) {
            ("enter", Some(i)) => {
                self.act(Action::Select(i), w, cx);
                return true;
            }
            ("up", i) => i.map_or(last, |i| i.saturating_sub(1)),
            ("down", i) => i.map_or(0, |i| (i + 1).min(last)),
            _ => return false,
        };
        if self.selected != Some(next) {
            self.select(Some(next), w, cx);
            self.focus.focus(w, cx);
            self.problem = None;
            self.notice = None;
            cx.notify();
        }
        if let Some(row) = self.account_rows.borrow().get(next) {
            let view = self.scroll.bounds();
            let mut offset = self.scroll.offset();
            offset.y += (view.top() - row.top()).max(px(0.));
            offset.y -= (row.bottom() - view.bottom()).max(px(0.));
            self.scroll.set_offset(offset);
        }
        true
    }
    fn edit(&mut self, jira: bool, replace: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.end_reads();
        let previous = replace.map(|i| &self.book.entries[i].credentials);
        self.scoped = previous.is_none_or(|c| c.scoped);
        self.scope = input(
            if jira {
                "example.atlassian.net"
            } else {
                "owner/repo, owner/another"
            },
            previous.map_or_else(String::new, |c| {
                if jira {
                    c.site.clone()
                } else {
                    c.repositories.join(", ")
                }
            }),
            false,
            w,
            cx,
        );
        self.email = input(
            "you@example.com",
            previous.map_or_else(String::new, |c| c.email.clone()),
            false,
            w,
            cx,
        );
        self.token = input("Token", String::new(), true, w, cx);
        self.screen = Screen::Form { jira, replace };
        if replace.is_some() {
            &self.token
        } else {
            &self.scope
        }
        .update(cx, |s, cx| s.focus(w, cx));
    }
    fn persist(
        &mut self,
        book: Book,
        index: Option<usize>,
        temporary: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if temporary {
            self.book = book;
            self.select(index, w, cx);
            return;
        }
        let fallback = if matches!(self.screen, Screen::Form { replace: None, .. }) {
            index.map(|i| book.entries[i].clone())
        } else {
            None
        };
        let removed = if let Screen::Confirm(i) = self.screen {
            if let Err(e) = self.refresh_store(cx) {
                self.problem = also(Some("Nothing was disconnected."), e);
                return;
            }
            Some(self.book.entries[i].clone())
        } else {
            None
        };
        let (save, profile) = (self.services.save, self.profile.clone());
        let (trees, drafts) = (self.trees.clone(), self.drafts.clone());
        let forget = removed.clone();
        self.screen = Screen::Saving;
        self.run(
            w,
            cx,
            move || {
                // An account without its trees only has to load them again. Trees without their
                // account would stay for good.
                let trees_left = forget.as_ref().and_then(|a| trees.disconnect(a).err());
                let saved = crate::live::guarded(|| save(book, &profile));
                // Nobody can load a draft again, so it goes only once its account is gone.
                let drafts_left = forget
                    .filter(|_| saved.is_ok())
                    .and_then(|a| drafts.disconnect(&a).err());
                Ok((saved, trees_left, drafts_left))
            },
            move |s, result, w, cx| {
                let (saved, trees_left, drafts_left) =
                    result.unwrap_or_else(|e| (Err(e), None, None));
                let b = match saved {
                    Ok(b) => b,
                    Err(e) => {
                        s.screen = Screen::SaveFailed;
                        s.fallback = fallback;
                        s.problem = Some(e);
                        if removed.is_some() {
                            s.problem = also(s.problem, trees_left.unwrap_or(TREES_GONE));
                        }
                        return;
                    }
                };
                s.book = b;
                if let Some(a) = removed
                    && let Err(e) = s.store.put(&a, None)
                {
                    s.problem = also(
                        Some("The account was disconnected, but its saved tabs, views, and pinned, recent and closed roots were not removed. To remove them, connect it again and disconnect."),
                        e,
                    );
                }
                for e in [trees_left, drafts_left].into_iter().flatten() {
                    s.problem = also(s.problem.or(Some("The account was disconnected.")), e);
                }
                s.look_for_import(cx);
                s.select(index, w, cx)
            },
        );
    }
    /// Finds out whether disconnecting would delete drafts. The question doesn't wait for that.
    fn look_for_drafts(&mut self, i: usize, cx: &mut Context<Self>) {
        self.has_drafts = None;
        let (drafts, account) = (self.drafts.clone(), self.book.entries[i].clone());
        let look = cx.background_spawn(async move { drafts.has_any(&account) });
        self.counting = cx.spawn(async move |this, cx| {
            let found = look.await;
            let _ = this.update(cx, |s, cx| {
                s.has_drafts = Some(found);
                cx.notify();
            });
        });
    }
    fn act(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        use self::Action::*;
        if let Leave(choice) = action {
            self.decide(choice, w, cx);
            return;
        }
        if self.pending
            && (!matches!(action, Cancel)
                || matches!(self.screen, Screen::Saving | Screen::Loading))
        {
            return;
        }
        self.problem = None;
        self.notice = None;
        self.roots_open &= matches!(action, Roots | Pin | Unpin(_));
        if let Some(tree) = &self.tree {
            if tree.read(cx).editing() {
                self.problem = Some(offers::EDITING);
                cx.notify();
                return;
            }
            if matches!(action, Cancel | Reconnect(_)) {
                if let Err(e) = self.checkpoint(cx) {
                    self.problem = Some(e);
                    self.unsaved = true;
                    cx.notify();
                    return;
                }
                self.naming = false;
            }
        }
        match action {
            NameView | CancelView | SaveView | View(_) | Forget(_) => {
                self.view_action(action, w, cx)
            }
            Pin | Unpin(_) | Pinned(_) | Recent(_) | Roots | Reopen => {
                self.roots_action(action, w, cx)
            }
            Import(what) => self.import_action(what, w, cx),
            Resume => {
                if let Some(i) = self.selected {
                    self.open_workspace(i, None, w, cx)
                }
            }
            Tasks => self.next_tasks(w, cx),
            Task(i) => self.open_task(i, w, cx),
            Retry => self.reload(w, cx),
            Cancel | LeaveUnsaved => {
                self.unsaved = false;
                self.naming = false;
                self.tasks.clear();
                self.fallback = None;
                self.pending = false;
                self.generation += 1;
                self.end_reads();
                self.problem = self.refresh_store(cx).err();
                self.token = input("", String::new(), true, w, cx);
                if self.screen == Screen::Import {
                    self.close_import(None, w, cx);
                } else {
                    self.screen = Screen::List;
                    self.focus.focus(w, cx);
                }
            }
            Select(i) => self.select(Some(i), w, cx),
            Add(jira) => self.edit(jira, None, w, cx),
            Reconnect(i) => self.edit(
                self.book.entries[i].credentials.provider == "jira",
                Some(i),
                w,
                cx,
            ),
            Remove(i) => {
                self.end_reads();
                self.screen = Screen::Confirm(i);
                self.look_for_drafts(i, cx);
                self.focus.focus(w, cx)
            }
            Confirm(i) if self.screen == Screen::Confirm(i) => {
                let mut next = self.book.clone();
                let removed = next.entries.remove(i);
                let index = (!next.entries.is_empty()).then_some(0);
                self.persist(next, index, removed.temporary, w, cx);
            }
            Confirm(_) => return,
            TokenType => self.scoped = !self.scoped,
            Temporary if self.screen == Screen::SaveFailed => {
                if let Some(mut account) = self.fallback.take() {
                    account.temporary = true;
                    match self.book.put(account, None) {
                        Ok(i) => self.select(Some(i), w, cx),
                        Err(e) => self.problem = Some(e),
                    }
                }
            }
            Connect | Temporary => {
                let Screen::Form { jira, replace } = self.screen else {
                    return;
                };
                let temporary = matches!(action, Temporary);
                if !temporary && !self.writable {
                    return;
                }
                let verify = self.services.verify;
                let field = |e: &Entity<InputState>| e.read(cx).value().trim().to_string();
                let scope = field(&self.scope);
                let token = without_whitespace(&self.token.read(cx).value());
                let credentials = if jira {
                    Credentials {
                        provider: "jira".into(),
                        site: scope
                            .strip_prefix("https://")
                            .unwrap_or(&scope)
                            .trim_end_matches('/')
                            .to_ascii_lowercase(),
                        scoped: self.scoped,
                        email: field(&self.email),
                        token,
                        ..Default::default()
                    }
                } else {
                    Credentials {
                        provider: "github".into(),
                        repositories: scope
                            .split(|c: char| c == ',' || c.is_whitespace())
                            .filter(|r| !r.is_empty())
                            .map(str::to_ascii_lowercase)
                            .collect(),
                        token,
                        ..Default::default()
                    }
                };
                self.token = input("Token", String::new(), true, w, cx);
                if replace.is_some_and(|i| {
                    !self.book.entries[i]
                        .credentials
                        .scope()
                        .eq_ignore_ascii_case(credentials.scope())
                }) {
                    self.problem = Some("Use the original site or repository owner to reconnect.");
                    cx.notify();
                    return;
                }
                self.run(
                    w,
                    cx,
                    move || verify(credentials),
                    move |s, result, w, cx| {
                        let mut next = s.book.clone();
                        let index = result.and_then(|mut account| {
                            account.temporary = temporary;
                            next.put(account, replace)
                        });
                        match index {
                            Ok(i) => s.persist(next, Some(i), temporary, w, cx),
                            Err(e) => {
                                s.problem = Some(e);
                                s.token.update(cx, |i, cx| i.focus(w, cx));
                            }
                        }
                    },
                );
            }
            Open => {
                let Some(i) = self.selected else { return };
                let issue = without_whitespace(&self.root.read(cx).value());
                self.open_workspace(i, Some((issue, None)), w, cx);
            }
            Leave(_) => unreachable!(),
        }
        // Saving can end an import or an undo that was still open.
        self.restyle(cx);
        cx.notify();
    }
}

const STORE: &str = if cfg!(target_os = "linux") {
    "Secret Service"
} else {
    "Keychain"
};

const DISCONNECT: &str = "This removes the connection, saved tabs and views, pinned and recent roots, and the issue trees saved on this computer. The provider token stays valid.";
const DRAFTS_TOO: &str = "Your drafts of comments and descriptions in this account will be deleted.";
const ANY_DRAFTS_TOO: &str = "Any drafts of comments and descriptions in this account will be deleted.";

fn row() -> Div {
    div().flex().items_center().gap(u(9.)).flex_wrap()
}
fn label(l: Look, value: impl Into<SharedString>) -> Div {
    div()
        .text_color(rgb(l.soft))
        .text_size(u(13.))
        .child(value.into())
}
fn button(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    a: Action,
    cx: &mut Context<Accounts>,
) -> Stateful<Div> {
    let l = look(cx);
    let name = name.into();
    let primary = matches!(
        a,
        Action::Connect | Action::Open | Action::Leave(Choice::Save | Choice::Retry)
    );
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name.clone())
        .rounded(u(6.))
        .px(u(12.))
        .py(u(6.))
        .cursor_pointer()
        .bg(rgb(if primary { l.fill } else { l.panel }))
        .text_color(rgb(if primary {
            l.on_fill
        } else if matches!(
            a,
            Action::Remove(_)
                | Action::Confirm(_)
                | Action::Leave(Choice::Discard | Choice::SkipSaving)
        ) {
            l.warning
        } else {
            l.ink
        }))
        .border_1()
        .border_color(rgb(if primary { l.fill } else { l.outline }))
        .hover(move |d| d.bg(rgb(if primary { l.accent } else { l.hover })))
        .child(name)
        .on_click(cx.listener(move |s, _, w, cx| s.act(a, w, cx)))
}
fn account_label(a: &Account) -> String {
    let c = &a.credentials;
    format!(
        "{}  ·  {}  ·  {}",
        if c.provider == "jira" {
            "Jira"
        } else {
            "GitHub"
        },
        a.label,
        c.scope()
    )
}
fn field(l: Look, name: &'static str, state: &Entity<InputState>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(u(5.))
        .child(label(l, name))
        .child(Input::new(state).aria_label(name).bg(rgb(l.bg)))
}
impl Render for Accounts {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use self::Action::*;
        let l = look(cx);
        let home = match &self.tree {
            Some(tree) if self.leaving.is_none() => tree.focus_handle(cx),
            _ => self.focus.clone(),
        };
        over::hold(&home, w, cx);
        if let Some(leaving) = self.leaving {
            return self.leaving_panel(leaving, cx).into_any_element();
        }
        let mut panel = div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(u(14.))
            .bg(rgb(l.bg))
            .text_color(rgb(l.ink));
        if let Some(tree) = &self.tree {
            if let Some(i) = self.selected {
                panel = panel.child(
                    row()
                        .bg(rgb(l.panel))
                        .px(u(14.))
                        .py(u(5.))
                        .child(button("accounts", "‹ Accounts", Cancel, cx))
                        .when(self.unsaved, |d| {
                            d.child(button(
                                "leave-unsaved",
                                Command::LeaveUnsaved.name(),
                                LeaveUnsaved,
                                cx,
                            ))
                        })
                        .child(
                            label(l, account_label(&self.book.entries[i]))
                                .min_w_0()
                                .flex_1()
                                .truncate(),
                        )
                        .child(self.roots_menu(cx))
                        .when(!self.book.entries[i].temporary, |d| {
                            d.child(button("save-view", Command::SaveView.name(), NameView, cx))
                        })
                        .child(button("reconnect", Command::Reconnect.name(), Reconnect(i), cx)),
                );
            }
            if let Some(message) = self.problem {
                panel = panel.child(
                    label(l, message)
                        .id("workspace-status")
                        .role(Role::Status)
                        .aria_label(message)
                        .px(u(14.))
                        .text_color(rgb(l.warning)),
                )
            }
            if self.opening() {
                panel = panel.child(
                    label(l, opening::OPENING)
                        .id("command-status")
                        .role(Role::Status)
                        .aria_label(opening::OPENING)
                        .px(u(14.)),
                )
            }
            if self.naming {
                panel = panel.child(
                    row()
                        .px(u(14.))
                        .py(u(4.))
                        .child(
                            div()
                                .w(u(250.))
                                .child(
                                    Input::new(&self.view_name)
                                        .aria_label("View name")
                                        .bg(rgb(l.bg)),
                                ),
                        )
                        .child(button("save-name", Command::SaveName.name(), SaveView, cx))
                        .child(button("cancel-name", Command::CancelName.name(), CancelView, cx)),
                );
            }
            return panel
                .child(div().flex_1().min_h_0().child(tree.clone()))
                .into_any_element();
        }
        if self.screen == Screen::Import {
            return self.import_panel(cx);
        }
        let heading = match self.screen {
            Screen::Form {
                replace: Some(_), ..
            } => "Reconnect",
            Screen::Form { jira: true, .. } => "Connect Jira Cloud",
            Screen::Form { .. } => "Connect GitHub",
            Screen::Tasks => "Next tasks",
            Screen::Confirm(_) => "Disconnect account?",
            _ => "Accounts",
        };
        let mut content = div()
            .w_full()
            .max_w(u(670.))
            .flex()
            .flex_col()
            .gap(u(14.))
            .p(u(24.))
            .child(
                row()
                    .child(label(l, "CANOPY").flex_1().text_color(rgb(l.accent)))
                    .child(palette::button(false))
                    .child(settings::button(false)),
            )
            .child(
                div()
                    .text_size(u(25.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(heading),
            );
        if let Some(error) = self.problem {
            content = content.child(
                label(l, error)
                    .text_color(rgb(l.warning))
                    .id("error")
                    .role(Role::Alert)
                    .aria_label(error),
            )
        }
        if let Some(notice) = self.notice {
            content = content.child(
                label(l, notice)
                    .text_color(rgb(l.ink))
                    .id("notice")
                    .role(Role::Status)
                    .aria_label(notice),
            )
        }
        if self.pending {
            let status = match self.screen {
                _ if self.opening() => opening::OPENING,
                Screen::Tasks => "Loading saved roots…",
                Screen::Saving => "Updating saved accounts…",
                Screen::Loading => "Loading accounts…",
                Screen::Form { .. } => "Verifying read access…",
                _ => "Opening tree…",
            };
            content = content
                .child(
                    label(l, status)
                        .id("progress")
                        .role(Role::Status)
                        .aria_label(status),
                )
                .when(
                    !matches!(self.screen, Screen::Saving | Screen::Loading),
                    |d| d.child(row().child(button("cancel", "Cancel", Cancel, cx))),
                );
        } else {
            match self.screen {
                Screen::Tasks => content = content.child(self.task_list(cx)),
                Screen::List => {
                    if !self.writable {
                        content = content.child(
                            row()
                                .child(label(l, format!(
                                    "{STORE} unavailable. New connections will last until you quit."
                                )))
                                .child(button("retry", Command::Retry.name(), Retry, cx)),
                        )
                    }
                    content = content.child(
                        row()
                            .child(button("github", Command::AddGithub.name(), Add(false), cx))
                            .child(button("jira", Command::AddJira.name(), Add(true), cx))
                            .when(self.book.entries.iter().any(|a| !a.temporary), |d| {
                                d.child(button("all-tasks", Command::AllTasks.name(), Tasks, cx))
                            }),
                    );
                    content = content.child(self.import_row(cx));
                    if self.book.entries.is_empty() {
                        content=content.child(label(l, "Connect an account to open its issues as a tree. Your Canopy Electron connections stay separate."));
                    }
                    let bounds = self.account_rows.clone();
                    let mut rows = div()
                        .flex()
                        .flex_col()
                        .gap(u(l.gap() + 6.))
                        .on_children_prepainted(move |rows, _, _| *bounds.borrow_mut() = rows);
                    for (i, a) in self.book.entries.iter().enumerate() {
                        let selected = self.selected == Some(i);
                        let text = account_label(a);
                        rows = rows.child(
                            div()
                                .id(("account", i))
                                .role(Role::Button)
                                .aria_label(text.clone())
                                .aria_selected(selected)
                                .when(selected, |d| d.aria_active_descendant())
                                .flex()
                                .items_center()
                                .gap(u(8.))
                                .px(u(14.))
                                .py(u(l.gap() + 4.))
                                .rounded(u(6.))
                                .border_1()
                                .border_color(rgb(if selected { l.accent } else { l.outline }))
                                .bg(rgb(l.panel))
                                .cursor_pointer()
                                .on_click(cx.listener(move |s, _, w, cx| s.act(Select(i), w, cx)))
                                .child(div().flex_1().min_w_0().truncate().child(text))
                                .child(label(l, if a.temporary { "Session only" } else { STORE })),
                        )
                    }
                    if !self.book.entries.is_empty() {
                        content = content.child(rows);
                    }
                    if let Some(i) = self.selected {
                        let a = &self.book.entries[i];
                        let hint = if a.credentials.provider == "github" {
                            format!(
                                "Use owner/repo#123 or a GitHub issue URL. Selected: {}",
                                a.credentials.repositories.join(", ")
                            )
                        } else {
                            "Use a Jira key such as TEAM-123 or an issue URL on this site.".into()
                        };
                        content = content
                            .child(self.saved_controls(a, cx))
                            .child(field(l, "Issue key or URL", &self.root))
                            .child(
                                label(l, hint.clone())
                                    .id("issue-hint")
                                    .role(Role::Label)
                                    .aria_label(hint),
                            )
                            .child(
                                row()
                                    .child(button("open", Command::OpenIssue.name(), Open, cx))
                                    .child(button("reconnect", Command::Reconnect.name(), Reconnect(i), cx))
                                    .child(button("disconnect", Command::Disconnect.name(), Remove(i), cx)),
                            );
                    }
                }
                Screen::SaveFailed => {
                    content=content.child(label(l, "No saved connection was changed. Reload to check the current accounts."))
                    .child(row().when(self.fallback.is_some(),|d|d.child(button("temporary",Command::Temporary.name(),Temporary,cx)))
                    .child(button("retry","Reload accounts",Retry,cx)).child(button("cancel","Cancel",Cancel,cx)));
                }
                Screen::Confirm(i) => {
                    let scope = match self.has_drafts {
                        Some(false) => DISCONNECT.to_owned(),
                        Some(true) => format!("{DISCONNECT} {DRAFTS_TOO}"),
                        None => format!("{DISCONNECT} {ANY_DRAFTS_TOO}"),
                    };
                    content=content.child(label(l, account_label(&self.book.entries[i])))
                  .child(label(l, scope.clone()).id("disconnect-scope").role(Role::Label).aria_label(scope))
                  .child(row().child(button("confirm","Disconnect",Confirm(i),cx)).child(button("cancel","Cancel",Cancel,cx)));
                }
                Screen::Form { jira, replace } => {
                    if jira {
                        content = content
                            .child(field(l, "Jira Cloud site", &self.scope))
                            .child(field(l, "Atlassian email", &self.email))
                            .child(row().child(label(l, "Token type")).child(button(
                                "type",
                                self.token_type(),
                                TokenType,
                                cx,
                            )))
                    } else {
                        content=content.child(field(l, "Repositories under one owner",&self.scope))
                        .child(label(l, "Separate repositories with commas. Use a fine-grained token with read access to issues in each repository."));
                    }
                    let temporary = self.replaces_temporary(replace);
                    content=content.child(field(l, if jira{"API token"}else{"Fine-grained token"},&self.token))
                    .child(label(l, if temporary||!self.writable{"This connection lasts until you quit."}else{"Connect verifies read access and saves the token in your system credential store."}))
                    .child(row().when(self.writable&&!temporary,|d|d.child(button("connect",if replace.is_some(){"Reconnect"}else{"Connect"},Connect,cx)))
                        .when(replace.is_none()||temporary,|d|d.child(button("temporary",Command::Temporary.name(),Temporary,cx)))
                        .child(button("cancel","Cancel",Cancel,cx)));
                }
                _ => {}
            }
        }
        panel
            .id("accounts-panel")
            .role(Role::Group)
            .aria_label(heading)
            .track_focus(&self.focus)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .items_center()
            .on_key_down(cx.listener(
                |s, e: &KeyDownEvent, w, cx| match e.keystroke.key.as_str() {
                    key if s.screen == Screen::Tasks && s.task_key(key, w, cx) => {},
                    key if s.screen == Screen::List && s.account_key(key, w, cx) => {},
                    _ => match (pressed(&e.keystroke, Area::Accounts, cx), s.screen) {
                        (Some(Command::Cancel), _) => s.act(Cancel, w, cx),
                        // On a button, Enter presses that button.
                        (Some(Command::OpenIssue), Screen::List) => {
                            if s.root.focus_handle(cx).is_focused(w) {
                                s.act(Open, w, cx)
                            }
                        }
                        (Some(Command::OpenIssue), Screen::Form { replace, .. }) if s.writable => {
                            let temporary = s.replaces_temporary(replace);
                            s.act(if temporary { Temporary } else { Connect }, w, cx)
                        }
                        _ => {}
                    }
                },
            ))
            .child(if self.screen == Screen::Tasks { content.size_full().min_h_0() } else { content.flex_none() })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Account, Accounts, Action, Check, Credentials, Page, Profile, Provider, Services, Session,
    };
    use gpui_kit::{
        AppContext, ClipboardItem, Context, TestAppContext, VisualTestContext, Window, base::Root,
        px, size,
    };
    fn fake_account(credentials: Credentials) -> Check<Account> {
        credentials.validate()?;
        if credentials.token == "expired" {
            return Err(crate::accounts::EXPIRED);
        }
        Ok(Account {
            label: "Synthetic".into(),
            id: "123".into(),
            credentials,
            temporary: false,
            limit: Default::default(),
            stop: Default::default(),
        })
    }
    fn inspect(v: &mut VisualTestContext) -> String {
        v.run_until_parked();
        v.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            w.debug_a11y_tree_json().unwrap()
        })
    }
    #[gpui_kit::test]
    fn account_lifecycle(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let accounts = cx.new(|cx| {
                let mut s = Accounts::empty(Profile::unused(), w, cx);
                s.services = Services {
                    load: |_| Err("Keychain unavailable"),
                    save: |_, _| Err("Keychain denied"),
                    verify: fake_account,
                    open: |_, _| {
                        Ok((
                            Session::new(|| Err(crate::accounts::EXPIRED)),
                            Provider::Github,
                            Page::new(419),
                        ))
                    },
                    ..Services::default()
                };
                s
            });
            view = Some(accounts.clone());
            Root::new(accounts, w, cx)
        });
        let mut v = VisualTestContext::from_window(window.into(), cx);
        v.simulate_accessibility_activation();
        let view = view.unwrap();
        macro_rules! update {
            ($f:expr) => {
                v.update(|w, cx| view.update(cx, |s, cx| ($f)(s, w, cx)))
            };
        }
        macro_rules! act {
            ($a:expr) => {{
                update!(|s: &mut Accounts, w, cx| s.act($a, w, cx));
                inspect(&mut v)
            }};
        }
        fn fill(s: &mut Accounts, w: &mut Window, cx: &mut Context<Accounts>) {
            s.scope.update(cx, |i, cx| i.set_value("owner/repo", w, cx));
            s.token
                .update(cx, |i, cx| i.set_value("synthetic-private-secret", w, cx));
        }
        assert!(inspect(&mut v).contains("GitHub"));
        act!(Action::Add(false));
        update!(fill);
        let rendered = inspect(&mut v);
        assert!(rendered.contains("Fine-grained token"));
        assert!(!rendered.contains("synthetic-private-secret"));
        update!(
            |s: &mut Accounts, w: &mut Window, cx: &mut Context<Accounts>| {
                s.act(Action::Connect, w, cx);
                s.act(Action::Cancel, w, cx);
            }
        );
        inspect(&mut v);
        assert!(v.update(|_, cx| view.read(cx).book.entries.is_empty()));
        act!(Action::Add(false));
        update!(fill);
        assert!(act!(Action::Connect).contains("Keychain denied"));
        assert!(act!(Action::Temporary).contains("Synthetic"));
        assert!(v.update(|_, cx| view.read(cx).book.entries[0].temporary));
        assert!(act!(Action::Open).contains("Recover interrupted transfers"));
        v.simulate_keystrokes("secondary-r");
        assert!(inspect(&mut v).contains("Access expired"));
        let form = act!(Action::Reconnect(0));
        assert!(!form.contains("Recover interrupted transfers"));
        assert!(!form.contains("synthetic-private-secret"));
        update!(
            |s: &mut Accounts, w: &mut Window, cx: &mut Context<Accounts>| {
                fill(s, w, cx);
                s.scope.update(cx, |i, cx| i.set_value("other/repo", w, cx));
                s.services.verify = |_| panic!("must reject before verifying");
            }
        );
        assert!(act!(Action::Temporary).contains("original site or repository owner"));
        act!(Action::Cancel);
        act!(Action::Remove(0));
        assert!(act!(Action::Cancel).contains("Synthetic"));
        act!(Action::Remove(0));
        assert!(!act!(Action::Confirm(0)).contains("Synthetic"));
        assert!(act!(Action::Retry).contains("Keychain unavailable"));
        let jira = act!(Action::Add(true));
        assert!(jira.contains("Use for this session"));
        assert!(jira.contains("Scoped"));
        assert!(act!(Action::TokenType).contains("Classic"));
        update!(
            |s: &mut Accounts, w: &mut Window, cx: &mut Context<Accounts>| {
                s.services.verify = fake_account;
                s.scope
                    .update(cx, |i, cx| i.set_value("example.atlassian.net", w, cx));
                s.email
                    .update(cx, |i, cx| i.set_value("test@example.invalid", w, cx));
                s.token
                    .update(cx, |i, cx| i.set_value("synthetic-token", w, cx));
                s.services.save = |_, _| panic!("session-only account must never be saved");
            }
        );
        assert!(act!(Action::Temporary).contains("example.atlassian.net"));
        act!(Action::Add(false));
        update!(fill);
        assert!(act!(Action::Temporary).contains("owner/repo"));
        update!(
            |s: &mut Accounts, w: &mut Window, cx: &mut Context<Accounts>| {
                s.root
                    .update(cx, |i, cx| i.set_value("owner/repo#419", w, cx));
                s.act(Action::Open, w, cx);
                s.act(Action::Cancel, w, cx);
                s.act(Action::Select(0), w, cx);
            }
        );
        let switched = inspect(&mut v);
        assert!(switched.contains("TEAM-123"));
        assert!(!switched.contains("owner/repo#419"));
        assert!(!switched.contains("Recover interrupted transfers"));
        assert!(v.update(|_, cx| view.read(cx).book.entries.len() == 2));
        act!(Action::Remove(0));
        let remaining = act!(Action::Confirm(0));
        assert!(remaining.contains("owner/repo"));
        assert!(!remaining.contains("example.atlassian.net"));
    }

    #[gpui_kit::test]
    fn wrapped_paste_reaches_provider_without_whitespace(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let accounts = cx.new(|cx| {
                let mut s = Accounts::empty(Profile::unused(), w, cx);
                s.services = Services {
                    load: |_| panic!("unexpected load"),
                    save: |_, _| panic!("unexpected save"),
                    verify: |credentials| {
                        assert_eq!(credentials.token, "synthetic-token");
                        fake_account(credentials)
                    },
                    open: |_, issue| {
                        assert_eq!(issue, "owner/repo#419");
                        Ok((
                            Session::new(|| panic!("unexpected request")),
                            Provider::Github,
                            Page::new(419),
                        ))
                    },
                    ..Services::default()
                };
                s
            });
            view = Some(accounts.clone());
            Root::new(accounts, w, cx)
        });
        let mut v = VisualTestContext::from_window(window.into(), cx);
        let view = view.unwrap();
        v.update(|w, cx| {
            view.update(cx, |s, cx| {
                s.act(Action::Add(false), w, cx);
                s.scope.update(cx, |i, cx| i.set_value("owner/repo", w, cx));
                s.token.update(cx, |i, cx| i.focus(w, cx));
            })
        });
        paste(&mut v, "synthetic-\r\ntoken\n");
        v.update(|w, cx| {
            view.update(cx, |s, cx| {
                assert_eq!(s.token.read(cx).value().as_ref(), "synthetic- token ");
                s.act(Action::Temporary, w, cx);
            })
        });
        v.run_until_parked();
        v.update(|_, cx| assert_eq!(view.read(cx).book.entries.len(), 1));
        paste(&mut v, "owner/repo\n#419\n");
        v.update(|w, cx| {
            view.update(cx, |s, cx| {
                assert_eq!(s.root.read(cx).value().as_ref(), "owner/repo #419 ");
                s.act(Action::Open, w, cx);
            })
        });
        v.run_until_parked();
        v.update(|_, cx| assert!(view.read(cx).tree.is_some()));
    }

    fn paste(v: &mut VisualTestContext, text: &str) {
        v.run_until_parked();
        v.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        v.write_to_clipboard(ClipboardItem::new_string(text.into()));
        v.simulate_keystrokes("secondary-v");
    }
}
