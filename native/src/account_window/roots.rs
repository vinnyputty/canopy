//! Pinned, recent and closed roots of one account.

use super::*;
use crate::{
    account_roots::NOT_SELECTED,
    accounts::{DENIED, GONE},
    desk::position::{Ask, Goal, Position},
    limits::wait_message,
    live::intern_name,
};
use gpui_kit::component::{
    Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    popover::Popover,
};

pub(super) const UNPINNED: &str = "Session-only accounts don't keep pinned roots.";
pub(super) const NONE_CLOSED: &str = "No closed tab to reopen.";

/// A choice with its shortcut.
fn with_keys(name: &str, command: Command) -> String {
    let keys = command.shortcut().map(|keys| keys.shown).unwrap_or_default();
    format!("{name}   {keys}")
}

fn heading(l: Look, name: &'static str) -> Stateful<Div> {
    label(l, name)
        .pt(u(4.))
        .id(name)
        .role(Role::Label)
        .aria_label(name)
}

fn is(root: &str) -> impl Fn(&String) -> bool {
    move |other| other.eq_ignore_ascii_case(root)
}

impl Accounts {
    pub(super) fn answer(&mut self, ask: Ask, w: &mut Window, cx: &mut Context<Self>) {
        let action = match ask {
            Ask::Pin => Action::Pin,
            Ask::Roots => Action::Roots,
            Ask::Reopen => Action::Reopen,
        };
        self.act(action, w, cx)
    }

    /// Why a tree of `account` didn't open, or how long the provider asked to wait.
    pub(super) fn why(&self, account: &Account, problem: &'static str, cx: &App) -> &'static str {
        let now = self.now(cx);
        account.limit.until(now).map_or(problem, |until| {
            wait_message(account.provider_name(), now, until)
        })
    }

    pub(super) fn pinned(&self) -> &[String] {
        self.selected
            .and_then(|i| self.store.get(&self.book.entries[i]))
            .map(|ws| ws.pinned.as_slice())
            .unwrap_or_default()
    }

    /// The roots shown before the one on screen, newest first.
    pub(super) fn recent(&self, cx: &App) -> Vec<String> {
        match &self.tree {
            Some(tree) => {
                let tree = tree.read(cx);
                let shown = tree.active_root();
                let others = tree.recent.iter().filter(|root| !is(shown)(root));
                others.cloned().collect()
            }
            None => self
                .selected
                .and_then(|i| self.store.get(&self.book.entries[i]))
                .map(|ws| ws.recent.clone())
                .unwrap_or_default(),
        }
    }

    /// The tab to open again. Roots that have a tab now are passed over.
    pub(super) fn last_closed(&self, cx: &App) -> Option<Position> {
        let tree = self.tree.as_ref()?.read(cx);
        tree.closed.iter().find(|tab| !tree.has_root(&tab.root)).cloned()
    }

    /// The words that pin `root`, or unpin it.
    pub(super) fn pin_name(&self, root: &str) -> String {
        let pinned = self.pinned().iter().any(is(root));
        format!("{} {root}", if pinned { "Unpin" } else { Command::Pin.name() })
    }

    fn change_pins(&mut self, change: impl FnOnce(&mut Vec<String>) -> String) {
        let Some(i) = self.selected else { return };
        let account = &self.book.entries[i];
        if account.temporary {
            self.problem = Some(UNPINNED);
            return;
        }
        let mut workspace = self.store.latest(account);
        let done = change(&mut workspace.pinned);
        self.problem = Some(match self.store.put(account, Some(workspace)) {
            Ok(()) => intern_name(&done),
            Err(e) => e,
        });
    }

    pub(super) fn roots_action(
        &mut self,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            Action::Roots if self.tree.is_some() => {
                self.roots_open = !self.roots_open;
                if self.roots_open {
                    self.roots.rewind();
                }
            }
            Action::Pin => {
                let Some(tree) = &self.tree else { return };
                let root = tree.read(cx).active_root().to_owned();
                self.change_pins(|pins| {
                    let before = pins.len();
                    pins.retain(|pin| !is(&root)(pin));
                    if pins.len() < before {
                        return format!("{root} unpinned.");
                    }
                    let done = format!("{root} pinned.");
                    pins.push(root);
                    done
                });
            }
            Action::Unpin(ix) if ix < self.pinned().len() => {
                self.change_pins(|pins| format!("{} unpinned.", pins.remove(ix)))
            }
            Action::Pinned(ix) => {
                if let Some(root) = self.pinned().get(ix).cloned() {
                    self.open_root(root, None, w, cx);
                }
            }
            Action::Recent(ix) => {
                if let Some(root) = self.recent(cx).get(ix).cloned() {
                    self.open_root(root, None, w, cx);
                }
            }
            Action::Reopen => match self.last_closed(cx) {
                Some(tab) => self.open_root(tab.root, None, w, cx),
                None => self.problem = Some(NONE_CLOSED),
            },
            _ => {}
        }
    }

    /// Opens a root of the selected account where the person left it, or at `goal`.
    pub(super) fn open_root(
        &mut self,
        root: String,
        goal: Option<Goal>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(i) = self.selected else { return };
        let Some(tree) = self.tree.clone() else {
            self.open_workspace(i, Some((root, None)), w, cx);
            return;
        };
        if tree.read(cx).has_root(&root) {
            tree.update(cx, |t, cx| match &goal {
                Some(goal) => drop(t.show(&root, goal, None, w, cx)),
                None => t.switch_to(&root, w, cx),
            });
            return;
        }
        let account = self.book.entries[i].clone();
        let source = self.source();
        let (reader, read) = (account.clone(), root.clone());
        self.keep_titles(cx);
        let began = Turn::next();
        self.run(
            w,
            cx,
            move || source.find(&reader, &read, |_| true),
            move |s, result, w, cx| {
                if tree.read(cx).editing() {
                    s.problem = Some(intern_name(&format!(
                        "{root} was not opened because you are editing. Finish, then open it again."
                    )));
                    return;
                }
                // A title was saved in the meantime, so the answer may be older.
                s.keep_titles(cx);
                if s.refreshing.as_ref().is_some_and(|r| r.is_newer(&root, began)) {
                    s.open_root(root, goal, w, cx);
                    return;
                }
                match result {
                    Ok(opened) => {
                        if opened.saved.is_none() {
                            s.accept(&tree, &root, &opened.page, opened.turn, true, cx);
                        } else {
                            s.accept_saved(&tree, &root, &opened, cx);
                        }
                        tree.update(cx, |t, cx| {
                            if let Some(goal) = &goal {
                                t.show(&root, goal, Some(opened.page), w, cx);
                                return;
                            }
                            if t.has_root(&root) {
                                return t.switch_to(&root, w, cx);
                            }
                            t.reopen(&root, opened.page, w, cx)
                        });
                    }
                    Err(e) => {
                        let why = s.why(&account, e, cx);
                        s.problem =
                            Some(intern_name(&format!("{root} couldn't be opened. {why}")));
                        let refused = [DENIED, GONE, NOT_SELECTED].contains(&e);
                        if !refused || account.limit.until(s.now(cx)).is_some() {
                            return;
                        }
                        // The next try gets the tab closed before this one.
                        tree.update(cx, |t, _| {
                            if let Some(ix) = t.closed.iter().position(|tab| is(&root)(&tab.root)) {
                                let tab = t.closed.remove(ix);
                                t.closed.push(tab);
                            }
                        });
                    }
                }
            },
        );
    }

    fn root_button(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        spoken: impl Into<SharedString>,
        action: Action,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .ghost()
            .small()
            .label(name)
            .accessibility_label(spoken)
            .on_click(cx.listener(move |s, _, w, cx| s.act(action, w, cx)))
    }

    fn pin_row(&self, ix: usize, root: &str, cx: &mut Context<Self>) -> Div {
        row()
            .child(self.root_button(
                ("pinned", ix),
                root.to_owned(),
                format!("Open {root}"),
                Action::Pinned(ix),
                cx,
            ))
            .child(self.root_button(
                ("unpin", ix),
                "Unpin",
                format!("Unpin {root}"),
                Action::Unpin(ix),
                cx,
            ))
    }

    /// The menu above a tree.
    pub(super) fn roots_menu(&self, cx: &mut Context<Self>) -> Popover {
        let view = cx.entity();
        let changed = view.downgrade();
        let pressed = view.downgrade();
        // The popover answers the mouse and the keys itself. This is for a screen reader's press.
        let trigger = Button::new("roots")
            .ghost()
            .small()
            .label(Command::Roots.name())
            .aria_expanded(self.roots_open)
            .on_click(move |e, w, cx| {
                if e.is_keyboard() {
                    let _ = pressed.update(cx, |s, cx| s.act(Action::Roots, w, cx));
                }
            });
        let popover = Popover::new("roots-menu")
            .trigger(trigger)
            .open(self.roots_open)
            .track_focus(&self.roots.focus)
            .on_open_change(move |open, w, cx| {
                let _ = changed.update(cx, |s, cx| {
                    if *open != s.roots_open {
                        s.act(Action::Roots, w, cx)
                    }
                });
            })
            .content(move |_, w, cx| view.update(cx, |s, cx| s.root_choices(w, cx)));
        settings::above(popover, cx)
    }

    fn root_choices(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let Some(tree) = &self.tree else {
            return div().into_any_element();
        };
        let root = tree.read(cx).active_root().to_owned();
        let temporary = self
            .selected
            .is_none_or(|i| self.book.entries[i].temporary);
        let mut items = vec![];
        if !temporary {
            let name = self.pin_name(&root);
            items.push(
                self.root_button("pin", with_keys(&name, Command::Pin), name, Action::Pin, cx)
                    .into_any_element(),
            );
        }
        let closed = self.last_closed(cx);
        let name = closed
            .as_ref()
            .map_or("No closed tab".to_owned(), |tab| format!("Reopen {}", tab.root));
        items.push(
            self.root_button(
                "reopen",
                with_keys(&name, Command::ReopenTab),
                name,
                Action::Reopen,
                cx,
            )
            .disabled(closed.is_none())
            .when(closed.is_none(), |button| button.text_color(rgb(l.soft)))
            .into_any_element(),
        );
        let pinned = self.pinned().to_vec();
        if !pinned.is_empty() {
            items.push(heading(l, "Pinned").into_any_element());
        }
        for (ix, root) in pinned.iter().enumerate() {
            items.push(self.pin_row(ix, root, cx).into_any_element());
        }
        let recent = self.recent(cx);
        if !recent.is_empty() {
            items.push(heading(l, "Recent").into_any_element());
        }
        for (ix, root) in recent.into_iter().enumerate() {
            let spoken = format!("Open {root}");
            items.push(
                self.root_button(("recent", ix), root, spoken, Action::Recent(ix), cx)
                    .into_any_element(),
            );
        }
        let items = items
            .into_iter()
            .map(|item| row().child(item).into_any_element())
            .collect();
        let height = |size| u(size).to_pixels(w.rem_size());
        let height = (w.viewport_size().height - height(110.)).clamp(height(120.), height(420.));
        div()
            .id("root-choices")
            .role(Role::Group)
            .aria_label("Roots")
            .w(u(260.))
            .child(self.roots.draw("root-options", None, items, height, w, cx))
            .into_any_element()
    }

    /// Pinned and recent roots on the Accounts screen.
    pub(super) fn saved_roots(&self, account: &Account, cx: &mut Context<Self>) -> Div {
        let l = look(cx);
        let mut out = div().flex().flex_col().gap(u(l.gap() - 2.));
        let Some(workspace) = self.store.get(account) else {
            return out;
        };
        if !workspace.pinned.is_empty() {
            out = out.child(heading(l, "Pinned"));
        }
        for (ix, root) in workspace.pinned.iter().enumerate() {
            out = out.child(self.pin_row(ix, root, cx));
        }
        if !workspace.recent.is_empty() {
            let recent = workspace.recent.iter().enumerate().map(|(ix, root)| {
                self.root_button(
                    ("recent", ix),
                    root.clone(),
                    format!("Open {root}"),
                    Action::Recent(ix),
                    cx,
                )
            });
            out = out
                .child(heading(l, "Recent"))
                .child(row().children(recent.collect::<Vec<_>>()));
        }
        out
    }
}

#[cfg(test)]
#[path = "roots_tests.rs"]
mod tests;
