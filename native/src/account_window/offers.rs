//! What a person can do in the window around a tree, for its keys and for the list of commands.

use super::{importing::Do, *};
use crate::{
    commands::{Command, Group, Plan},
    palette::{Contents, Entry, Run},
};

const BUSY: &str = "Wait until this has finished, or cancel it.";
pub(super) const EDITING: &str = "Finish editing before leaving this tree.";

impl Accounts {
    /// What `command` would do now, or nothing if this screen doesn't have it.
    pub(super) fn plan(&self, command: Command, cx: &App) -> Option<Plan<Action>> {
        let plan = match &self.tree {
            Some(tree) => {
                let editing = tree.read(cx).editing();
                self.tree_plan(command, cx)?.unless(editing, EDITING)
            }
            None => self.list_plan(command, cx)?,
        };
        let waits = self.pending && !matches!(command, Command::Cancel | Command::LeaveTree);
        Some(plan.unless(waits, BUSY))
    }

    fn tree_plan(&self, command: Command, cx: &App) -> Option<Plan<Action>> {
        let account = &self.book.entries[self.selected?];
        let lasting = !account.temporary;
        Some(match command {
            Command::LeaveTree => Plan::to(Action::Cancel),
            Command::LeaveUnsaved if self.unsaved => Plan::to(Action::LeaveUnsaved),
            Command::Reconnect => Plan::to(Action::Reconnect(self.selected?)),
            Command::SaveView if lasting => Plan::to(Action::NameView),
            Command::SaveName if self.naming => Plan::to(Action::SaveView),
            Command::CancelName if self.naming => Plan::to(Action::CancelView),
            Command::Roots => Plan::to(Action::Roots),
            Command::Pin => Plan::to(Action::Pin)
                .named(self.pin_name(self.tree.as_ref()?.read(cx).active_root()))
                .unless(!lasting, roots::UNPINNED),
            Command::ReopenTab => {
                let closed = self.last_closed(cx);
                let plan = Plan::to(Action::Reopen).unless(closed.is_none(), roots::NONE_CLOSED);
                match closed {
                    Some(tab) => plan.named(format!("Reopen {}", tab.root)),
                    None => plan,
                }
            }
            _ => return None,
        })
    }

    fn list_plan(&self, command: Command, cx: &App) -> Option<Plan<Action>> {
        // While it waits, the screen has nothing but this.
        if self.pending {
            let waits = !matches!(self.screen, Screen::Saving | Screen::Loading);
            return (waits && command == Command::Cancel).then(|| Plan::to(Action::Cancel));
        }
        let chosen = self.selected.map(|i| (i, &self.book.entries[i]));
        Some(match (self.screen, command) {
            (Screen::Tasks, Command::Refresh) => Plan::to(Action::Tasks),
            (Screen::Tasks, Command::LeaveTree) => Plan::to(Action::Cancel),
            (Screen::List, Command::AddGithub) => Plan::to(Action::Add(false)),
            (Screen::List, Command::AddJira) => Plan::to(Action::Add(true)),
            (Screen::List, Command::AllTasks) => {
                self.book.entries.iter().find(|a| !a.temporary)?;
                Plan::to(Action::Tasks)
            }
            (Screen::List, Command::Import) => Plan::to(Action::Import(Do::Look)),
            (Screen::List, Command::UndoImport) if self.can_undo_import() => {
                Plan::to(Action::Import(Do::AskUndo))
            }
            (Screen::List, Command::Retry) if !self.writable => Plan::to(Action::Retry),
            (Screen::List, Command::Resume) => {
                let tabs = self.store.get(chosen?.1)?.tab_count()?;
                Plan::to(Action::Resume).about(tabs)
            }
            (Screen::List, Command::OpenIssue) => {
                chosen?;
                let typed = without_whitespace(&self.root.read(cx).value());
                Plan::to(Action::Open)
                    .about(typed.clone())
                    .unless(typed.is_empty(), "Type an issue key or URL first.")
            }
            (Screen::List, Command::Reconnect) => Plan::to(Action::Reconnect(chosen?.0)),
            (Screen::List, Command::Disconnect) => Plan::to(Action::Remove(chosen?.0)),
            (Screen::SaveFailed, Command::Temporary) => {
                self.fallback.as_ref()?;
                Plan::to(Action::Temporary)
            }
            (Screen::SaveFailed, Command::Retry) => {
                Plan::to(Action::Retry).named("Reload accounts")
            }
            (Screen::Confirm(i), Command::ConfirmDisconnect) => Plan::to(Action::Confirm(i)),
            (Screen::Form { replace, .. }, Command::Connect) => {
                if !self.writable || self.replaces_temporary(replace) {
                    return None;
                }
                let plan = Plan::to(Action::Connect);
                match replace {
                    Some(_) => plan.named(Command::Reconnect.name()),
                    None => plan,
                }
            }
            (Screen::Form { replace, .. }, Command::Temporary)
                if replace.is_none() || self.replaces_temporary(replace) =>
            {
                Plan::to(Action::Temporary)
            }
            (Screen::Form { jira: true, .. }, Command::TokenType) => {
                Plan::to(Action::TokenType).named(self.token_type())
            }
            (Screen::Import, _) => self.import_plan(command)?,
            (
                Screen::SaveFailed | Screen::Confirm(_) | Screen::Form { .. },
                Command::Cancel,
            ) => Plan::to(Action::Cancel),
            _ => return None,
        })
    }

    pub(super) fn token_type(&self) -> &'static str {
        if self.scoped {
            "Scoped  ·  switch to classic"
        } else {
            "Classic  ·  switch to scoped"
        }
    }

    /// Whether the form is for an account that lasts until the app closes.
    pub(super) fn replaces_temporary(&self, replace: Option<usize>) -> bool {
        replace.is_some_and(|i| self.book.entries[i].temporary)
    }

    /// Everything to choose on this screen, or nothing while the app is on its way out.
    pub(super) fn offers(&self, cx: &mut Context<Self>) -> Option<Contents> {
        if self.leaving.is_some() {
            return None;
        }
        let mut contents = match &self.tree {
            Some(tree) => tree.update(cx, |tree, cx| tree.offers(cx)),
            None => Contents {
                entries: settings::offers(cx),
                trees: vec![],
                open: Rc::new(|_, _, _, _| {}),
                held: None,
                close_menus: Rc::new(|_, _| {}),
            },
        };
        let view = cx.weak_entity();
        contents.close_menus = Rc::new(move |w, cx| {
            let _ = view.update(cx, |s, cx| s.close_menus(w, cx));
        });
        let entries = &mut contents.entries;
        for &command in Command::ALL {
            let Some(plan) = self.plan(command, cx) else {
                continue;
            };
            let run = Self::later(cx, move |s, cx| s.plan(command, cx)?.act);
            let shown = command == Command::Roots && self.roots_open;
            entries.push(Entry::command(command, &plan, run).shown(shown));
        }
        self.offer_saved(entries, cx);
        if self.tree.is_none() {
            self.offer_accounts(entries, cx);
        }
        let quit: Plan<()> = Plan::to(());
        entries.push(Entry::command(
            Command::Quit,
            &quit,
            Rc::new(|w, cx| w.dispatch_action(Box::new(leaving::Quit), cx)),
        ));
        Some(contents)
    }

    /// Closes the menus over a tree. The tree gets the focus, which was in one of them.
    fn close_menus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(tree) = &self.tree else { return };
        let roots = std::mem::take(&mut self.roots_open);
        tree.update(cx, |tree, cx| tree.close_menu(roots, w, cx));
        cx.notify();
    }

    /// Does what `find` comes up with when it's chosen. By then the lists may have changed.
    fn later(
        cx: &Context<Self>,
        find: impl Fn(&Self, &App) -> Option<Action> + 'static,
    ) -> Run {
        let view = cx.weak_entity();
        Rc::new(move |w, cx| {
            let _ = view.update(cx, |s, cx| {
                if let Some(action) = find(s, cx) {
                    s.act(action, w, cx)
                }
            });
        })
    }

    /// The roots and views saved for this account.
    fn offer_saved(&self, entries: &mut Vec<Entry>, cx: &Context<Self>) {
        let tree = self.tree.as_ref().map(|tree| tree.read(cx));
        if tree.is_none() && (self.pending || self.screen != Screen::List) {
            return;
        }
        let blocked = if tree.is_some_and(|tree| tree.editing()) {
            Some(EDITING)
        } else {
            self.pending.then_some(BUSY)
        };
        let mut add = |entry: Entry| entries.push(entry.blocked(blocked));
        let has_tab = |root: &str| tree.is_some_and(|tree| tree.has_root(root));
        for root in self.pinned() {
            let place = |s: &Self, root: &String| s.pinned().iter().position(|pin| pin == root);
            let pin = root.clone();
            let unpin = Self::later(cx, move |s, _| Some(Action::Unpin(place(s, &pin)?)));
            add(Entry::new(Group::Pinned, format!("Unpin {root}"), unpin).quiet());
            if !has_tab(root) {
                let pin = root.clone();
                let open = Self::later(cx, move |s, _| Some(Action::Pinned(place(s, &pin)?)));
                add(Entry::new(Group::Pinned, root, open).key(root));
            }
        }
        for root in self.recent(cx) {
            if has_tab(&root) || self.pinned().contains(&root) {
                continue;
            }
            let sought = root.clone();
            let open = Self::later(cx, move |s, cx| {
                let ix = s.recent(cx).iter().position(|root| *root == sought)?;
                Some(Action::Recent(ix))
            });
            add(Entry::new(Group::Recent, &root, open).key(&root));
        }
        let Some(saved) = self.selected.and_then(|i| self.store.get(&self.book.entries[i])) else {
            return;
        };
        for (name, about) in saved.views() {
            let place = |s: &Self, name: &str| {
                let saved = s.store.get(&s.book.entries[s.selected?])?;
                saved.views().position(|(view, _)| view == name)
            };
            let view = name.to_owned();
            let open = Self::later(cx, move |s, _| Some(Action::View(place(s, &view)?)));
            add(Entry::new(Group::SavedViews, name, open).about(about));
            if tree.is_none() {
                let view = name.to_owned();
                let forget = Self::later(cx, move |s, _| Some(Action::Forget(place(s, &view)?)));
                add(Entry::new(Group::SavedViews, format!("Remove view {name}"), forget).quiet());
            }
        }
    }

    /// The accounts, or the tasks found in them.
    fn offer_accounts(&self, entries: &mut Vec<Entry>, cx: &Context<Self>) {
        if self.pending {
            return;
        }
        match self.screen {
            Screen::List => {
                for (i, account) in self.book.entries.iter().enumerate() {
                    // Two accounts can look alike.
                    let sought = account.name();
                    let select = Self::later(cx, move |s, _| {
                        let accounts = &mut s.book.entries.iter();
                        let ix = accounts.position(|account| account.name() == sought)?;
                        Some(Action::Select(ix))
                    });
                    let on = self.selected == Some(i);
                    let entry = Entry::new(Group::Accounts, account_label(account), select);
                    entries.push(entry.id(account.name()).on(on));
                }
            }
            Screen::Tasks => {
                for task in &self.tasks {
                    let sought = task.id();
                    let id = sought.clone();
                    let open = Self::later(cx, move |s, _| {
                        let ix = s.tasks.iter().position(|task| task.id() == sought)?;
                        Some(Action::Task(ix))
                    });
                    let entry = Entry::new(Group::Tasks, task.label.trim(), open);
                    entries.push(entry.id(id).key(&task.key).quiet());
                }
            }
            _ => {}
        }
    }
}
