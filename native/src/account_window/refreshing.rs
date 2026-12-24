//! Keeps the open trees of one account current.

use super::{workspace::Opened, *};
use crate::{
    accounts::{EXPIRED, OFFLINE},
    desk::{
        freshness::{CHANGED, FAILED, Followed, Freshness, RefreshAsked, UNCHANGED},
        position::Position,
    },
    limits::{age, wait, wait_message},
    live::{guarded, intern_name},
    refresh::Schedule,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, SystemTime},
};

/// How often the app looks at the clock and the network while a tree is open.
const TICK: Duration = Duration::from_secs(1);

const SAVED: &str = "Showing the tree saved on this computer until it updates.";
pub(super) const CLOSED: &str = "Showing the tree from before you closed its tab until it updates.";

pub(super) struct Refreshing {
    tree: EntityId,
    account: Account,
    session: Session,
    /// Session-only accounts save no trees.
    permit: Option<Permit>,
    /// How many title saves had ended when the trees were last saved.
    titles: u64,
    /// When that was.
    titled: Turn,
    schedule: Schedule,
    /// By lowercase issue key, including roots that could not be shown yet and roots whose tab is
    /// closed, because Back can bring those back.
    roots: BTreeMap<String, Root>,
    reading: Option<Reading>,
    /// Roots the person asked to refresh.
    asked: BTreeSet<String>,
    online: bool,
    paused: bool,
    /// The message about roots that could not be shown.
    told: Option<&'static str>,
    _ticks: Task<()>,
    _asks: [Subscription; 2],
}

/// A tree on its way to the disk.
struct Save {
    /// The window's tree, and the root in it.
    from: (EntityId, String),
    permit: Permit,
    page: Page,
    turn: Turn,
    loaded: SystemTime,
    changed: bool,
}

/// Writes trees one at a time, so that a slow disk never holds up more than one thread.
pub(super) struct Saves {
    queue: async_channel::Sender<Save>,
    /// How many are not on the disk yet.
    pub(super) waiting: usize,
}

impl Saves {
    pub(super) fn new(trees: &SavedTrees, cx: &mut Context<Accounts>) -> Self {
        let (queue, saves) = async_channel::unbounded::<Save>();
        let trees = trees.clone();
        cx.spawn(async move |this, cx| {
            while let Ok(save) = saves.recv().await {
                let (trees, from) = (trees.clone(), save.from.clone());
                let write = cx.background_spawn(async move {
                    let Save { permit, page, turn, loaded, changed, .. } = save;
                    guarded(|| trees.put(&permit, &page, turn, loaded, changed))
                });
                let failed = write.await.err();
                let _ = this.update(cx, |s, cx| s.saved(from, failed, cx));
            }
        })
        .detach();
        Self { queue, waiting: 0 }
    }
}

#[derive(Default)]
struct Root {
    /// When the provider sent the tree on screen.
    loaded: Option<SystemTime>,
    /// Why the tree was not kept current since then.
    earlier: Option<&'static str>,
    failed: Option<&'static str>,
    not_saved: Option<&'static str>,
    turn: Turn,
}

/// A read that is under way.
struct Reading {
    root: String,
    turn: Turn,
}

fn update(session: &Session, page: &Page) -> Check<(Page, bool)> {
    let fresh = session
        .read_target(&page.issue(page.root))?
        .keeping_unread_links(page)?;
    let changed = !fresh.same_data(page);
    Ok((fresh, changed))
}

fn list(names: &[String]) -> String {
    match names {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        names => names.join(""),
    }
}

impl Refreshing {
    pub(super) fn new(
        tree: &Entity<Desk>,
        account: Account,
        session: Session,
        trees: &SavedTrees,
        w: &mut Window,
        cx: &mut Context<Accounts>,
    ) -> Self {
        Self {
            tree: tree.entity_id(),
            session,
            permit: trees.permit(&account),
            account,
            titles: tree.read(cx).saves(),
            titled: Turn::default(),
            schedule: Schedule::default(),
            roots: BTreeMap::new(),
            reading: None,
            asked: BTreeSet::new(),
            online: true,
            paused: false,
            told: None,
            _asks: [
                cx.subscribe_in(tree, w, |s, _, _: &RefreshAsked, w, cx| s.refresh_asked(w, cx)),
                cx.subscribe(tree, |s, tree, Followed { page, turn }: &Followed, cx| {
                    let root = page.root_key().to_owned();
                    s.accept(&tree, &root, page, *turn, true, cx);
                }),
            ],
            _ticks: cx.spawn_in(w, async |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    if this.update_in(cx, |s, w, cx| s.tick(w, cx)).is_err() {
                        return;
                    }
                }
            }),
        }
    }

    /// The tree of `root` that is on screen, or appears next, comes from the disk if the provider
    /// sent it at `saved`.
    pub(super) fn expect(&mut self, root: &str, saved: Option<SystemTime>, turn: Turn) {
        self.roots.insert(
            root.to_ascii_lowercase(),
            Root {
                loaded: saved,
                earlier: saved.map(|_| SAVED),
                turn,
                ..Root::default()
            },
        );
    }

    /// Whether what is on screen for `root` is newer than what is asked for at `turn`.
    pub(super) fn is_newer(&self, root: &str, turn: Turn) -> bool {
        let shown = self.roots.get(&root.to_ascii_lowercase());
        self.titled.max(shown.map_or(Turn::default(), |root| root.turn)) > turn
    }

    /// These roots were read at `now`, without success, before any tree was shown.
    pub(super) fn expect_missing(
        &mut self,
        failed: Vec<(String, &'static str)>,
        now: SystemTime,
    ) {
        let names = failed.iter().map(|(root, _)| (root.as_str(), None));
        self.schedule.sync(names, None, now);
        for (root, reason) in &failed {
            self.schedule.finish(root, now, false);
            let root = self.roots.entry(root.to_ascii_lowercase()).or_default();
            root.failed = Some(reason);
        }
    }

    fn freshness(&self, name: &str, root: &Root, now: SystemTime) -> Freshness {
        let provider = self.account.provider_name();
        let until = self.account.limit.until(now);
        let reading = self.reading.as_ref().is_some_and(|reading| reading.root == name);
        let problem = if self.account.limit.signed_out() {
            Some(intern_name(&format!(
                "Your {provider} sign-in expired or was revoked. Choose Reconnect to update this tree."
            )))
        } else if until.is_some() {
            Some(intern_name(&format!(
                "{provider} asked Canopy to slow down."
            )))
        } else if !self.online {
            Some("You're offline. This tree may be out of date.")
        } else if root.failed == Some(OFFLINE) {
            Some(intern_name(&format!(
                "Canopy can't reach {provider}. This tree may be out of date."
            )))
        } else if let Some(reason) = root.failed {
            Some(intern_name(&format!(
                "This tree couldn't be updated. {reason}"
            )))
        } else {
            root.earlier
        };
        let updating = reading || self.asked.contains(name);
        let updating = if updating { " · Updating…" } else { "" };
        let then = root.loaded.unwrap_or(now);
        Freshness {
            age: format!("Updated {}{updating}", age(now, then)),
            problem: problem.or(root.not_saved),
            next: until.map(|until| format!("Next update in {}.", wait(now, until))),
            old: problem.is_some(),
            failed: root.failed.is_some(),
        }
    }
}

impl Accounts {
    pub(super) fn now(&self, cx: &App) -> SystemTime {
        (self.services.now)(cx)
    }

    pub(super) fn tick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (online, now) = ((self.services.online)(), self.now(cx));
        if let Some(r) = &mut self.refreshing {
            if online && !r.online {
                r.schedule.hurry(now);
            }
            r.online = online;
        }
        self.drive(w, cx);
    }

    fn refresh_asked(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let (Some(r), Some(tree)) = (&mut self.refreshing, &self.tree) {
            r.asked.insert(tree.read(cx).active_root().to_ascii_lowercase());
        }
        self.tick(w, cx);
    }

    /// Gives titles that were just saved to the saved trees, and makes every read that began before
    /// this older than what is on screen.
    pub(super) fn keep_titles(&mut self, cx: &App) {
        let (Some(r), Some(tree)) = (&mut self.refreshing, &self.tree) else {
            return;
        };
        let desk = tree.read(cx);
        if r.tree != tree.entity_id()
            || std::mem::replace(&mut r.titles, desk.saves()) == desk.saves()
        {
            return;
        }
        let turn = Turn::next();
        r.titled = turn;
        let mut save = vec![];
        for (name, root) in &r.roots {
            // A tree that waits for an update may be older than its copy on disk.
            if root.earlier.is_none() {
                save.extend(desk.tree(name).cloned().zip(root.loaded));
            }
        }
        for (page, loaded) in save {
            self.save_tree(page, turn, loaded, true);
        }
    }

    /// Starts the next read if one is due and allowed, and shows how current each root is.
    pub(super) fn drive(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.stopping || self.leaves() {
            return;
        }
        let Some(tree) = self.tree.clone() else {
            self.stop_refreshing();
            return;
        };
        self.keep_titles(cx);
        let now = self.now(cx);
        let Some(r) = &mut self.refreshing else {
            return;
        };
        if r.tree != tree.entity_id() {
            self.stop_refreshing();
            return;
        }
        let desk = tree.read(cx);
        let open = desk.roots();
        self.missing
            .retain(|p| !open.iter().any(|root| root.eq_ignore_ascii_case(&p.root)));
        let mut save = vec![];
        for root in &open {
            let state = r.roots.entry(root.to_ascii_lowercase()).or_default();
            if state.loaded.is_none() {
                state.loaded = Some(now);
                save.extend(desk.tree(root).cloned().map(|page| (page, state.turn)));
            }
        }
        let missing = self.missing.iter().map(|p| p.root.to_ascii_lowercase());
        let known: BTreeSet<_> = open
            .iter()
            .map(|root| root.to_ascii_lowercase())
            .chain(missing)
            .collect();
        for (name, root) in &mut r.roots {
            if !known.contains(name) {
                root.earlier = root.earlier.or(Some(CLOSED));
            }
        }
        r.asked.retain(|root| known.contains(root));
        for root in &known {
            r.roots.entry(root.clone()).or_default();
        }

        let limited = r.account.limit.until(now);
        if r.paused && limited.is_none() {
            r.schedule.hurry(now);
        }
        r.paused = limited.is_some();
        r.schedule.sync(
            known.iter().map(|name| {
                let root = &r.roots[name];
                (name.as_str(), root.loaded.filter(|_| root.earlier.is_none()))
            }),
            w.is_window_active().then_some(desk.active_root()),
            now,
        );
        let mut start = None;
        if let Some(until) = limited {
            for root in std::mem::take(&mut r.asked) {
                let message = wait_message(r.account.provider_name(), now, until);
                tree.update(cx, |t, cx| t.announce(&root, message, cx));
            }
        } else if r.reading.is_none() && !desk.holds_tree() {
            let automatic = r.online && !r.account.limit.signed_out();
            start = r
                .asked
                .first()
                .cloned()
                .or_else(|| automatic.then(|| r.schedule.next(now)).flatten());
        }
        for (page, turn) in save {
            self.save_tree(page, turn, now, true);
        }
        if let Some(root) = start {
            self.start_reading(root, &tree, w, cx);
        }
        self.show_freshness(&tree, now, cx);
    }

    fn start_reading(
        &mut self,
        root: String,
        tree: &Entity<Desk>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = self.source();
        let Some(r) = &mut self.refreshing else {
            return;
        };
        let desk = tree.read(cx);
        r.reading = Some(Reading {
            root: root.clone(),
            turn: Turn::next(),
        });
        let page = desk.tree(&root).cloned();
        let name = self.missing.iter().find(|p| p.root.eq_ignore_ascii_case(&root));
        let name = name.map_or_else(|| root.clone(), |p| p.root.clone());
        let (session, account) = (r.session.clone(), r.account.clone());
        let read = cx.background_spawn(async move {
            guarded(|| match page {
                Some(page) => update(&session, &page),
                None => source.read(&account, &name).map(|opened| (opened.page, true)),
            })
        });
        let tree = tree.downgrade();
        cx.spawn_in(w, async move |this, cx| {
            let result = read.await;
            let _ = this.update_in(cx, |s, w, cx| {
                if let Some(tree) = tree.upgrade() {
                    s.arrived(&tree, root, result, w, cx)
                }
            });
        })
        .detach();
    }

    fn arrived(
        &mut self,
        tree: &Entity<Desk>,
        root: String,
        result: Check<(Page, bool)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tree.as_ref() != Some(tree) {
            return;
        }
        self.keep_titles(cx);
        let now = self.now(cx);
        let Some(r) = &mut self.refreshing else {
            return;
        };
        let Some(Reading { turn, .. }) = r.reading.take() else {
            return;
        };
        let desk = tree.read(cx);
        // The answer may be older than what the person is typing over or has just saved, or than
        // what a command found.
        if desk.holds_tree() || r.is_newer(&root, turn) {
            r.schedule.again(&root, now);
            self.drive(w, cx);
            return;
        }
        let asked = r.asked.remove(&root);
        match result {
            Err(reason) => {
                r.schedule.finish(&root, now, false);
                r.roots.entry(root.clone()).or_default().failed = Some(reason);
                let shown = desk.tree(&root).is_some();
                tree.update(cx, |t, cx| {
                    t.retract(&root, &[FAILED], cx);
                    if asked && shown {
                        t.announce(&root, FAILED, cx);
                    }
                });
            }
            Ok((page, changed)) => {
                self.accept(tree, &root, &page, turn, changed, cx);
                if asked {
                    let message = if changed { CHANGED } else { UNCHANGED };
                    tree.update(cx, |t, cx| t.announce(&root, message, cx));
                }
            }
        }
        self.tell_missing();
        self.drive(w, cx);
        cx.notify();
    }

    /// Takes in a tree of `root` that the provider just sent, and saves it, unless there is a newer
    /// one. Every tree that arrives after the first goes through here.
    pub(super) fn accept(
        &mut self,
        tree: &Entity<Desk>,
        root: &str,
        page: &Page,
        turn: Turn,
        changed: bool,
        cx: &mut Context<Self>,
    ) {
        self.keep_titles(cx);
        let now = self.now(cx);
        let Some(r) = &mut self.refreshing else {
            return;
        };
        if r.is_newer(root, turn) {
            return;
        }
        r.schedule.finish(root, now, true);
        let state = r.roots.entry(root.to_ascii_lowercase()).or_default();
        *state = Root {
            loaded: Some(now),
            not_saved: state.not_saved,
            turn,
            ..Root::default()
        };
        if !self.return_missing(tree, root, page, cx) {
            tree.update(cx, |t, cx| {
                if changed {
                    t.receive(page, cx);
                }
                let still_true: &[_] = if changed { &[] } else { &[UNCHANGED, CHANGED] };
                t.retract(root, still_true, cx);
            });
        }
        self.save_tree(page.clone(), turn, now, changed);
    }

    /// Takes in a saved tree of `root` that was found after the first ones.
    pub(super) fn accept_saved(
        &mut self,
        tree: &Entity<Desk>,
        root: &str,
        opened: &Opened,
        cx: &mut Context<Self>,
    ) {
        if let Some(r) = &mut self.refreshing {
            r.expect(root, opened.saved, opened.turn);
        }
        self.return_missing(tree, root, &opened.page, cx);
    }

    /// Gives a tab that had no tree until now its place back. Returns false if `root` has no such
    /// tab.
    fn return_missing(
        &mut self,
        tree: &Entity<Desk>,
        root: &str,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> bool {
        let waiting = |p: &Position| p.root.eq_ignore_ascii_case(root);
        let Some(ix) = self.missing.iter().position(waiting) else {
            return false;
        };
        let position = self.missing.remove(ix);
        let order = self.order.clone();
        tree.update(cx, |t, cx| t.add_tab(page.clone(), position, &order, cx));
        true
    }

    /// Forgets the tree that was kept current, and takes back what was said about its roots.
    pub(super) fn stop_refreshing(&mut self) {
        if let Some(told) = self.refreshing.take().and_then(|r| r.told) {
            self.problem = without(self.problem, told);
        }
    }

    /// Names the saved roots that have no tree to show.
    pub(super) fn tell_missing(&mut self) {
        let Some(r) = &mut self.refreshing else {
            return;
        };
        let mut reason = "";
        let names: Vec<_> = self
            .missing
            .iter()
            .filter(|p| {
                let root = r.roots.get(&p.root.to_ascii_lowercase());
                let failed = root.and_then(|root| root.failed);
                reason = failed.unwrap_or(reason);
                failed.is_some()
            })
            .map(|p| p.root.clone())
            .collect();
        let message = (!names.is_empty()).then(|| {
            let names = list(&names);
            intern_name(&if r.account.limit.signed_out() {
                format!("{names} couldn't be opened. {EXPIRED}")
            } else if reason == OFFLINE {
                let provider = r.account.provider_name();
                format!("{names} couldn't be opened. Canopy can't reach {provider} and will keep trying.")
            } else {
                format!("{names} couldn't be opened. {reason} Canopy will keep trying.")
            })
        });
        if let Some(told) = r.told.filter(|told| Some(*told) != message) {
            self.problem = without(self.problem, told);
        }
        if let Some(message) = message {
            self.problem = also(self.problem, message);
        }
        r.told = message;
    }

    fn save_tree(&mut self, page: Page, turn: Turn, loaded: SystemTime, changed: bool) {
        let Some((r, permit)) = self.refreshing.as_ref().and_then(|r| Some((r, r.permit.clone()?)))
        else {
            return;
        };
        let save = Save {
            from: (r.tree, page.root_key().to_ascii_lowercase()),
            permit,
            page,
            turn,
            loaded,
            changed,
        };
        if self.saves.queue.try_send(save).is_ok() {
            self.saves.waiting += 1;
        }
    }

    /// A save ended, and why it failed if it did.
    fn saved(
        &mut self,
        (tree, root): (EntityId, String),
        failed: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        self.saves.waiting -= 1;
        // Quitting may wait for this one.
        cx.notify();
        let now = self.now(cx);
        if let Some(r) = self.refreshing.as_mut().filter(|r| r.tree == tree)
            && let Some(root) = r.roots.get_mut(&root)
        {
            root.not_saved = failed;
            if let Some(tree) = self.tree.clone() {
                self.show_freshness(&tree, now, cx);
            }
        }
    }

    fn show_freshness(&self, tree: &Entity<Desk>, now: SystemTime, cx: &mut Context<Self>) {
        if let Some(r) = &self.refreshing {
            let roots = r.roots.iter().filter(|(_, root)| root.loaded.is_some());
            let all: Vec<_> = roots
                .map(|(name, root)| (name.clone(), r.freshness(name, root, now)))
                .collect();
            tree.update(cx, |t, cx| t.show_freshness(all, cx));
        }
    }
}

#[cfg(test)]
#[path = "refreshing_tests.rs"]
mod tests;
