//! The drafts of a saved account, on this computer's disk.

use super::*;
use crate::{
    accounts::text::Arrival,
    drafts::{Drafts, Listed, NEWER, NOT_SAVED},
    live::Check,
    saved_trees::{Permit, Turn},
};

#[derive(Clone)]
pub(in super::super) struct Shelf {
    pub(super) drafts: Drafts,
    permit: Permit,
    listed: Rc<Listed>,
}

/// Whether the draft is as it should be, and what became of the text. After a description was
/// saved, that is what the provider has now.
type Sent = (Check<()>, Result<Option<String>, TextProblem>);

fn write(
    (drafts, permit): (&Drafts, &Permit),
    issue: &Issue,
    kind: Kind,
    draft: Option<&Kept>,
    turn: Turn,
) -> Check<()> {
    match draft {
        Some(draft) => {
            let base = (kind == Kind::Description).then_some(draft.base.as_str());
            drafts.put(permit, issue, &draft.text, base, turn)
        }
        None => drafts.remove(permit, issue, kind, turn),
    }
}

/// The same, but `None` if the disk takes too long. That way a stuck disk can't keep the card or
/// the app open.
fn write_in_time(
    drafts: &Drafts,
    permit: &Permit,
    issue: &Issue,
    kind: Kind,
    draft: Option<Kept>,
    turn: Turn,
) -> Option<Check<()>> {
    let (permit, issue) = (permit.clone(), issue.clone());
    drafts.in_time(
        move |drafts| write((drafts, &permit), &issue, kind, draft.as_ref(), turn),
        |_, _| (),
    )
}

impl Shelf {
    pub(in super::super) fn new(drafts: Drafts, permit: Permit) -> Self {
        Self { drafts, permit, listed: Rc::default() }
    }

    /// Saves a draft, or removes it if there is none now, away from the window.
    pub(super) fn save(
        &self,
        issue: Issue,
        kind: Kind,
        draft: Option<Kept>,
        cx: &App,
    ) -> impl Future<Output = Check<()>> + use<> {
        let (drafts, permit, turn) = (self.drafts.clone(), self.permit.clone(), Turn::next());
        cx.background_spawn(async move {
            let late = if draft.is_some() { NOT_SAVED } else { drafts.left(&permit, &issue, kind) };
            write_in_time(&drafts, &permit, &issue, kind, draft, turn).unwrap_or(Err(late))
        })
    }
}

impl super::super::edit::Store {
    pub(super) fn has_draft(&self, issue: &Issue, kind: Kind) -> bool {
        match &self.shelf {
            Some(shelf) => shelf.listed.has(issue, kind),
            None => self.texts.draft(issue, kind).is_some(),
        }
    }
}

impl Desk {
    /// Finds out which issues have drafts, for the words on their buttons.
    pub(in super::super) fn list_drafts(&mut self, cx: &mut Context<Self>) {
        let Some(Shelf { drafts, permit, .. }) = self.trial.edits.shelf.clone() else {
            return;
        };
        let list = cx.background_spawn(async move { drafts.list(&permit) });
        cx.spawn(async move |this, cx| {
            let listed = list.await;
            let _ = this.update(cx, |s, cx| {
                if let Some(shelf) = &mut s.trial.edits.shelf {
                    shelf.listed = Rc::new(listed);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn load_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let shelf = self.trial.edits.shelf.clone();
        let Some((Shelf { drafts, permit, .. }, writing)) = shelf.zip(self.writing_mut()) else {
            return;
        };
        let (issue, kind) = (writing.issue.clone(), writing.kind);
        let find = cx.background_spawn(async move { drafts.get(&permit, &issue, kind) });
        writing.stage = Stage::Opening(cx.spawn_in(w, async move |this, cx| {
            let found = find.await;
            let _ = this.update_in(cx, |s, w, cx| match found {
                Ok(draft) => s.start_from(draft.map(Kept::from), w, cx),
                Err(why) => {
                    if let Some(writing) = s.writing_mut() {
                        let damaged = why != NEWER;
                        writing.stage = Stage::Blocked(Obstacle::Draft { why, damaged });
                    }
                    cx.notify();
                }
            });
        }));
    }

    /// Sends the text away from the window. The sample does without. `before` says whether the
    /// draft was saved so far.
    pub(super) fn send_live(
        &self,
        issue: &Issue,
        kind: Kind,
        (base, text): (&str, &str),
        check_only: bool,
        before: Check<()>,
        cx: &App,
    ) -> Option<Task<Sent>> {
        let (account, edits) = self.trial.edits.live()?;
        let Shelf { drafts, permit, .. } = self.trial.edits.shelf.clone()?;
        let (issue, turn) = (issue.clone(), Turn::next());
        let draft = Kept { text: text.into(), base: base.into(), sent: false };
        Some(cx.background_spawn(async move {
            let keep = |draft, turn| write_in_time(&drafts, &permit, &issue, kind, draft, turn);
            let kept = match check_only {
                true => before,
                // Whatever happens next, the text isn't lost.
                false => match keep(Some(draft.clone()), turn) {
                    Some(kept) => kept,
                    None => return (Err(NOT_SAVED), Err(TextProblem::Held(NOT_SAVED))),
                },
            };
            match kind {
                Kind::Comment if check_only => {
                    let (found, settled) =
                        (edits.check_comment)(&account, &drafts, &permit, &issue);
                    let mut kept = settled.unwrap_or(kept);
                    let result = match found {
                        Ok(Arrival::Added(text)) if is_same(&text, &draft.text) => {
                            return (kept, Ok(None));
                        }
                        Ok(Arrival::Added(text)) => {
                            // The newer text goes where the old draft may still be.
                            kept = kept.map_err(|_| NOT_SAVED);
                            TextProblem::Earlier(text)
                        }
                        Ok(Arrival::NotAdded) => TextProblem::Retry,
                        Ok(Arrival::Another) => return (kept, Err(TextProblem::Another)),
                        Err(reason) => return (kept, Err(TextProblem::Unchecked(reason))),
                    };
                    if kept.is_ok() {
                        // The text on screen can be newer than the one that was sent.
                        kept = keep(Some(draft), Turn::next()).unwrap_or(Err(NOT_SAVED));
                    }
                    (kept, Err(result))
                }
                Kind::Comment => {
                    let (sent, settled) =
                        (edits.comment)(&account, &drafts, &permit, &issue, &draft.text);
                    (settled.unwrap_or(kept), sent.map(|()| None))
                }
                Kind::Description => {
                    let Kept { text, base, .. } = &draft;
                    match (edits.save_description)(&account, &issue, base, text, check_only) {
                        Ok(now) => {
                            let left = || Err(drafts.left(&permit, &issue, kind));
                            (keep(None, Turn::next()).unwrap_or_else(left), Ok(Some(now)))
                        }
                        Err(problem) => (kept, Err(problem)),
                    }
                }
            }
        }))
    }

    /// Saves the draft now if it isn't saved yet, because the person wants to leave.
    pub(crate) fn flush_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(sheet) = self.sheet_mut() {
            sheet.failed = false;
        }
        self.keep_draft(w, cx);
    }

    /// Saves the draft before returning, because nothing else runs after this.
    pub(crate) fn keep_draft_now(&self, cx: &App) -> Check<()> {
        let unsaved = |writing: &&Writing| {
            writing.sheet().is_some_and(|sheet| sheet.changed || sheet.saving.is_some())
        };
        let writing = self.writing().filter(unsaved);
        let Some((writing, shelf)) = writing.zip(self.trial.edits.shelf.as_ref()) else {
            return Ok(());
        };
        let draft = writing.draft(cx);
        let place = (&shelf.drafts, &shelf.permit);
        write(place, &writing.issue, writing.kind, draft.as_ref(), Turn::next())
    }
}
