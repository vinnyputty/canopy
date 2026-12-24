//! Quitting without losing work.

use super::{workspace::can_retry, *};
use crate::desk::edit::Draft;
#[cfg(target_os = "macos")]
use std::cell::Cell;
use std::time::Duration;

actions!(canopy, [Quit]);

/// Offers Quit from the keyboard and, on macOS, the menu.
pub(crate) fn offer_quit(cx: &mut App) {
    Command::Quit.bind(Quit, cx);
    cx.set_menus([Menu::new("Canopy Pilot").items([
        MenuItem::action("Commands…", palette::OpenCommands),
        MenuItem::action("Settings…", settings::OpenSettings),
        MenuItem::separator(),
        MenuItem::action(Command::Quit.name(), Quit),
    ])]);
}

/// How long the app waits for a save after it was told to stop from outside.
const LAST_WRITE: Duration = Duration::from_secs(10);
/// How long the app waits for saved trees. They can be loaded again, so a stuck disk must not keep
/// the app open.
const LAST_TREES: Duration = Duration::from_secs(3);
/// After a signal both waits have to end before the app is cut off.
const _: () = assert!(
    LAST_WRITE.as_secs() + LAST_TREES.as_secs() < crate::system::LAST_CALL.as_secs()
);
const SETTLED: Duration = Duration::from_millis(500);
/// How long to leave a busy window before asking it again.
#[cfg(target_os = "macos")]
const BUSY: Duration = Duration::from_millis(50);

#[cfg(target_os = "macos")]
const UNASKED: &str = "Quitting Canopy Pilot from the Dock won't ask about an unsaved change to an issue this time. Close its window or press ⌘Q instead.";

const LOST: &str = "Canopy Pilot was told to quit. Your unsaved change to an issue was lost.";
const DRAFT_LOST: &str = "Canopy Pilot was told to quit. Your draft couldn't be saved on this computer and was lost.";
const UNFINISHED: &str = "Canopy Pilot was told to quit before a save could be confirmed. Check the issue before you change it again.";
const ACCOUNT: &str = "Canopy Pilot was told to quit before an account change could be confirmed. The next time you open it, check Accounts for the change.";
const CONNECTING: &str = "Canopy Pilot was told to quit before it could check your account. Nothing about that account was saved. Connect it again the next time you open the app.";

const RECONNECTING: &str = "Canopy Pilot was told to quit before it could check your account again. The account stays connected as it was. To change that, choose Reconnect the next time you open the app.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Leaving {
    Asking,
    Waiting,
    /// The tabs could not be saved, and why.
    SaveFailed(&'static str),
    /// Everything is saved but the trees. The app is on its way out.
    SavingTrees,
    /// Everything that will be saved has been. The app is on its way out.
    Approved,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Choice {
    Save,
    Discard,
    Retry,
    SkipSaving,
    Stay,
}

/// Ends the app, once the window has agreed.
fn quit(cx: &mut App) {
    #[cfg(test)]
    tests::QUITS.set(tests::QUITS.get() + 1);
    if !answer_system(true, cx) {
        cx.quit()
    }
}

/// Lets a logout that is waiting for this app go on, or cancels it. Returns whether one was.
fn answer_system(go: bool, cx: &mut App) -> bool {
    #[cfg(target_os = "macos")]
    if crate::system::mac::take_owed() {
        // AppKit may end the app right here, which GPUI can't handle in the middle of an update.
        cx.spawn(async move |_| crate::system::mac::reply(go)).detach();
        return true;
    }
    let _ = (go, cx);
    false
}

/// Asks the window again until it can answer. Quitting in the meantime would skip the question.
#[cfg(target_os = "macos")]
fn ask_again(
    window: AnyWindowHandle,
    open: Rc<Cell<bool>>,
    may: impl Fn(&mut Window, &mut App) -> bool + 'static,
    app: &AsyncApp,
) {
    let ask = async move |cx: &mut AsyncApp| {
        while open.get() {
            let asked = window.update(cx, |_, w, cx| {
                if may(w, cx) {
                    quit(cx)
                }
            });
            if asked.is_ok() {
                return;
            }
            cx.background_executor().timer(BUSY).await;
        }
        cx.update(quit)
    };
    app.spawn(ask).detach();
}

impl Accounts {
    /// Makes every way out of the app ask this window first.
    pub(super) fn guard_exits(&self, w: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let may = move |w: &mut Window, cx: &mut App| {
            view.update(cx, |s, cx| s.may_leave(w, cx)).unwrap_or(true)
        };
        w.on_window_should_close(cx, may.clone());
        let window = w.window_handle();
        #[cfg(target_os = "macos")]
        {
            use crate::system::mac::Answer;
            let (view, may, app) = (cx.weak_entity(), may.clone(), cx.to_async());
            let open = Rc::new(Cell::new(true));
            let closed = open.clone();
            cx.on_window_closed(move |cx, id| {
                if id == window.window_id() {
                    closed.set(false);
                    answer_system(true, cx);
                }
            })
            .detach();
            let asks = crate::system::mac::before_quit(move || {
                if !open.get() {
                    return Answer::Now;
                }
                let asked = window.update(&mut app.clone(), |_, w, cx| {
                    if may(w, cx) {
                        Answer::Now
                    } else if view.read_with(cx, |s, _| s.waits()).unwrap_or(false) {
                        Answer::Later
                    } else {
                        Answer::Cancel
                    }
                });
                asked.unwrap_or_else(|_| {
                    // The window stays busy until AppKit has its answer, so it can't come later.
                    ask_again(window, open.clone(), may.clone(), &app);
                    Answer::Cancel
                })
            });
            if !asks {
                eprintln!("{UNASKED}")
            }
        }
        App::on_action(cx, move |_: &Quit, cx| {
            let may = may.clone();
            // The window that sent the key cannot be asked until it has handled it.
            cx.defer(move |cx| {
                if window.update(cx, |_, w, cx| may(w, cx)).unwrap_or(true) {
                    quit(cx)
                }
            });
        });
    }

    /// Saves what can be saved while the window is open and when it goes away unasked.
    pub(super) fn watch(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        cx.on_app_quit(|s, cx| {
            s.last_save(cx);
            async {}
        })
        .detach();
        cx.on_release(|s, cx| s.last_save(cx)).detach();
        cx.observe_in(&cx.entity(), w, |s, _, w, cx| s.settle(w, cx))
            .detach();
        cx.observe_window_bounds(w, |s, w, cx| {
            // Replacing the task cancels the last one, so only the final place is saved.
            s.moved = cx.spawn_in(w, async |this, cx| {
                cx.background_executor().timer(SETTLED).await;
                let _ = this.update_in(cx, |s, w, cx| s.save_placement(w, cx));
            });
        })
        .detach();
    }

    fn save_placement(&mut self, w: &Window, cx: &App) {
        if let Some(placement) = &mut self.placement {
            placement.save(w, cx);
        }
    }

    fn last_save(&mut self, cx: &mut App) {
        if self.leaves() {
            return;
        }
        if let Some(tree) = &self.tree
            && let Err(e) = tree.read(cx).keep_draft_now(cx)
        {
            eprintln!("{e}")
        }
        if let Err(e) = self.checkpoint(cx) {
            eprintln!("{e}")
        }
    }

    /// Saves a comment or description that is being typed. `writing` holds until that is done.
    fn flush_draft(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(tree) = self.tree.clone() {
            tree.update(cx, |tree, cx| tree.flush_draft(w, cx));
        }
    }

    /// Whether the app is on its way out for good.
    pub(super) fn leaves(&self) -> bool {
        matches!(self.leaving, Some(Leaving::SavingTrees | Leaving::Approved))
    }

    /// Whether the app is waiting for something that ends without the person.
    #[cfg(target_os = "macos")]
    fn waits(&self) -> bool {
        matches!(self.leaving, Some(Leaving::Waiting | Leaving::SavingTrees))
    }

    /// What to say if access to an account is being checked, which comes before saving it.
    fn connecting(&self) -> Option<&'static str> {
        let Screen::Form { replace, .. } = self.screen else {
            return None;
        };
        let saved = replace.and_then(|i| self.book.entries.get(i)).is_some_and(|a| !a.temporary);
        self.pending.then_some(if saved { RECONNECTING } else { CONNECTING })
    }

    fn writing(&self, cx: &App) -> bool {
        self.screen == Screen::Saving || self.tree.as_ref().is_some_and(|t| t.read(cx).saving())
    }

    fn write_failed(&self, cx: &App) -> bool {
        self.screen == Screen::SaveFailed
            || self.tree.as_ref().is_some_and(|t| t.read(cx).save_failed())
    }

    fn draft(&self, cx: &App) -> Option<Draft> {
        self.tree.as_ref()?.read(cx).draft(cx)
    }

    /// Whether the app may go now. Otherwise the window shows what it is waiting for.
    pub(super) fn may_leave(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.leaves() {
            self.flush_draft(w, cx);
        }
        self.may_go(w, cx)
    }

    /// The same once a draft was handed over to be saved. Trying that again could go on forever.
    fn may_go(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.leaving == Some(Leaving::Approved) {
            return true;
        }
        if self.leaves() {
            return false;
        }
        let reason = if self.writing(cx) {
            Leaving::Waiting
        } else if self.draft(cx).is_some() {
            Leaving::Asking
        } else {
            return self.finish(w, cx);
        };
        self.hold(reason, w, cx);
        false
    }

    fn hold(&mut self, reason: Leaving, w: &mut Window, cx: &mut Context<Self>) {
        self.leaving = Some(reason);
        if reason != Leaving::Waiting {
            answer_system(false, cx);
        }
        settings::close(w, cx);
        palette::close(w, cx);
        self.focus.focus(w, cx);
        cx.activate(true);
        w.activate_window();
        cx.notify();
    }

    fn finish(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Err(e) = self.checkpoint(cx) {
            self.hold(Leaving::SaveFailed(e), w, cx);
            return false;
        }
        self.depart(w, cx)
    }

    /// Whether every tree is saved. Otherwise the app quits by itself once they are, or if that
    /// takes too long.
    fn depart(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        // An account that is being saved may still finish. Nothing else may start more work.
        // `pending` stays, so that `connecting` still holds.
        if self.screen != Screen::Saving {
            self.generation += 1;
        }
        if let Some(message) = self.connecting() {
            eprintln!("{message}")
        }
        self.keep_titles(cx);
        if self.saves.waiting == 0 {
            self.approve(w, cx);
            return true;
        }
        self.leaving = Some(Leaving::SavingTrees);
        settings::close(w, cx);
        palette::close(w, cx);
        self.focus.focus(w, cx);
        cx.notify();
        cx.spawn_in(w, async |this, cx| {
            cx.background_executor().timer(LAST_TREES).await;
            let _ = this.update_in(cx, |s, w, cx| s.trees_saved(w, cx));
        })
        .detach();
        false
    }

    fn trees_saved(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.leaving == Some(Leaving::SavingTrees) {
            self.approve(w, cx);
            quit(cx)
        }
    }

    fn approve(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.save_placement(w, cx);
        self.leaving = Some(Leaving::Approved);
        cx.notify();
    }

    fn stay(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(Leaving::SaveFailed(reason)) = self.leaving.take() {
            self.problem = also(self.problem, reason);
        }
        answer_system(false, cx);
        match self.tree.clone() {
            Some(tree) => tree.update(cx, |tree, cx| tree.take_focus(w, cx)),
            None => self.focus.focus(w, cx),
        }
        cx.notify();
    }

    pub(super) fn decide(&mut self, choice: Choice, w: &mut Window, cx: &mut Context<Self>) {
        if self.stopping || self.leaving.is_none() || self.leaves() {
            return;
        }
        match choice {
            Choice::Stay => self.stay(w, cx),
            Choice::Save => {
                self.leaving = Some(Leaving::Waiting);
                if let Some(tree) = self.tree.clone() {
                    tree.update(cx, |tree, cx| tree.save_draft(w, cx));
                }
                self.focus.focus(w, cx);
                self.settle(w, cx);
                cx.notify();
            }
            Choice::Discard | Choice::Retry => {
                if self.finish(w, cx) {
                    quit(cx)
                }
            }
            Choice::SkipSaving => {
                if self.depart(w, cx) {
                    quit(cx)
                }
            }
        }
    }

    /// Goes on with whatever was waiting for the window to be free.
    pub(super) fn settle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.saves.waiting == 0 {
            self.trees_saved(w, cx)
        }
        if self.leaving == Some(Leaving::Waiting) && !self.writing(cx) {
            if self.stopping {
                self.stop_now(w, cx)
            } else if self.write_failed(cx) {
                self.stay(w, cx)
            } else if self.may_go(w, cx) {
                quit(cx)
            }
            return;
        }
        self.advance(w, cx);
    }

    /// The system is ending the app, so there is no time for a question.
    pub(super) fn stop(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.stopping || self.leaves() {
            return;
        }
        self.stopping = true;
        self.flush_draft(w, cx);
        if !self.writing(cx) {
            self.stop_now(w, cx);
            return;
        }
        self.hold(Leaving::Waiting, w, cx);
        cx.spawn_in(w, async |this, cx| {
            cx.background_executor().timer(LAST_WRITE).await;
            let _ = this.update_in(cx, |s, w, cx| {
                if s.leaving == Some(Leaving::Waiting) {
                    s.stop_now(w, cx)
                }
            });
        })
        .detach();
    }

    /// What stopping now loses or leaves unsure.
    fn cut_short(&self, cx: &App) -> Option<&'static str> {
        let draft = self.draft(cx);
        if matches!(self.screen, Screen::Saving | Screen::SaveFailed) {
            Some(ACCOUNT)
        } else if draft == Some(Draft::Unkept) {
            Some(DRAFT_LOST)
        } else if self.writing(cx) || draft == Some(Draft::Unconfirmed) {
            Some(UNFINISHED)
        } else {
            draft.map(|_| LOST)
        }
    }

    fn stop_now(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(message) = self.cut_short(cx) {
            eprintln!("{message}")
        }
        if let Err(e) = self.checkpoint(cx) {
            eprintln!("{e}")
        }
        if self.depart(w, cx) {
            quit(cx)
        }
    }

    pub(super) fn leaving_panel(
        &self,
        leaving: Leaving,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let l = look(cx);
        let draft = self.draft(cx);
        let can_save = draft == Some(Draft::Savable);
        let (heading, message, choices): (_, _, &[(&'static str, Choice)]) = match leaving {
            Leaving::Asking if can_save => (
                "Save changes before quitting?",
                "You changed an issue and haven't saved it.",
                &[
                    ("Keep editing", Choice::Stay),
                    ("Discard and quit", Choice::Discard),
                    ("Save and quit", Choice::Save),
                ],
            ),
            Leaving::Asking if draft == Some(Draft::Unkept) => (
                "Quit without your draft?",
                "Canopy couldn't save your draft on this computer. If you quit now, your text is lost.",
                &[
                    ("Keep editing", Choice::Stay),
                    ("Discard and quit", Choice::Discard),
                ],
            ),
            Leaving::Asking => (
                "Quit without this change?",
                if draft == Some(Draft::Unconfirmed) {
                    "Canopy couldn't confirm your last save, so it may or may not have arrived. Keep editing to check it."
                } else {
                    "You changed an issue, and it can't be saved right now."
                },
                &[
                    ("Keep editing", Choice::Stay),
                    ("Discard and quit", Choice::Discard),
                ],
            ),
            Leaving::Waiting if self.stopping => ("Quitting", "Waiting for a save to finish.", &[]),
            Leaving::Waiting => (
                "Finishing a save",
                "Canopy Pilot will quit when this is done.",
                &[("Keep open", Choice::Stay)],
            ),
            Leaving::SaveFailed(reason) if !can_retry(reason) => (
                "Your tabs aren't saved",
                reason,
                &[
                    ("Keep open", Choice::Stay),
                    ("Quit without saving", Choice::SkipSaving),
                ],
            ),
            Leaving::SaveFailed(reason) => (
                "Your tabs aren't saved",
                reason,
                &[
                    ("Keep open", Choice::Stay),
                    ("Quit without saving", Choice::SkipSaving),
                    ("Try again", Choice::Retry),
                ],
            ),
            Leaving::SavingTrees => (
                "Quitting",
                self.connecting().unwrap_or("Saving your issue trees on this computer."),
                &[],
            ),
            Leaving::Approved => ("Quitting", "", &[]),
        };
        let mut buttons = row();
        for (name, choice) in choices {
            buttons = buttons.child(button(*name, *name, Action::Leave(*choice), cx));
        }
        // The safe answer when the main one isn't offered.
        let (_, enter) = choices
            .iter()
            .find(|(_, choice)| matches!(choice, Choice::Save | Choice::Retry))
            .copied()
            .unwrap_or(("", Choice::Stay));
        let content = div()
            .w_full()
            .max_w(u(670.))
            .flex()
            .flex_col()
            .gap(u(14.))
            .p(u(24.))
            .child(label(l, "CANOPY PILOT").text_color(rgb(l.accent)))
            .child(
                div()
                    .text_size(u(25.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(heading),
            )
            .child(
                label(l, message)
                    .id("quit-message")
                    .role(Role::Alert)
                    .aria_label(message),
            )
            .child(buttons);
        div()
            .id("quit-panel")
            .role(Role::Group)
            .aria_label(heading)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .text_size(u(14.))
            .bg(rgb(l.bg))
            .text_color(rgb(l.ink))
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    "escape" => s.decide(Choice::Stay, w, cx),
                    "enter" => s.decide(enter, w, cx),
                    _ => {}
                }
            }))
            .child(content)
    }
}

#[cfg(test)]
#[path = "leaving_tests.rs"]
pub(super) mod tests;
