use super::*;
use crate::fields::Current;
use crate::texts::Kind;
use fields::{Ask, Pick};
use std::collections::BTreeMap;
use writing::Writing;

pub(super) const NOT_HERE: &str = "The selected issue can’t be edited here.";
pub(super) const OUTSIDE: &str = "This issue’s repository isn’t selected for this account.";

#[derive(Clone, Copy)]
pub(super) enum Action {
    Open,
    /// Opens the card for a field other than the title.
    Pick(Ask),
    /// Opens the card for a comment or the description.
    Write(Kind),
    Enable,
    Save,
    Cancel,
    Discard,
    Keep,
    Check,
    /// Saves a description over the one that someone else wrote meanwhile.
    Overwrite,
}

/// What asked to turn editing on.
#[derive(Clone, Copy)]
pub(super) enum Next {
    Pick(Ask),
    Write(Kind),
}

#[derive(Default)]
pub(super) struct Store {
    pub(super) enabled: bool,
    #[cfg(feature = "pilot")]
    account: Option<(crate::accounts::Account, crate::accounts::Edits)>,
    /// Where the account's drafts are saved. The sample keeps its own in `texts`.
    #[cfg(feature = "pilot")]
    pub(super) shelf: Option<writing::Shelf>,
    pub(super) texts: writing::Texts,
    busy: bool,
    /// Grows when a save ends, whether or not it worked, and when a tree takes over a value.
    #[cfg(feature = "pilot")]
    ended: u64,
    pub(super) titles: BTreeMap<Identity, String>,
    /// Every field that was changed in the sample.
    pub(super) fields: BTreeMap<(Identity, Facet), Current>,
    #[cfg(test)]
    pub(super) fault: Fault,
    #[cfg(test)]
    pub(super) writes: usize,
}

#[cfg(test)]
#[derive(Default, Clone, Copy)]
pub(super) enum Fault {
    #[default]
    None,
    Denied,
    TimeoutBefore,
    TimeoutAfter,
    Concurrent,
    Unreadable,
    Unlisted,
    Formatted,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Problem {
    Invalid,
    Denied,
    Conflict(String),
    /// Nothing was sent, and why.
    #[cfg(feature = "pilot")]
    Held(&'static str),
    Retry,
    Unknown,
    /// As unknown as before, and why a check couldn't tell.
    #[cfg(feature = "pilot")]
    Unchecked(&'static str),
}

/// What to say while nobody knows whether a save arrived. `reason` is why it can't be checked now.
pub(super) fn unconfirmed(provider: Provider, reason: Option<&str>) -> String {
    let Some(reason) = reason else {
        return "Save unconfirmed. Check before retrying.".into();
    };
    let provider = provider.name();
    format!(
        "Save unconfirmed, and Canopy can't check it right now. {reason} Try Check again later, or look at the issue in {provider}."
    )
}

impl Problem {
    fn can_retry(&self) -> bool {
        #[cfg(feature = "pilot")]
        if matches!(self, Self::Held(_)) {
            return true;
        }
        matches!(self, Self::Retry)
    }
    fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown) || self.unchecked().is_some()
    }
    /// Why the last check couldn't tell whether a save arrived.
    fn unchecked(&self) -> Option<&'static str> {
        #[cfg(feature = "pilot")]
        if let Self::Unchecked(reason) = self {
            return Some(reason);
        }
        None
    }
}

impl Store {
    /// Whether a save is on its way.
    pub(super) fn is_busy(&self) -> bool {
        self.busy
    }
    #[cfg(feature = "pilot")]
    pub(super) fn live(&self) -> Option<(crate::accounts::Account, crate::accounts::Edits)> {
        self.account.clone()
    }
    #[cfg(feature = "pilot")]
    pub(super) fn begin(&mut self) {
        self.busy = true;
    }
    #[cfg(feature = "pilot")]
    pub(super) fn end(&mut self) {
        self.busy = false;
        self.mark_changed();
    }
    /// Makes the trees on screen newer than every read that has begun.
    #[cfg(feature = "pilot")]
    pub(super) fn mark_changed(&mut self) {
        self.ended += 1;
    }
    fn read<'a>(&'a self, issue: &'a Issue) -> &'a str {
        self.titles
            .get(&issue.identity)
            .map_or(issue.title.as_str(), String::as_str)
    }
    fn save(
        &mut self,
        issue: &Issue,
        original: &str,
        value: &str,
        check_only: bool,
    ) -> Result<(), Problem> {
        if !self.enabled {
            return Err(Problem::Denied);
        }
        if value.trim().is_empty() || value.contains(['\n', '\r']) {
            return Err(Problem::Invalid);
        }
        #[cfg(test)]
        if matches!(self.fault, Fault::Denied) {
            return Err(Problem::Denied);
        }
        #[cfg(test)]
        if check_only && matches!(self.fault, Fault::Unreadable) {
            return Err(Problem::Unknown);
        }
        let current = self.read(issue);
        if current == value {
            return Ok(());
        }
        if current != original {
            return Err(Problem::Conflict(current.into()));
        }
        if check_only {
            return Err(Problem::Retry);
        }
        // A missing acknowledgement cannot tell us whether the write applied.
        match self.write(issue, value) {
            Ok(()) | Err(Problem::Unknown) => {}
            Err(problem) => return Err(problem),
        }
        #[cfg(test)]
        if matches!(self.fault, Fault::Unreadable) {
            return Err(Problem::Unknown);
        }
        match self.read(issue) {
            title if title == value => Ok(()),
            title if title == original => Err(Problem::Retry),
            other => Err(Problem::Conflict(other.into())),
        }
    }

    fn write(&mut self, issue: &Issue, value: &str) -> Result<(), Problem> {
        #[cfg(test)]
        {
            self.writes += 1;
            if matches!(self.fault, Fault::TimeoutBefore) {
                return Err(Problem::Unknown);
            }
        }
        self.titles.insert(issue.identity.clone(), value.into());
        #[cfg(test)]
        if matches!(self.fault, Fault::Concurrent) {
            self.titles
                .insert(issue.identity.clone(), "Another change".into());
        }
        #[cfg(test)]
        if matches!(self.fault, Fault::TimeoutAfter | Fault::Unreadable) {
            return Err(Problem::Unknown);
        }
        Ok(())
    }
}

fn submission<'a>(draft: &'a str, original: &str) -> &'a str {
    if draft == original {
        draft
    } else {
        draft.trim()
    }
}

fn is_changed(draft: &str, original: &str) -> bool {
    submission(draft, original) != original
}

/// Something that was typed or chosen but not saved.
#[cfg(feature = "pilot")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Draft {
    Savable,
    Unsavable,
    /// It was sent, but nobody knows whether it arrived.
    Unconfirmed,
    /// A comment or description that couldn't be saved on this computer.
    Unkept,
}

pub(super) enum Editor {
    /// Asks to turn editing on, for the title unless something else was asked for.
    Permission(Option<Next>),
    Pick(Box<Pick>),
    Write(Box<Writing>),
    Field {
        identity: Identity,
        original: String,
        input: Entity<InputState>,
        problem: Option<Problem>,
        discard: bool,
        close_after_discard: bool,
    },
}

impl Desk {
    #[cfg(feature = "pilot")]
    pub(crate) fn allow_live_edits(
        &mut self,
        account: crate::accounts::Account,
        edits: crate::accounts::Edits,
        drafts: crate::drafts::Drafts,
        cx: &mut Context<Self>,
    ) {
        if let Some(permit) = drafts.permit(&account) {
            self.trial.edits.account = Some((account, edits));
            self.trial.edits.shelf = Some(writing::Shelf::new(drafts, permit));
            self.list_drafts(cx);
        }
    }
    #[cfg(feature = "pilot")]
    pub(crate) fn editing(&self) -> bool {
        self.editor.is_some() || self.trial.edits.busy
    }
    /// Whether the tree has to stay as it is. A comment or description doesn't depend on it, and
    /// one that waits for a connection may need a newer tree before it can be sent.
    #[cfg(feature = "pilot")]
    pub(crate) fn holds_tree(&self) -> bool {
        self.editing() && (self.saving() || !matches!(self.editor, Some(Editor::Write(_))))
    }
    /// Types a title for the selected issue without saving it.
    #[cfg(all(test, feature = "pilot"))]
    pub(crate) fn type_title(&mut self, title: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.trial.edits.enabled = true;
        self.edit_action(Action::Open, w, cx);
        let Some(Editor::Field { input, .. }) = &self.editor else {
            panic!("the selected issue cannot be edited")
        };
        input.update(cx, |input, cx| input.set_value(title.to_owned(), w, cx));
    }
    #[cfg(all(test, feature = "pilot"))]
    pub(crate) fn stop_typing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.edit_action(Action::Cancel, w, cx);
        self.edit_action(Action::Discard, w, cx);
    }
    #[cfg(test)]
    pub(crate) fn hold_saving(&mut self, saving: bool) {
        self.trial.edits.busy = saving;
    }
    #[cfg(feature = "pilot")]
    pub(crate) fn saving(&self) -> bool {
        self.trial.edits.busy
            || matches!(&self.editor, Some(Editor::Write(writing)) if writing.is_saving())
    }
    /// Differs from an earlier value if a save ended in between.
    #[cfg(feature = "pilot")]
    pub(crate) fn saves(&self) -> u64 {
        self.trial.edits.ended
    }
    #[cfg(feature = "pilot")]
    pub(crate) fn draft(&self, cx: &App) -> Option<Draft> {
        if let Some(Editor::Pick(pick)) = &self.editor {
            return pick.has_draft().then(|| self.kind_of_draft(pick.is_unconfirmed()));
        }
        if let Some(Editor::Write(writing)) = &self.editor {
            return writing.is_unkept().then_some(Draft::Unkept);
        }
        let Some(Editor::Field {
            input,
            original,
            problem,
            ..
        }) = &self.editor
        else {
            return None;
        };
        is_changed(&input.read(cx).value(), original)
            .then(|| self.kind_of_draft(problem.as_ref().is_some_and(Problem::is_unknown)))
    }
    #[cfg(feature = "pilot")]
    fn kind_of_draft(&self, unconfirmed: bool) -> Draft {
        if unconfirmed {
            Draft::Unconfirmed
        } else if self.editable() {
            Draft::Savable
        } else {
            Draft::Unsavable
        }
    }
    #[cfg(feature = "pilot")]
    pub(crate) fn save_failed(&self) -> bool {
        if let Some(Editor::Pick(pick)) = &self.editor {
            return pick.has_failed();
        }
        if let Some(Editor::Write(writing)) = &self.editor {
            return writing.has_failed();
        }
        matches!(
            self.editor,
            Some(Editor::Field {
                problem: Some(_),
                ..
            })
        )
    }
    #[cfg(feature = "pilot")]
    pub(crate) fn save_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(Editor::Field { discard, .. }) = &mut self.editor {
            *discard = false;
        }
        if let Some(Editor::Pick(pick)) = &mut self.editor {
            pick.discard = false;
        }
        self.edit_action(Action::Save, w, cx);
    }
    #[cfg(feature = "pilot")]
    pub(crate) fn take_focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        match &self.editor {
            Some(Editor::Pick(_)) => self.focus_pick(w, cx),
            Some(Editor::Write(_)) => self.focus_writing(w, cx),
            Some(Editor::Field {
                input,
                discard: false,
                ..
            }) if !self.trial.edits.busy => input.update(cx, |input, cx| input.focus(w, cx)),
            _ => self.focus.focus(w, cx),
        }
    }
    pub(super) fn live_edit_account(&self) -> bool {
        #[cfg(feature = "pilot")]
        {
            self.trial.edits.account.is_some()
        }
        #[cfg(not(feature = "pilot"))]
        {
            false
        }
    }
    #[cfg(feature = "pilot")]
    fn finish_live_edit(
        &mut self,
        identity: Identity,
        value: String,
        result: Result<(), Problem>,
        cx: &mut Context<Self>,
    ) {
        self.trial.edits.end();
        match result {
            Ok(()) => {
                let titles = BTreeMap::from([(identity, value)]);
                self.page.apply_titles(&titles);
                for tab in self
                    .history
                    .iter_mut()
                    .chain(&mut self.forward)
                    .chain(self.saved.values_mut())
                {
                    tab.page.apply_titles(&titles);
                }
                self.refresh(Some(self.list.logical_scroll_top()));
                self.editor = None;
                self.notice = Some("Saved and verified");
            }
            Err(reason) => {
                if let Some(Editor::Field { problem, .. }) = &mut self.editor {
                    *problem = Some(reason);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn request_close(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.trial.edits.busy {
            return false;
        }
        let (discard, close_after_discard) = match &mut self.editor {
            Some(Editor::Pick(pick)) if pick.has_draft() => {
                (&mut pick.discard, &mut pick.close_after_discard)
            }
            Some(Editor::Field {
                input,
                original,
                discard,
                close_after_discard,
                ..
            }) if is_changed(&input.read(cx).value(), original) => (discard, close_after_discard),
            Some(Editor::Write(writing)) if writing.has_text(cx) => {
                (&mut writing.discard, &mut writing.close_after_discard)
            }
            _ => return true,
        };
        *discard = true;
        *close_after_discard = true;
        settings::close(w, cx);
        crate::palette::close(w, cx);
        self.focus.focus(w, cx);
        cx.notify();
        false
    }

    /// Why the provider can't be asked to change this tree right now.
    #[cfg(feature = "pilot")]
    pub(super) fn held(&self) -> Option<&'static str> {
        let freshness = self.trial.freshness.get(&self.page.root)?;
        freshness.problem.filter(|_| self.live_edit_account() && freshness.old)
    }
    pub(super) fn editable(&self) -> bool {
        (self.trial.can_edit()
            || (self.live_edit_account()
                && !self.trial.is_old(self.page.root)
                && self.trial.pending.is_none()))
            && self.refusal().is_none()
    }
    /// Whether something can be written about the selected issue, even if it can't be sent now.
    pub(super) fn writable(&self) -> bool {
        (self.trial.connected() && !self.trial.review || self.live_edit_account())
            && self.refusal().is_none()
    }
    /// Why the selected issue itself can't be edited, however current the tree is. What is missing
    /// from the tree is no reason: each save compares with what the provider has.
    pub(super) fn refusal(&self) -> Option<&'static str> {
        let n = self.page.selected;
        let own = self.rows.iter().any(|row| row.id == n && row.relation.is_none());
        if !own || self.page.lost().is_some() {
            return Some(NOT_HERE);
        }
        let outside = self.page.issue(n).facts.gaps.not_selected;
        outside.then_some(OUTSIDE)
    }
    pub(super) fn edit_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        use self::Action::*;
        if self.trial.edits.busy {
            return;
        }
        if matches!(self.editor, Some(Editor::Pick(_))) {
            return self.pick_action(action, w, cx);
        }
        if matches!(self.editor, Some(Editor::Write(_))) {
            return self.writing_action(action, w, cx);
        }
        let eligible = self.editable();
        #[cfg(feature = "pilot")]
        let held = self.held();
        let issue = self.page.issue(self.page.selected);
        let next = match (action, &self.editor) {
            (Pick(ask), None) => Some(Next::Pick(ask)),
            (Write(kind), None) => Some(Next::Write(kind)),
            (Enable, Some(Editor::Permission(next))) => *next,
            _ => None,
        };
        let allowed = match next {
            Some(Next::Write(_)) => self.writable(),
            _ => eligible,
        };
        match action {
            Pick(_) | Write(_) if allowed && next.is_some() && !self.trial.edits.enabled => {
                self.editor = Some(Editor::Permission(next));
                self.focus.focus(w, cx);
            }
            Open if eligible && self.editor.is_none() => {
                if self.trial.edits.enabled {
                    let input =
                        cx.new(|cx| InputState::new(w, cx).default_value(issue.title.clone()));
                    input.update(cx, |i, cx| {
                        i.focus(w, cx);
                        i.select_all(w, cx);
                    });
                    self.editor = Some(Editor::Field {
                        identity: issue.identity,
                        original: issue.title,
                        input,
                        problem: None,
                        discard: false,
                        close_after_discard: false,
                    });
                } else {
                    self.editor = Some(Editor::Permission(None));
                    self.focus.focus(w, cx);
                }
            }
            Pick(_) | Write(_) | Enable
                if allowed
                    && (next.is_some()
                        || matches!((action, &self.editor), (Enable, Some(Editor::Permission(_))))) =>
            {
                self.trial.edits.enabled = true;
                self.editor = None;
                match next {
                    Some(Next::Pick(ask)) => return self.open_pick(ask, w, cx),
                    Some(Next::Write(kind)) => return self.open_writing(kind, w, cx),
                    None => {}
                }
                self.notice = Some("Edits enabled for this session. Press E to edit.");
                self.focus.focus(w, cx);
            }
            Cancel | Keep | Discard => {
                match &mut self.editor {
                    Some(Editor::Permission(_)) if matches!(action, Cancel) => {}
                    Some(Editor::Field {
                        original,
                        input,
                        discard,
                        close_after_discard,
                        ..
                    }) => {
                        if *discard && !matches!(action, Discard) {
                            *discard = false;
                            *close_after_discard = false;
                            input.update(cx, |i, cx| i.focus(w, cx));
                            cx.notify();
                            return;
                        }
                        if *discard && *close_after_discard {
                            self.editor = None;
                            w.remove_window();
                            return;
                        }
                        if !*discard {
                            if !matches!(action, Cancel) {
                                return;
                            }
                            if is_changed(&input.read(cx).value(), original) {
                                *discard = true;
                                self.focus.focus(w, cx);
                                cx.notify();
                                return;
                            }
                        }
                    }
                    _ => return,
                }
                self.editor = None;
                self.focus.focus(w, cx);
            }
            Save | Check => {
                let Some(Editor::Field {
                    identity,
                    original,
                    input,
                    problem,
                    discard: false,
                    ..
                }) = &mut self.editor
                else {
                    return;
                };
                let unknown = problem.as_ref().is_some_and(Problem::is_unknown);
                if unknown != matches!(action, Check) {
                    return;
                }
                let value = submission(&input.read(cx).value(), original).to_owned();
                #[cfg(feature = "pilot")]
                if let Some(reason) = held {
                    // Whether an earlier save arrived is still unknown. The panel says so.
                    if matches!(action, Save) {
                        *problem = Some(Problem::Held(reason));
                    }
                    cx.notify();
                    return;
                }
                let is_editable = eligible && issue.identity == *identity;
                if matches!(action, Check) && !is_editable {
                    cx.notify();
                    return;
                }
                #[cfg(feature = "pilot")]
                if is_editable {
                    if let Some((account, edits)) = self.trial.edits.live() {
                        if value.trim().is_empty() || value.contains(['\n', '\r']) {
                            *problem = Some(Problem::Invalid);
                            cx.notify();
                            return;
                        }
                        let identity = identity.clone();
                        let original = original.clone();
                        let check_only = matches!(action, Check);
                        self.trial.edits.begin();
                        self.focus.focus(w, cx);
                        let read = cx.background_spawn(async move {
                            let result =
                                (edits.title)(&account, &issue, &original, &value, check_only);
                            (identity, value, result)
                        });
                        cx.spawn_in(w, async move |this, cx| {
                            let (identity, value, result) = read.await;
                            let _ = this.update_in(cx, |s, w, cx| {
                                s.finish_live_edit(identity, value, result, cx);
                                s.focus.focus(w, cx);
                            });
                        })
                        .detach();
                        cx.notify();
                        return;
                    }
                }
                let result = if !is_editable {
                    Err(Problem::Denied)
                } else {
                    self.trial
                        .edits
                        .save(&issue, original, &value, matches!(action, Check))
                };
                match result {
                    Ok(()) => {
                        let mut page = self.page.clone();
                        page.apply_titles(&self.trial.edits.titles);
                        self.apply_trial_page(&page);
                        self.editor = None;
                        self.notice = Some("Saved in this sample");
                        self.focus.focus(w, cx);
                    }
                    Err(reason) => {
                        if reason == Problem::Unknown {
                            self.focus.focus(w, cx);
                        }
                        *problem = Some(reason);
                    }
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// The words on the button that starts editing.
    pub(super) fn edit_name(&self) -> &'static str {
        if self.trial.edits.enabled {
            Command::Edit.name()
        } else if self.live_edit_account() {
            "Enable edits"
        } else {
            "Enable sample edits"
        }
    }

    /// What the card on screen offers. Enter gives the first answer and Escape the second.
    pub(super) fn answers(
        &self,
    ) -> Option<(Option<(&'static str, Action)>, (&'static str, Action))> {
        use self::Action::*;
        let cancel = (Command::OtherAnswer.name(), Cancel);
        Some(match self.editor.as_ref()? {
            Editor::Permission(next) => {
                let next = next.and_then(|next| self.enable_and(next));
                (Some((next.map_or("Enable", |(name, _)| name), Enable)), cancel)
            }
            Editor::Pick(pick) => self.pick_answers(pick),
            Editor::Write(writing) => writing.answers(),
            Editor::Field { discard: true, .. } => {
                (Some(("Discard", Discard)), ("Keep editing", Keep))
            }
            Editor::Field { problem, .. } => (
                Some(match problem {
                    Some(problem) if problem.is_unknown() => ("Check", Check),
                    Some(problem) if problem.can_retry() => ("Retry", Save),
                    _ => (Command::MainAnswer.name(), Save),
                }),
                cancel,
            ),
        })
    }

    /// Where this issue is saved.
    pub(super) fn edit_place(&self) -> &'static str {
        if self.live_edit_account() { "Live account" } else { "Offline sample" }
    }

    pub(super) fn editor_panel(&self, w: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(Editor::Pick(pick)) = &self.editor {
            return self.pick_panel(pick, w, cx);
        }
        if let Some(Editor::Write(writing)) = &self.editor {
            return self.writing_panel(writing, w, cx);
        }
        let l = look(cx);
        use DeskAction::Edit;
        let Some((Some(primary), secondary)) = self.answers() else {
            return div().into_any_element();
        };
        let issue = self.page.issue(self.page.selected);
        let field = if issue.identity.project.connection.provider == Provider::Jira {
            "Summary"
        } else {
            "Title"
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(u(16.))
            .w_full()
            .max_w(u(620.))
            .p(u(24.))
            .rounded(u(10.))
            .bg(rgb(l.panel));
        let mut buttons = bar().justify_end();
        let heading = match self.editor.as_ref().unwrap() {
            Editor::Pick(_) | Editor::Write(_) => unreachable!(),
            Editor::Permission(next) => {
                let prompt = if self.live_edit_account() {
                    #[cfg(feature = "pilot")]
                    {
                        let (account, _) = self.trial.edits.account.as_ref().unwrap();
                        format!(
                            "Enable editing for {} in {}? Your changes update the issue on the provider. Returning to Accounts or closing the window turns editing off.",
                            account.label,
                            if account.credentials.provider == "github" {
                                account.credentials.repositories.join(", ")
                            } else {
                                account.credentials.site.clone()
                            }
                        )
                    }
                    #[cfg(not(feature = "pilot"))]
                    {
                        String::new()
                    }
                } else {
                    "Only this sample changes. Disconnecting clears your edits.".to_owned()
                };
                panel = panel.child(
                    text(prompt.clone(), l.soft, 14.)
                        .id("edit-scope")
                        .role(Role::Paragraph)
                        .aria_label(prompt),
                );
                let next = next.and_then(|next| self.enable_and(next));
                panel = panel.children(next.map(|(_, next)| {
                    text(next.clone(), l.ink, 14.)
                        .id("edit-next")
                        .role(Role::Paragraph)
                        .aria_label(next)
                }));
                format!("{}?", self.edit_name())
            }
            Editor::Field {
                discard: true,
                close_after_discard,
                ..
            } => {
                panel = panel.child(text("Your unsaved text will be lost.", l.soft, 14.));
                if *close_after_discard {
                    "Discard changes and close?"
                } else {
                    "Discard changes?"
                }
                .to_owned()
            }
            Editor::Field {
                input,
                problem,
                original,
                ..
            } => {
                let waiting = problem.as_ref().is_some_and(Problem::is_unknown);
                panel = panel.child(text(format!("Before: {original}"), l.soft, 13.));
                if self.trial.edits.busy {
                    panel = panel.child(text("Saving or checking…", l.soft, 13.));
                }
                panel = panel.child(text(format!("New {field}"), l.soft, 13.));
                // Disabling an Input clears its undo history.
                panel = if waiting || self.trial.edits.busy {
                    let draft = input.read(cx).value();
                    panel.child(
                        div()
                            .id("locked-draft")
                            .role(Role::Paragraph)
                            .aria_label(format!("{field}: {draft}"))
                            .min_h(u(32.))
                            .px(u(12.))
                            .py(u(5.))
                            .border_1()
                            .border_color(rgb(l.edge))
                            .rounded(u(6.))
                            .text_color(rgb(l.soft))
                            .child(draft),
                    )
                } else {
                    panel.child(Input::new(input).aria_label(field).bg(rgb(l.bg)))
                };
                if let Some(problem) = problem {
                    let message = match problem {
                        Problem::Invalid => {
                            format!(
                                "Enter a single-line {} of 1–{} characters.",
                                field.to_lowercase(),
                                if field == "Title" { 256 } else { 255 }
                            )
                        }
                        Problem::Denied => "Edit access unavailable. Cancel and reconnect.".into(),
                        Problem::Conflict(current) => {
                            format!("Changed during editing. Current value: {current}")
                        }
                        #[cfg(feature = "pilot")]
                        Problem::Held(reason) => format!("Change was not sent. {reason}"),
                        Problem::Retry => "Change was not saved. You can retry.".into(),
                        unknown => {
                            let provider = issue.identity.project.connection.provider;
                            unconfirmed(provider, self.unchecked().or(unknown.unchecked()))
                        }
                    };
                    panel = panel.child(
                        text(message.clone(), l.warning, 13.)
                            .id("edit-error")
                            .role(Role::Alert)
                            .aria_label(message),
                    );
                }
                format!("{}   ·   {}", issue.key, self.edit_place())
            }
        };
        buttons = buttons
            .child(self.btn("secondary", secondary.0, Edit(secondary.1), l.soft, cx))
            .child(
                self.btn("primary", primary.0, Edit(primary.1), l.accent, cx)
                    .bg(rgb(l.hover)),
            );
        self.edit_card(heading, panel.child(buttons), cx)
            .capture_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if e.is_held {
                    return;
                }
                let action = match e.keystroke.key.as_str() {
                    "escape" => secondary.1,
                    "enter" => primary.1,
                    _ => return,
                };
                cx.stop_propagation();
                w.prevent_default();
                s.edit_action(action, w, cx);
            }))
            .into_any_element()
    }

    /// The card that fills the window while something is being changed.
    pub(super) fn edit_card(&self, heading: String, panel: Div, cx: &App) -> Stateful<Div> {
        self.card(heading, panel, 620., cx)
    }

    pub(super) fn card(
        &self,
        heading: String,
        panel: Div,
        width: f32,
        cx: &App,
    ) -> Stateful<Div> {
        let l = look(cx);
        div()
            .id("edit-panel")
            .overflow_y_scroll()
            .role(Role::Dialog)
            .aria_label(heading.clone())
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .bg(rgb(l.bg))
            .text_color(rgb(l.ink))
            .text_size(u(14.))
            .line_height(u(21.))
            .p(u(18.))
            // Centered by its margins, so that a card taller than the window starts at the top.
            .child(
                div()
                    .my_auto()
                    .w_full()
                    .max_w(u(width))
                    .flex_none()
                    .child(
                        div()
                            .mb(u(14.))
                            .child(text(heading, l.ink, 18.).font_weight(FontWeight::SEMIBOLD)),
                    )
                    .child(panel),
            )
    }
}

#[cfg(all(test, feature = "pilot"))]
#[path = "partial_tests.rs"]
mod partial_tests;

#[cfg(test)]
mod tests {
    use super::{Action, Desk, DeskAction, Editor, Fault, Problem, Store};
    use crate::model::Page;
    use gpui_kit::{
        AppContext, ClipboardItem, Entity, TestAppContext, VisualTestContext, base,
        component::input::InputState, px, size,
    };

    #[cfg(feature = "pilot")]
    #[gpui_kit::test]
    fn saved_account_edit_permission_and_readback(cx: &mut TestAppContext) {
        use crate::{
            accounts::{Account, Credentials, Edits},
            drafts::Drafts,
            model::Provider,
            pilot::Session,
            profile::tests::Home,
        };
        let home = Home::new();
        let drafts = Drafts::new(&home.default());
        cx.update(gpui_kit::init);
        let mut entity = None;
        let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let view = cx.new(|cx| {
                Desk::pilot(
                    w,
                    cx,
                    (
                        Session::new(|| panic!("unexpected provider request")),
                        Provider::Github,
                        Page::new(419),
                    ),
                )
            });
            entity = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let mut v = VisualTestContext::from_window(window.into(), cx);
        v.update(|w, cx| {
            entity.unwrap().update(cx, |s, cx| {
                let mut account = Account {
                    credentials: Credentials {
                        provider: "github".into(),
                        repositories: vec!["team/relay".into()],
                        ..Default::default()
                    },
                    id: "123".into(),
                    label: "Offline".into(),
                    temporary: true,
                    limit: Default::default(),
                    stop: Default::default(),
                };
                s.allow_live_edits(account.clone(), Edits::LIVE, drafts.clone(), cx);
                s.edit_action(Action::Open, w, cx);
                assert!(s.editor.is_none());
                account.temporary = false;
                s.allow_live_edits(account, Edits::LIVE, drafts, cx);
                s.edit_action(Action::Open, w, cx);
                assert!(matches!(s.editor, Some(Editor::Permission(None))));
                s.edit_action(Action::Enable, w, cx);
                s.edit_action(Action::Open, w, cx);
                let Some(Editor::Field {
                    input,
                    identity,
                    original,
                    ..
                }) = &s.editor
                else {
                    panic!("expected a title field")
                };
                let (id, original) = (identity.clone(), original.clone());
                let draft = "Revised title".to_string();
                input.update(cx, |i, cx| i.set_value(draft.clone(), w, cx));
                s.finish_live_edit(
                    id.clone(),
                    draft.clone(),
                    Err(Problem::Conflict("Another title".into())),
                    cx,
                );
                let Some(Editor::Field {
                    input,
                    problem: Some(Problem::Conflict(current)),
                    ..
                }) = &s.editor
                else {
                    panic!("missing conflict")
                };
                assert_eq!(current, "Another title");
                assert_eq!(input.read(cx).value().as_ref(), draft);
                assert_eq!(s.page.issue(419).title, original);
                s.finish_live_edit(id, draft.clone(), Ok(()), cx);
                assert!(s.editor.is_none());
                assert_eq!(s.page.issue(419).title, draft);
            })
        });
    }

    #[test]
    fn only_retry_confirmed_non_writes() {
        let issue = Page::new(419).issue(419);
        let mut store = Store::default();
        let attempt = |s: &mut Store, check| s.save(&issue, &issue.title, "Updated", check);
        assert_eq!(attempt(&mut store, false), Err(Problem::Denied));
        store.enabled = true;
        for invalid in [" ", "abc\ndef", "a\rb"] {
            assert_eq!(
                store.save(&issue, &issue.title, invalid, false),
                Err(Problem::Invalid)
            );
        }
        store.fault = Fault::Denied;
        assert_eq!(attempt(&mut store, false), Err(Problem::Denied));
        assert_eq!(store.writes, 0);
        store.fault = Fault::TimeoutBefore;
        assert_eq!(attempt(&mut store, false), Err(Problem::Retry));
        assert_eq!(attempt(&mut store, true), Err(Problem::Retry));
        assert_eq!(store.writes, 1);
        assert!(store.titles.is_empty());
        store.fault = Fault::TimeoutAfter;
        assert_eq!(attempt(&mut store, false), Ok(()));
        assert_eq!(attempt(&mut store, false), Ok(()));
        assert_eq!(store.writes, 2);
        assert_eq!(store.read(&issue), "Updated");
        for other in [
            crate::jira::load().unwrap().issue(419),
            crate::github::Replay::new().load().unwrap().issue(419),
        ] {
            assert_eq!(store.read(&other), other.title);
        }
        store.titles.clear();
        store.fault = Fault::Concurrent;
        assert_eq!(
            attempt(&mut store, false),
            Err(Problem::Conflict("Another change".into()))
        );
        assert_eq!(
            attempt(&mut store, false),
            Err(Problem::Conflict("Another change".into()))
        );
        assert_eq!(store.writes, 3);
    }

    #[gpui_kit::test]
    fn permission_discard_conflict_and_reconciliation(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut desk = None;
        let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
            let view = cx.new(|cx| Desk::new(w, cx));
            desk = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let desk = desk.unwrap();
        let mut v = VisualTestContext::from_window(window.into(), cx);
        v.simulate_accessibility_activation();
        v.simulate_keystrokes("secondary-shift-g enter");
        v.run_until_parked();
        v.simulate_keystrokes("e enter e");
        v.run_until_parked();
        v.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            let tree = w.debug_a11y_tree_json().unwrap();
            assert!(tree.contains("TextInput") && tree.contains("Title"));
            desk.update(cx, |s, cx| {
                let Some(Editor::Field { input, .. }) = &s.editor else {
                    panic!("field missing")
                };
                let input = input.clone();
                input.update(cx, |i, cx| i.set_value("Sample change", w, cx));
                s.trial.edits.busy = true;
                assert!(!s.request_close(w, cx));
                s.edit_action(Action::Save, w, cx);
                s.edit_action(Action::Cancel, w, cx);
                assert!(s.editor.is_some());
                assert_eq!(s.trial.edits.writes, 0);
                s.trial.edits.busy = false;
                let id = s.page.issue(419).identity;
                s.edit_action(Action::Discard, w, cx);
                assert!(s.editor.is_some());
                s.edit_action(Action::Cancel, w, cx);
                assert!(matches!(
                    s.editor,
                    Some(Editor::Field { discard: true, .. })
                ));
                s.edit_action(Action::Save, w, cx);
                assert_eq!(s.trial.edits.writes, 0);
                s.edit_action(Action::Keep, w, cx);
                assert_eq!(input.read(cx).value().as_ref(), "Sample change");
                let other = s.page.issue(402).identity;
                s.trial
                    .edits
                    .titles
                    .insert(other.clone(), s.page.issue(419).title);
                s.page.choose(402);
                s.edit_action(Action::Save, w, cx);
                assert_eq!(s.trial.edits.writes, 0);
                assert!(matches!(
                    s.editor,
                    Some(Editor::Field {
                        problem: Some(Problem::Denied),
                        ..
                    })
                ));
                s.trial.edits.titles.remove(&other);
                s.page.choose(419);
                s.trial
                    .edits
                    .titles
                    .insert(id.clone(), "Conflicting refresh".into());
                s.edit_action(Action::Save, w, cx);
                let Some(Editor::Field {
                    problem: Some(Problem::Conflict(title)),
                    ..
                }) = &s.editor
                else {
                    panic!("expected conflict")
                };
                assert_eq!(title, "Conflicting refresh");
                assert_eq!(input.read(cx).value().as_ref(), "Sample change");
                assert_eq!(s.trial.edits.writes, 0);
                s.do_it(DeskAction::Disconnect, w, cx);
                assert!(s.trial.connected());
                s.trial.edits.titles.remove(&id);
                s.trial.stale = Some("Stale");
                s.edit_action(Action::Save, w, cx);
                assert!(matches!(
                    &s.editor,
                    Some(Editor::Field {
                        problem: Some(Problem::Denied),
                        ..
                    })
                ));
                assert_eq!(s.trial.edits.writes, 0);
                s.trial.stale = None;
                s.trial.edits.fault = Fault::Unreadable;
                s.edit_action(Action::Save, w, cx);
                assert!(matches!(
                    &s.editor,
                    Some(Editor::Field {
                        problem: Some(Problem::Unknown),
                        ..
                    })
                ));
                assert_ne!(s.page.issue(419).title, "Sample change");
                s.edit_action(Action::Check, w, cx);
                assert!(s.editor.is_some());
                s.trial.edits.fault = Fault::None;
                s.edit_action(Action::Save, w, cx);
                assert!(s.editor.is_some());
                s.edit_action(Action::Check, w, cx);
                assert_eq!(s.trial.edits.writes, 1);
                assert!(s.editor.is_none());
                assert_eq!(s.page.issue(419).title, "Sample change");
                s.do_it(DeskAction::Tab(500), w, cx);
                s.do_it(DeskAction::Back, w, cx);
                s.edit_action(Action::Open, w, cx);
                let Some(Editor::Field { input, .. }) = &s.editor else {
                    panic!()
                };
                assert_eq!(input.read(cx).value().as_ref(), "Sample change");
                input.update(cx, |i, cx| i.set_value("Fresh", w, cx));
                s.edit_action(Action::Save, w, cx);
                s.do_it(DeskAction::Forward, w, cx);
                assert_eq!(s.page.issue(419).title, "Fresh");
                s.do_it(DeskAction::Back, w, cx);
                s.edit_action(Action::Open, w, cx);
                s.edit_action(Action::Cancel, w, cx);
                assert!(s.editor.is_none());
                let linked = s.page.links_for(419)[0].0;
                s.do_it(DeskAction::Move(linked), w, cx);
                s.edit_action(Action::Open, w, cx);
                assert!(s.editor.is_none());
                s.do_it(DeskAction::Disconnect, w, cx);
                assert!(s.trial.edits.titles.is_empty() && !s.trial.edits.enabled);
                assert_eq!(s.page.issue(419).title, "Recover interrupted transfers");
            });
        });
    }

    fn open_trial(cx: &mut TestAppContext) -> (Entity<Desk>, VisualTestContext) {
        cx.update(gpui_kit::init);
        let mut desk = None;
        let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
            let view = cx.new(|cx| Desk::new(w, cx));
            desk = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let mut v = VisualTestContext::from_window(window.into(), cx);
        v.simulate_keystrokes("secondary-shift-g enter");
        v.run_until_parked();
        v.simulate_keystrokes("e enter e");
        v.run_until_parked();
        (desk.unwrap(), v)
    }

    fn field(s: &Desk) -> Entity<InputState> {
        let Some(Editor::Field { input, .. }) = &s.editor else {
            panic!("field missing")
        };
        input.clone()
    }

    #[gpui_kit::test]
    fn pasted_title_saves_without_surrounding_space(cx: &mut TestAppContext) {
        let (desk, mut v) = open_trial(cx);
        v.write_to_clipboard(ClipboardItem::new_string("Resume\nuploads\n".into()));
        v.simulate_keystrokes("secondary-a secondary-v");
        v.update(|w, cx| {
            desk.update(cx, |s, cx| {
                assert_eq!(field(s).read(cx).value().as_ref(), "Resume uploads ");
                s.edit_action(Action::Save, w, cx);
                assert!(s.editor.is_none());
                assert_eq!(s.page.issue(419).title, "Resume uploads");
            })
        });
    }

    #[gpui_kit::test]
    fn untouched_padded_title_sends_no_write(cx: &mut TestAppContext) {
        let (desk, mut v) = open_trial(cx);
        v.update(|w, cx| {
            desk.update(cx, |s, cx| {
                s.edit_action(Action::Cancel, w, cx);
                let identity = s.page.issue(419).identity;
                s.trial.edits.titles.insert(identity, "Fix upload ".into());
                s.page.apply_titles(&s.trial.edits.titles);
                s.edit_action(Action::Open, w, cx);
                assert_eq!(field(s).read(cx).value().as_ref(), "Fix upload ");
                assert!(s.request_close(w, cx));
                s.edit_action(Action::Save, w, cx);
                assert!(s.editor.is_none());
                assert_eq!(s.trial.edits.writes, 0);
                assert_eq!(s.page.issue(419).title, "Fix upload ");
            })
        });
    }

    #[gpui_kit::test]
    fn discard_prompt_matches_what_save_would_change(cx: &mut TestAppContext) {
        let (desk, mut v) = open_trial(cx);
        v.update(|w, cx| {
            desk.update(cx, |s, cx| {
                let original = s.page.issue(419).title;
                for (draft, changed) in [
                    (format!(" {original} "), false),
                    (format!("{original}s"), true),
                    ("  ".into(), true),
                ] {
                    if s.editor.is_none() {
                        s.edit_action(Action::Open, w, cx);
                    }
                    field(s).update(cx, |i, cx| i.set_value(draft, w, cx));
                    assert_eq!(s.request_close(w, cx), !changed);
                    if changed {
                        s.edit_action(Action::Keep, w, cx);
                    }
                    s.edit_action(Action::Cancel, w, cx);
                    assert_eq!(s.editor.is_some(), changed);
                    if changed {
                        s.edit_action(Action::Discard, w, cx);
                    }
                    assert!(s.editor.is_none());
                }
                assert_eq!(s.trial.edits.writes, 0);
            })
        });
    }

    #[gpui_kit::test]
    fn an_unconfirmed_title_stays_so_while_it_cannot_be_checked(cx: &mut TestAppContext) {
        let (desk, mut v) = open_trial(cx);
        v.simulate_accessibility_activation();
        let mut check = |stale: Option<&'static str>, fault| {
            v.update(|w, cx| {
                desk.update(cx, |s, cx| {
                    if s.trial.edits.writes == 0 {
                        field(s).update(cx, |i, cx| i.set_value("Revised", w, cx));
                        s.trial.edits.fault = Fault::Unreadable;
                        s.edit_action(Action::Save, w, cx);
                    }
                    s.trial.edits.fault = fault;
                    s.trial.stale = stale;
                    s.edit_action(Action::Check, w, cx);
                    assert_eq!(s.trial.edits.writes, 1);
                });
                w.refresh();
                w.draw(cx).clear(cx);
                let is_unknown = matches!(
                    desk.read(cx).editor,
                    Some(Editor::Field { problem: Some(Problem::Unknown), .. })
                );
                (is_unknown, w.debug_a11y_tree_json().unwrap())
            })
        };
        let (is_unknown, said) = check(Some("Stale"), Fault::None);
        let told = "Save unconfirmed, and Canopy can't check it right now. \
            Editing is off until this tree updates. Try Check again later, or look at the issue in";
        assert!(is_unknown && said.contains(told), "{said}");
        assert!(!said.contains("Edit access unavailable"));
        let (is_unknown, said) = check(None, Fault::Unreadable);
        assert!(is_unknown && said.contains("Save unconfirmed. Check before retrying."), "{said}");
        let (is_unknown, said) = check(None, Fault::None);
        assert!(!is_unknown && said.contains("Saved in this sample"), "{said}");
    }

    #[gpui_kit::test]
    fn undo_survives_a_locked_draft(cx: &mut TestAppContext) {
        let (desk, mut v) = open_trial(cx);
        v.simulate_accessibility_activation();
        let draw = |v: &mut VisualTestContext| {
            v.run_until_parked();
            v.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
                w.debug_a11y_tree_json().unwrap()
            })
        };
        v.write_to_clipboard(ClipboardItem::new_string("Revised".into()));
        v.simulate_keystrokes("secondary-a secondary-v");
        let original = v.update(|_, cx| desk.read(cx).page.issue(419).title);
        v.update(|w, cx| {
            desk.update(cx, |s, cx| {
                s.trial.edits.fault = Fault::Unreadable;
                s.edit_action(Action::Save, w, cx);
                assert!(matches!(
                    s.editor,
                    Some(Editor::Field {
                        problem: Some(Problem::Unknown),
                        ..
                    })
                ));
            })
        });
        let locked = draw(&mut v);
        assert!(locked.contains("Title: Revised") && !locked.contains("TextInput"));
        v.simulate_keystrokes("x");
        v.update(|w, cx| {
            desk.update(cx, |s, cx| {
                let Some(Editor::Field { problem, input, .. }) = &mut s.editor else {
                    panic!("field missing")
                };
                *problem = Some(Problem::Retry);
                input.update(cx, |i, cx| i.focus(w, cx));
                cx.notify();
            })
        });
        assert!(draw(&mut v).contains("TextInput"));
        let value = |v: &mut VisualTestContext| {
            v.update(|_, cx| field(desk.read(cx)).read(cx).value().to_string())
        };
        assert_eq!(value(&mut v), "Revised");
        v.simulate_keystrokes("secondary-z");
        assert_eq!(value(&mut v), original);
    }
}
