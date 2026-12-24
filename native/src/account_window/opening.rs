//! Opening what a terminal asked for.

use super::{workspace::load, *};
use crate::{
    desk::position::{Goal, Position},
    handoff::{self, LIFETIME, REFUSED, Refused, Target},
    instance::{Answer, Request},
};
use std::time::Instant;

/// Something that happened outside the window.
pub enum Event {
    Launch(Request),
    Stop,
}

pub(super) const OPENING: &str = "Opening the issue or view from your command…";

impl Accounts {
    /// Acts on this launch's own arguments, then on `events` for as long as the window is open.
    pub(crate) fn listen(
        &mut self,
        arguments: Vec<String>,
        events: async_channel::Receiver<Event>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.admit(&arguments, w, cx).is_err() {
            eprintln!("{REFUSED}");
        }
        cx.spawn_in(w, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let handled = this.update_in(cx, |s, w, cx| match event {
                    Event::Launch(request) => s.launched(request, w, cx),
                    Event::Stop => s.stop(w, cx),
                });
                if handled.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn launched(&mut self, mut request: Request, w: &mut Window, cx: &mut Context<Self>) {
        if !request.waiting() {
            return;
        }
        if self.stopping
            || self.leaves()
            || self.leaving == Some(leaving::Leaving::Waiting)
        {
            request.answer(Answer::Closing);
            return;
        }
        cx.activate(true);
        w.activate_window();
        settings::close(w, cx);
        palette::close(w, cx);
        let answer = match self.admit(&request.arguments, w, cx) {
            Ok(()) => Answer::Shown,
            Err(Refused) => Answer::Refused,
        };
        request.answer(answer);
        self.advance(w, cx);
    }

    fn admit(
        &mut self,
        arguments: &[String],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), Refused> {
        let now = cx.background_executor().now();
        if let Err(refused) = self.commands.receive(arguments, now) {
            self.refuse(cx);
            return Err(refused);
        }
        cx.spawn_in(w, async |this, cx| {
            cx.background_executor().timer(LIFETIME).await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.expire(cx.background_executor().now(), w, cx)
            });
        })
        .detach();
        Ok(())
    }

    fn expire(&mut self, now: Instant, w: &mut Window, cx: &mut Context<Self>) {
        let (expired, opening) = self.commands.expire(now);
        if opening {
            self.pending = false;
            self.generation += 1;
        }
        if expired > 0 {
            self.refuse(cx);
        }
        self.advance(w, cx);
    }

    fn refuse(&mut self, cx: &mut Context<Self>) {
        self.problem = also(self.problem, REFUSED);
        cx.notify();
    }

    /// Whether a command is being read from the provider.
    pub(super) fn opening(&self) -> bool {
        self.pending && self.commands.opening()
    }

    /// Whether the person is in the middle of something that opening a tree would interrupt.
    fn occupied(&self, cx: &App) -> bool {
        self.naming
            || self.leaving.is_some()
            || !matches!(self.screen, Screen::List | Screen::Tasks)
            || self.tree.as_ref().is_some_and(|t| t.read(cx).editing())
    }

    /// Opens waiting commands in order, once nothing else is using the window.
    pub(super) fn advance(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        // Cancel ends a load without telling the queue.
        self.commands.finish();
        while !self.occupied(cx) {
            let Some(target) = self.commands.next() else {
                return;
            };
            match self.open_target(&target, w, cx) {
                Some(true) => self.opened(true, cx),
                Some(false) => self.opened(false, cx),
                None => return,
            }
        }
    }

    fn opened(&mut self, found: bool, cx: &mut Context<Self>) {
        self.commands.finish();
        if !found {
            self.refuse(cx);
        }
        cx.notify();
    }

    /// Whether something the person started during a load has to end first.
    fn postponed(&mut self, cx: &App) -> bool {
        let occupied = self.occupied(cx);
        if occupied {
            self.commands.postpone();
        }
        occupied
    }

    /// The one account a command names, with a root the person has opened before.
    fn locate(&self, target: &Target, cx: &App) -> Option<(usize, String, Goal)> {
        let saved = self.book.entries.iter().enumerate();
        match target {
            Target::View(name) => {
                let mut found = saved.filter_map(|(i, a)| Some((i, self.store.view(a, name)?)));
                let (i, view) = found.next()?;
                found
                    .next()
                    .is_none()
                    .then(|| (i, view.root.clone(), view.goal()))
            }
            Target::Issue {
                connection,
                provider,
                host,
                root,
                key,
            } => {
                let mut found = saved.filter(|(_, a)| {
                    let c = &a.credentials;
                    let site = if c.provider == "jira" {
                        c.site.as_str()
                    } else {
                        "github.com"
                    };
                    handoff::connection(a) == *connection
                        && c.provider == *provider
                        && site.eq_ignore_ascii_case(host)
                });
                let (i, a) = found.next()?;
                if found.next().is_some() {
                    return None;
                }
                let on_screen = self.selected == Some(i)
                    && self
                        .tree
                        .as_ref()
                        .is_some_and(|t| t.read(cx).has_root(root));
                let known = on_screen || self.store.roots(a).any(|r| r.eq_ignore_ascii_case(root));
                known.then(|| (i, root.clone(), Goal::Issue(key.clone())))
            }
        }
    }

    /// Returns whether the target is now open, or nothing if that takes a read from the provider.
    fn open_target(
        &mut self,
        target: &Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        self.problem = without(self.problem, REFUSED);
        let Some((i, root, goal)) = self.locate(target, cx) else {
            return Some(false);
        };
        let account = self.book.entries[i].clone();
        let source = self.source();
        let sought = goal.clone();
        let fits = move |page: &Page| sought.is_in(page);
        let current = self.tree.clone().filter(|_| self.selected == Some(i));
        if let Some(tree) = current {
            let open = tree.read(cx).tree(&root).cloned();
            if open.is_some() && tree.update(cx, |t, cx| t.show(&root, &goal, None, w, cx)) {
                return Some(true);
            }
            self.keep_titles(cx);
            let (read, began) = (root.clone(), Turn::next());
            self.run(
                w,
                cx,
                // The open tree may be from before the issue was there.
                move || match &open {
                    Some(open) => source.reread(&account, open),
                    None => source.find(&account, &read, fits),
                },
                move |s, result, w, cx| {
                    if s.postponed(cx) {
                        return;
                    }
                    // A title was saved or the tree was updated in the meantime, so look again.
                    s.keep_titles(cx);
                    if s.refreshing.as_ref().is_some_and(|r| r.is_newer(&root, began)) {
                        s.commands.postpone();
                        return;
                    }
                    let found = s.tree.as_ref() == Some(&tree)
                        && result.is_ok_and(|opened| {
                            if opened.saved.is_none() {
                                s.accept(&tree, &root, &opened.page, opened.turn, true, cx);
                            } else {
                                s.accept_saved(&tree, &root, &opened, cx);
                            }
                            tree.update(cx, |t, cx| t.show(&root, &goal, Some(opened.page), w, cx))
                        });
                    s.opened(found, cx);
                },
            );
            return None;
        }
        let workspace = self.store.get(&account).cloned().unwrap_or_default();
        self.run(
            w,
            cx,
            move || load(account, workspace, Some((root, None)), fits, &source),
            move |s, result, w, cx| {
                if s.postponed(cx) {
                    return;
                }
                let found = result.is_ok_and(|loaded| s.replace_tree(i, loaded, &goal, w, cx));
                s.opened(found, cx);
            },
        );
        None
    }

    fn replace_tree(
        &mut self,
        i: usize,
        mut loaded: workspace::Loaded,
        goal: &Goal,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let first = &mut loaded.tabs[0];
        let page = &first.opened.page;
        if !goal.is_in(page) {
            return false;
        }
        let root = page.issue(page.root).key;
        // A tree without a position opens with the details of its root.
        first
            .position
            .get_or_insert_with(|| Position::filtered(root.clone(), String::new()));
        // The tree on screen goes away, so its tabs have to be saved first.
        if let Err(e) = self.checkpoint(cx) {
            self.problem = also(self.problem, e);
            return false;
        }
        self.unsaved = false;
        self.show_workspace(i, loaded, w, cx);
        let tree = self.tree.clone().unwrap();
        tree.update(cx, |t, cx| t.show(&root, goal, None, w, cx))
    }
}

#[cfg(test)]
#[path = "opening_tests.rs"]
mod tests;
