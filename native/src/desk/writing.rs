//! Writing a comment on the selected issue or changing its description, and the drafts of both.

use super::{
    edit::{Action, Editor},
    *,
};
use crate::{
    commands::Plan,
    texts::{Kept, Kind, TextProblem, is_same},
};
use gpui_kit::component::input::TextareaState;
use std::time::Duration;

#[path = "writing_panel.rs"]
mod panel;
#[path = "writing_sample.rs"]
mod sample;
#[cfg(feature = "pilot")]
#[path = "writing_shelf.rs"]
mod shelf;
pub(super) use sample::Texts;
#[cfg(feature = "pilot")]
pub(super) use shelf::Shelf;

/// How long typing has to pause before the draft is saved.
const PAUSE: Duration = Duration::from_millis(500);
const GONE: &str = "The issue isn’t selected in this tree anymore. Close this and find it again.";

/// The card for a comment or description.
pub(super) struct Writing {
    kind: Kind,
    /// The issue as the tree had it when the card opened.
    issue: Issue,
    stage: Stage,
    /// Whether the question before a draft is lost is on screen.
    pub(super) discard: bool,
    pub(super) close_after_discard: bool,
    card: ScrollHandle,
    /// Whether the person came from the search field of the tree.
    from_search: bool,
}

enum Stage {
    /// Waits for the draft, or for the provider. Dropping the task also drops the answer.
    Opening(#[expect(dead_code, reason = "dropping it would stop it")] Task<()>),
    /// There is nothing to write in, and why.
    Blocked(Obstacle),
    Open(Box<Sheet>),
    /// The card closes once the draft is gone.
    #[cfg(feature = "pilot")]
    Discarding(#[expect(dead_code, reason = "dropping it would stop it")] Task<()>),
}

enum Obstacle {
    /// The description has formatting that Canopy can't keep.
    Formatted,
    /// The description couldn't be read.
    Unread(&'static str),
    /// The saved draft can't be used.
    #[cfg(feature = "pilot")]
    Draft { why: &'static str, damaged: bool },
}

/// The text a person works on.
struct Sheet {
    input: Entity<TextareaState>,
    _typed: Subscription,
    /// What the provider had when the person started.
    base: String,
    /// The text while it can't be changed. Locking `input` would clear what can be undone.
    locked: Option<Entity<TextareaState>>,
    /// The description that someone else wrote meanwhile.
    theirs: Option<Entity<TextareaState>>,
    problem: Option<TextProblem>,
    /// Whether the last try to send failed and the person wasn't asked to leave since.
    failed: bool,
    /// Whether something was typed since the draft was last handed over to be saved.
    changed: bool,
    pause: Option<Task<()>>,
    /// The save of the draft that is under way.
    saving: Option<Task<()>>,
    /// Why the draft isn't saved.
    unkept: Option<&'static str>,
    /// Whether there is a saved draft of this text, or of an earlier state of it.
    kept: bool,
    /// Whether the card closes once the draft is saved.
    closing: bool,
}

impl Writing {
    fn provider(&self) -> Provider {
        self.issue.identity.project.connection.provider
    }
    fn sheet(&self) -> Option<&Sheet> {
        match &self.stage {
            Stage::Open(sheet) => Some(sheet),
            _ => None,
        }
    }
    fn is_unknown(&self) -> bool {
        self.sheet().is_some_and(Sheet::is_unknown)
    }
    /// What there is to keep of the text: nothing for an empty comment or the old description.
    fn draft(&self, cx: &App) -> Option<Kept> {
        let sheet = self.sheet()?;
        let text = sheet.input.read(cx).value().to_string();
        let empty = match self.kind {
            Kind::Comment => text.trim().is_empty(),
            Kind::Description => is_same(&text, &sheet.base),
        };
        (!empty).then(|| Kept {
            text,
            base: sheet.base.clone(),
            sent: false,
        })
    }
    pub(super) fn has_text(&self, cx: &App) -> bool {
        self.draft(cx).is_some()
    }
    fn can_discard(&self) -> bool {
        match &self.stage {
            Stage::Open(sheet) => sheet.kept || sheet.changed || sheet.unkept.is_some(),
            #[cfg(feature = "pilot")]
            Stage::Blocked(Obstacle::Draft { damaged, .. }) => *damaged,
            _ => false,
        }
    }

    /// What the card offers: its main answer, if it has one, and the way out.
    pub(super) fn answers(&self) -> (Option<(&'static str, Action)>, (&'static str, Action)) {
        if self.discard {
            let is_open = self.sheet().is_some() && !self.is_unknown();
            let keep = if is_open { "Keep editing" } else { "Keep draft" };
            return (Some(("Discard draft", Action::Discard)), (keep, Action::Keep));
        }
        let main = match &self.stage {
            Stage::Open(sheet) => Some(match &sheet.problem {
                Some(problem) if problem.is_unknown() => ("Check", Action::Check),
                Some(TextProblem::Conflict(_)) => ("Use my draft anyway", Action::Overwrite),
                Some(TextProblem::Retry | TextProblem::Held(_)) => ("Retry", Action::Save),
                _ if self.kind == Kind::Comment => ("Add comment", Action::Save),
                _ => (Command::SendText.name(), Action::Save),
            }),
            Stage::Blocked(Obstacle::Unread(_)) => Some(("Try again", Action::Save)),
            _ => None,
        };
        (main, ("Close", Action::Cancel))
    }
}

#[cfg(feature = "pilot")]
impl Writing {
    /// Whether something is being written to the disk.
    pub(super) fn is_saving(&self) -> bool {
        matches!(self.stage, Stage::Discarding(_))
            || self.sheet().is_some_and(|sheet| sheet.saving.is_some())
    }
    /// Whether going away now would lose something.
    pub(super) fn is_unkept(&self) -> bool {
        self.sheet().is_some_and(|sheet| {
            sheet.changed || sheet.saving.is_some() || sheet.unkept.is_some()
        })
    }
    /// Whether the person should see what went wrong before the app goes away.
    pub(super) fn has_failed(&self) -> bool {
        self.sheet().is_some_and(|sheet| sheet.failed)
    }
}

impl Sheet {
    fn is_unknown(&self) -> bool {
        self.problem.as_ref().is_some_and(TextProblem::is_unknown)
    }
}

/// A box with `text` that starts at its top.
fn text_box(text: &str, w: &mut Window, cx: &mut Context<Desk>) -> Entity<TextareaState> {
    let text = text.to_owned();
    cx.new(|cx| TextareaState::new(w, cx).default_value(text))
}

impl Desk {
    fn writing(&self) -> Option<&Writing> {
        match &self.editor {
            Some(Editor::Write(writing)) => Some(writing),
            _ => None,
        }
    }
    fn writing_mut(&mut self) -> Option<&mut Writing> {
        match &mut self.editor {
            Some(Editor::Write(writing)) => Some(writing),
            _ => None,
        }
    }
    fn sheet_mut(&mut self) -> Option<&mut Sheet> {
        match &mut self.writing_mut()?.stage {
            Stage::Open(sheet) => Some(sheet),
            _ => None,
        }
    }

    /// The words that start to write something about `issue`.
    fn writing_name(&self, issue: &Issue, kind: Kind) -> &'static str {
        match (kind, self.trial.edits.has_draft(issue, kind)) {
            (Kind::Comment, false) => "Add comment",
            (Kind::Comment, true) => "Continue comment",
            (Kind::Description, false) => "Edit description",
            (Kind::Description, true) => "Continue description",
        }
    }

    /// Opening the card, or why that can't be done.
    pub(super) fn writing_plan(&self, kind: Kind) -> Option<Plan<DeskAction>> {
        if !self.trial.connected() || self.trial.review && !self.live_edit_account() {
            return None;
        }
        let n = self.page.selected;
        let name = self.writing_name(&self.page.issue(n), kind);
        Some(
            Plan::to(DeskAction::Edit(Action::Write(kind)))
                .named(format!("{name}…"))
                .unless(!self.rows.iter().any(|row| row.id == n), offers::NO_ISSUE)
                .unless(!self.writable(), "The selected issue can’t be edited here."),
        )
    }

    /// Whether the card on screen has a draft that can be discarded.
    pub(super) fn can_discard_draft(&self) -> bool {
        self.writing().is_some_and(|writing| !writing.discard && writing.can_discard())
    }

    /// Starts to write, once editing is allowed.
    pub(super) fn open_writing(&mut self, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        let from_search = self.input.focus_handle(cx).is_focused(w);
        self.menu = None;
        self.notice = None;
        self.editor = Some(Editor::Write(Box::new(Writing {
            kind,
            issue: self.page.issue(self.page.selected),
            stage: Stage::Opening(Task::ready(())),
            discard: false,
            close_after_discard: false,
            card: ScrollHandle::new(),
            from_search,
        })));
        self.focus.focus(w, cx);
        self.find_draft(w, cx);
        cx.notify();
    }

    /// Opens an empty comment on the selected issue.
    #[cfg(all(test, feature = "pilot"))]
    pub(crate) fn start_comment(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.trial.edits.enabled = true;
        self.edit_action(Action::Write(Kind::Comment), w, cx);
    }

    fn find_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "pilot")]
        if self.trial.edits.shelf.is_some() {
            return self.load_draft(w, cx);
        }
        let Some(writing) = self.writing() else {
            return;
        };
        let draft = self.trial.edits.texts.draft(&writing.issue, writing.kind);
        self.start_from(draft, w, cx);
    }

    /// Goes on with a draft, or starts from what the issue has.
    fn start_from(&mut self, draft: Option<Kept>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = self.writing() else {
            return;
        };
        match (draft, writing.kind) {
            (Some(draft), _) => self.write_on(draft, true, w, cx),
            (None, Kind::Comment) => {
                let empty = Kept { text: String::new(), base: String::new(), sent: false };
                self.write_on(empty, false, w, cx)
            }
            (None, Kind::Description) => self.read_description(w, cx),
        }
    }

    /// Asks for the description as it can be edited. The tree only has a readable form of it.
    fn read_description(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let away = self.unsendable();
        let Some(writing) = self.writing_mut() else {
            return;
        };
        if let Some(reason) = away {
            writing.stage = Stage::Blocked(Obstacle::Unread(reason));
            cx.notify();
            return;
        }
        writing.stage = Stage::Opening(Task::ready(()));
        let issue = writing.issue.clone();
        #[cfg(feature = "pilot")]
        if let Some((account, edits)) = self.trial.edits.live() {
            let read = cx.background_spawn(async move { (edits.description)(&account, &issue) });
            let read = cx.spawn_in(w, async move |this, cx| {
                let found = read.await;
                let _ = this.update_in(cx, |s, w, cx| s.description_read(found, w, cx));
            });
            if let Some(writing) = self.writing_mut() {
                writing.stage = Stage::Opening(read);
            }
            cx.notify();
            return;
        }
        let found = self.trial.edits.description(&issue);
        self.description_read(found, w, cx);
    }

    fn description_read(
        &mut self,
        found: Result<Option<String>, &'static str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let obstacle = match found {
            Ok(Some(text)) => {
                let same = Kept { base: text.clone(), text, sent: false };
                return self.write_on(same, false, w, cx);
            }
            Ok(None) => Obstacle::Formatted,
            Err(reason) => Obstacle::Unread(reason),
        };
        if let Some(writing) = self.writing_mut() {
            writing.stage = Stage::Blocked(obstacle);
        }
        cx.notify();
    }

    fn write_on(&mut self, from: Kept, kept: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = self.writing() else {
            return;
        };
        let unsettled = self.trial.edits.texts.unsettled.contains(&writing.issue.identity);
        let unknown = from.sent || writing.kind == Kind::Description && kept && unsettled;
        let input = text_box(&from.text, w, cx);
        if writing.kind == Kind::Comment {
            let end = from.text.len();
            input.update(cx, |input, cx| input.set_selected_range(end..end, cx));
        }
        let typed = cx.subscribe_in(&input, w, |s: &mut Self, _, event, w, cx| {
            if matches!(event, InputEvent::Change) {
                s.typed(w, cx)
            }
        });
        let locked = unknown.then(|| text_box(&from.text, w, cx));
        if let Some(writing) = self.writing_mut() {
            writing.stage = Stage::Open(Box::new(Sheet {
                input,
                _typed: typed,
                base: from.base,
                locked,
                theirs: None,
                problem: unknown.then_some(TextProblem::Unknown),
                failed: false,
                changed: false,
                pause: None,
                saving: None,
                unkept: None,
                kept,
                closing: false,
            }));
        }
        self.focus_writing(w, cx);
        cx.notify();
    }

    /// Gives the focus to the text if it can be changed, and to the card otherwise.
    pub(super) fn focus_writing(&self, w: &mut Window, cx: &mut Context<Self>) {
        let busy = self.trial.edits.is_busy();
        let writing = self.writing().filter(|writing| !writing.discard && !busy);
        match writing.and_then(Writing::sheet).filter(|sheet| sheet.locked.is_none()) {
            Some(sheet) => sheet.input.update(cx, |input, cx| input.focus(w, cx)),
            None => self.focus.focus(w, cx),
        }
    }

    fn typed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheet_mut() else {
            return;
        };
        (sheet.changed, sheet.closing) = (true, false);
        // What was wrong with the text may not be wrong anymore. The rest stays true.
        if matches!(
            sheet.problem,
            Some(
                TextProblem::Invalid
                    | TextProblem::TooLong
                    | TextProblem::Refused
                    | TextProblem::Held(_)
                    | TextProblem::Retry
                    | TextProblem::Earlier(_)
            )
        ) {
            sheet.problem = None;
        }
        sheet.pause = Some(cx.spawn_in(w, async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update_in(cx, |s, w, cx| s.keep_draft(w, cx));
        }));
        cx.notify();
    }

    /// Saves what was typed since the last time.
    fn keep_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheet_mut().filter(|sheet| sheet.changed) else {
            return;
        };
        (sheet.changed, sheet.pause) = (false, None);
        let writing = self.writing().unwrap();
        let (issue, kind, draft) = (writing.issue.clone(), writing.kind, writing.draft(cx));
        let kept = draft.is_some();
        #[cfg(feature = "pilot")]
        if let Some(shelf) = self.trial.edits.shelf.clone() {
            let saved = shelf.save(issue, kind, draft, cx);
            let saving = cx.spawn_in(w, async move |this, cx| {
                let saved = saved.await;
                let _ = this.update_in(cx, |s, w, cx| s.draft_saved(kept, saved, w, cx));
            });
            if let Some(sheet) = self.sheet_mut() {
                sheet.saving = Some(saving);
            }
            cx.notify();
            return;
        }
        self.trial.edits.texts.keep(&issue, kind, draft);
        self.draft_saved(kept, Ok(()), w, cx);
    }

    fn draft_saved(
        &mut self,
        kept: bool,
        saved: Result<(), &'static str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sheet) = self.sheet_mut() else {
            return;
        };
        sheet.saving = None;
        let closing = std::mem::take(&mut sheet.closing);
        match saved {
            Ok(()) => {
                (sheet.unkept, sheet.kept) = (None, kept);
                if closing {
                    self.close_writing(w, cx);
                }
            }
            Err(reason) => {
                (sheet.unkept, sheet.changed) = (Some(reason), true);
                if closing && let Some(writing) = self.writing_mut() {
                    writing.discard = true;
                    self.focus.focus(w, cx);
                }
            }
        }
        cx.notify();
    }

    /// Closes the card once its draft is saved.
    fn leave_writing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.keep_draft(w, cx);
        match self.sheet_mut() {
            Some(sheet) if sheet.saving.is_some() => sheet.closing = true,
            _ => self.close_writing(w, cx),
        }
    }

    fn close_writing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Editor::Write(writing)) = self.editor.take_if(|e| matches!(e, Editor::Write(_)))
        else {
            return;
        };
        if writing.from_search {
            self.input.update(cx, |input, cx| input.focus(w, cx));
        } else {
            self.focus.focus(w, cx);
        }
        #[cfg(feature = "pilot")]
        self.list_drafts(cx);
        cx.notify();
    }

    fn discard_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = self.writing_mut() else {
            return;
        };
        writing.discard = false;
        let (issue, kind) = (writing.issue.clone(), writing.kind);
        let leave = writing.close_after_discard;
        if kind == Kind::Description {
            self.trial.edits.texts.unsettled.remove(&issue.identity);
        }
        #[cfg(feature = "pilot")]
        if let Some(shelf) = self.trial.edits.shelf.clone() {
            let removed = shelf.save(issue, kind, None, cx);
            let task = cx.spawn_in(w, async move |this, cx| {
                let removed = removed.await;
                let _ = this.update_in(cx, |s, w, cx| {
                    s.close_writing(w, cx);
                    s.notice = removed.err();
                });
            });
            if let Some(writing) = self.writing_mut() {
                writing.stage = Stage::Discarding(task);
            }
            self.focus.focus(w, cx);
            return;
        }
        self.trial.edits.texts.keep(&issue, kind, None);
        self.close_writing(w, cx);
        if leave {
            w.remove_window();
        }
    }

    /// Why nothing about the issue on the card can be asked or sent now.
    fn unsendable(&self) -> Option<&'static str> {
        let selected = self.page.issue(self.page.selected).identity;
        let gone = self.writing().is_none_or(|writing| writing.issue.identity != selected);
        gone.then_some(GONE).or(self.unchecked())
    }

    /// Sends the text, or only asks whether it arrived.
    fn send_text(&mut self, check_only: bool, w: &mut Window, cx: &mut Context<Self>) {
        let away = self.unsendable();
        let Some(writing) = self.writing() else {
            return;
        };
        let (issue, kind, provider) = (writing.issue.clone(), writing.kind, writing.provider());
        let Some(sheet) = writing.sheet() else {
            return;
        };
        let (text, base) = (sheet.input.read(cx).value().to_string(), sheet.base.clone());
        #[cfg(feature = "pilot")]
        let before = sheet.unkept.map_or(Ok(()), Err);
        cx.notify();
        if !check_only {
            if kind == Kind::Description && is_same(&text, &base) {
                // Nothing to save, and no reason to stay.
                return self.leave_writing(w, cx);
            }
            let blank = kind == Kind::Comment && text.trim().is_empty();
            let wrong = blank.then_some(TextProblem::Invalid);
            let wrong = wrong.or_else(|| TextProblem::of(provider, &text));
            let wrong = wrong.or(away.map(TextProblem::Held));
            if let Some(problem) = wrong {
                if let Some(sheet) = self.sheet_mut() {
                    sheet.problem = Some(problem);
                }
                return self.focus_writing(w, cx);
            }
        } else if away.is_some() {
            // Whether the text arrived is still unknown. The card says so.
            return;
        }
        #[cfg(feature = "pilot")]
        if let Some(sending) =
            self.send_live(&issue, kind, (&base, &text), check_only, before, cx)
        {
            let locked = text_box(&text, w, cx);
            if let Some(sheet) = self.sheet_mut() {
                // A save of the draft that is still under way is older than this one.
                (sheet.pause, sheet.saving, sheet.changed) = (None, None, false);
                sheet.locked = Some(locked);
            }
            self.trial.edits.begin();
            self.focus.focus(w, cx);
            cx.spawn_in(w, async move |this, cx| {
                let (kept, result) = sending.await;
                let _ = this.update_in(cx, |s, w, cx| {
                    s.trial.edits.end();
                    s.text_sent(kept, result, check_only, w, cx)
                });
            })
            .detach();
            return;
        }
        let result = match kind {
            Kind::Comment => self.trial.edits.send_comment(&issue, &text, check_only),
            Kind::Description => {
                self.trial.edits.save_description(&issue, &base, &text, check_only)
            }
        };
        let kept = result.is_err().then(|| Kept {
            text,
            base,
            sent: result.as_ref().is_err_and(TextProblem::is_unknown),
        });
        self.trial.edits.texts.keep(&issue, kind, kept);
        self.text_sent(Ok(()), result, check_only, w, cx);
    }

    /// Takes in what became of the text. `kept` says whether its draft is as it should be.
    fn text_sent(
        &mut self,
        kept: Result<(), &'static str>,
        result: Result<Option<String>, TextProblem>,
        check_only: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(writing) = self.writing() else {
            return;
        };
        let (identity, kind) = (writing.issue.identity.clone(), writing.kind);
        let Some(sheet) = writing.sheet() else {
            return;
        };
        let text = sheet.input.read(cx).value().to_string();
        let unknown = result.as_ref().is_err_and(TextProblem::is_unknown);
        if kind == Kind::Description {
            let unsettled = &mut self.trial.edits.texts.unsettled;
            if unknown {
                unsettled.insert(identity.clone());
            } else {
                unsettled.remove(&identity);
            }
        }
        let problem = match result {
            Ok(now) => {
                self.close_writing(w, cx);
                match kind {
                    Kind::Comment => self.show_comment(&identity, &text, check_only, cx),
                    Kind::Description => {
                        self.show_description(&identity, &now.unwrap_or(text), cx)
                    }
                }
                let said = match (kind, self.live_edit_account()) {
                    (Kind::Comment, true) => "Comment added",
                    (Kind::Comment, false) => "Comment added in this trial",
                    (Kind::Description, true) => "Saved and verified",
                    (Kind::Description, false) => "Saved in this trial",
                };
                self.notice = Some(said);
                #[cfg(feature = "pilot")]
                if let Err(left) = kept {
                    self.notice = Some(crate::live::intern_name(&format!("{said}. {left}")));
                }
                return;
            }
            Err(problem) => problem,
        };
        let theirs = match &problem {
            TextProblem::Conflict(now) => {
                self.show_description(&identity, now, cx);
                Some(text_box(now, w, cx))
            }
            TextProblem::Earlier(added) => {
                self.show_comment(&identity, added, check_only, cx);
                None
            }
            _ => None,
        };
        let locked = unknown.then(|| text_box(&text, w, cx));
        if let Some(sheet) = self.sheet_mut() {
            (sheet.locked, sheet.theirs) = (locked, theirs);
            (sheet.kept, sheet.failed) = (kept.is_ok(), true);
            (sheet.unkept, sheet.changed) = (kept.err(), kept.is_err());
            sheet.problem = Some(problem);
        }
        if self.sheet_mut().is_some_and(|sheet| sheet.theirs.is_some()) {
            // Typing goes on only once the person has seen the other text.
            self.focus.focus(w, cx);
        } else {
            self.focus_writing(w, cx);
        }
        cx.notify();
    }

    /// Shows a new description wherever the issue appears.
    fn show_description(&mut self, identity: &Identity, text: &str, cx: &mut Context<Self>) {
        let text = self.readable(text);
        self.show_text(identity, cx, |issue| match &mut issue.body {
            Description::Text(old) | Description::Rich(old) => old.clone_from(&text),
            Description::Unavailable => issue.body = Description::Text(text.clone()),
            Description::Loading | Description::NotSaved => {}
        });
    }

    /// Shows a new comment wherever the issue appears. One that was only `found` may be there
    /// already.
    fn show_comment(
        &mut self,
        identity: &Identity,
        text: &str,
        found: bool,
        cx: &mut Context<Self>,
    ) {
        let name = self.me().map(|me| me.name).unwrap_or_default();
        let comment = match (identity.project.connection.provider, self.live_edit_account()) {
            (Provider::Github, _) => self.readable(&format!("@{name}: {text}")),
            (Provider::Jira, false) => format!("{name}: {text}"),
            // The time comes with the next update.
            (Provider::Jira, true) => format!("{name}\n{text}"),
        };
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let (start, end) = (words(&name), format!(" {}", words(text)));
        let is_there = |shown: &String| {
            let words = words(shown);
            // Jira's have the time in between.
            shown == &comment || words.starts_with(&start) && words.ends_with(&end)
        };
        self.show_text(identity, cx, |issue| {
            if found && issue.comments.iter().any(is_there) {
                return;
            }
            if !matches!(issue.body, Description::Loading | Description::NotSaved) {
                issue.comments.push(comment.clone());
            }
        });
    }

    fn show_text(
        &mut self,
        identity: &Identity,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Issue),
    ) {
        self.change_everywhere(|page| page.with_issue(identity, &change), cx);
        #[cfg(feature = "pilot")]
        if let Some(id) = self.page.formal_id(identity)
            && matches!(self.page.issue(id).body, Description::Loading | Description::NotSaved)
        {
            cx.emit(freshness::RefreshAsked);
        }
    }

    /// Text as the tree shows it.
    fn readable(&self, text: &str) -> String {
        #[cfg(feature = "pilot")]
        if self.live_edit_account() && self.page.provider() == Provider::Github {
            return crate::live::readable_markdown(text);
        }
        text.to_owned()
    }

    /// The buttons, keys and commands of the card.
    pub(super) fn writing_action(
        &mut self,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let can_discard = self.can_discard_draft();
        let Some(writing) = self.writing_mut() else {
            return;
        };
        if writing.discard {
            match action {
                Action::Discard => self.discard_draft(w, cx),
                Action::Cancel | Action::Keep => {
                    (writing.discard, writing.close_after_discard) = (false, false);
                    self.focus_writing(w, cx);
                }
                _ => return,
            }
            cx.notify();
            return;
        }
        let unread = matches!(writing.stage, Stage::Blocked(Obstacle::Unread(_)));
        let (unknown, conflict) = match writing.sheet().and_then(|sheet| sheet.problem.as_ref()) {
            Some(TextProblem::Conflict(now)) => (false, Some(now.clone())),
            problem => (problem.is_some_and(TextProblem::is_unknown), None),
        };
        match (action, conflict) {
            #[cfg(feature = "pilot")]
            (Action::Cancel, _) if matches!(writing.stage, Stage::Discarding(_)) => return,
            (Action::Cancel, _) => self.leave_writing(w, cx),
            (Action::Discard, _) if can_discard => {
                writing.discard = true;
                self.focus.focus(w, cx);
            }
            (Action::Save, _) if unread => self.read_description(w, cx),
            (Action::Save, None) if !unknown => self.send_text(false, w, cx),
            (Action::Check, _) if unknown => self.send_text(true, w, cx),
            (Action::Overwrite, Some(seen)) => {
                if let Some(sheet) = self.sheet_mut() {
                    (sheet.base, sheet.problem, sheet.theirs) = (seen, None, None);
                    sheet.changed = true;
                }
                self.send_text(false, w, cx);
            }
            _ => return,
        }
        cx.notify();
    }
}

#[cfg(test)]
#[path = "writing_tests.rs"]
mod tests;

#[cfg(all(test, feature = "pilot"))]
#[path = "writing_live_tests.rs"]
mod live_tests;
