//! How the card for a comment or description looks, and its keys.

use super::{super::edit::unconfirmed, *};
use crate::texts::{length, longest};
use gpui_kit::EntityInputHandler as _;
use gpui_kit::component::{
    Disableable as _,
    button::{Button, ButtonVariants as _},
    input::{Escape, IndentInline, OutdentInline, Textarea},
};

const FORMATTED: &str =
    "This description has formatting that Canopy can't keep. Edit it in Jira.";

impl Sheet {
    /// How the length of the text compares with the most the provider takes, near that and over it.
    fn room(&self, provider: Provider, cx: &App) -> Option<(String, bool)> {
        let most = longest(provider);
        // Bytes are quick to count, and there are never fewer of them.
        if self.input.read(cx).text().len() < most / 10 * 9 {
            return None;
        }
        let long = length(provider, &self.input.read(cx).value());
        let count = |n: usize| if n == 1 { "1 character".into() } else { format!("{n} characters") };
        if long > most {
            let over = count(long - most);
            let name = provider.name();
            return Some((format!("{over} too long. {name} takes {most} at most."), true));
        }
        (long >= most / 10 * 9).then(|| (format!("{} left", count(most - long)), false))
    }
}

impl Writing {
    fn noun(&self) -> &'static str {
        match self.kind {
            Kind::Comment => "Comment",
            Kind::Description => "Description",
        }
    }

    fn problem(&self, unchecked: Option<&'static str>) -> Option<String> {
        let (provider, noun) = (self.provider(), self.noun());
        let name = provider.name();
        let unknown = |reason: Option<&str>| match (self.kind, reason) {
            (Kind::Description, reason) => unconfirmed(provider, reason),
            (Kind::Comment, None) => {
                "This comment may have been added already. Check before you add it again.".into()
            }
            (Kind::Comment, Some(reason)) => format!(
                "This comment may have been added already, and Canopy can't check it right now. {reason} Try Check again later, or look at the issue in {name}."
            ),
        };
        Some(match self.sheet()?.problem.as_ref()? {
            TextProblem::Invalid if self.kind == Kind::Comment => {
                "Write something first. If you did, the text has characters that can’t be sent."
                    .into()
            }
            TextProblem::Invalid => "The text has characters that can’t be sent.".into(),
            // The line about the length says it.
            TextProblem::TooLong => return None,
            TextProblem::Denied => {
                "Edit access unavailable. Close this and reconnect. Your draft stays.".into()
            }
            TextProblem::Conflict(_) => {
                "Changed during editing, so nothing was sent. Compare both texts first.".into()
            }
            TextProblem::Formatted => FORMATTED.into(),
            TextProblem::Unavailable => format!("{name} doesn’t offer this for the issue now."),
            TextProblem::Refused => {
                format!("{name} refused this {}. Look at the issue in {name}.", noun.to_lowercase())
            }
            TextProblem::Held(reason) => format!("{noun} was not sent. {reason}"),
            TextProblem::Retry if self.kind == Kind::Comment => {
                "Comment was not added. You can retry.".into()
            }
            TextProblem::Retry => "Change was not saved. You can retry.".into(),
            TextProblem::Another if unchecked.is_none() => format!(
                "This comment may have been added already. You added another comment since, and Canopy can't tell whether it's this one. Look at the issue in {name}."
            ),
            TextProblem::Unknown | TextProblem::Sent | TextProblem::Another => unknown(unchecked),
            TextProblem::Earlier(_) => {
                "Your comment was added as it was before your last changes. This newer text wasn't sent."
                    .into()
            }
            TextProblem::Unchecked(reason) => unknown(unchecked.or(Some(reason))),
        })
    }

    /// The question before the draft is lost, and what that means.
    fn question(&self) -> (&'static str, String) {
        let heading = if self.close_after_discard {
            "Discard this draft and close?"
        } else {
            "Discard this draft?"
        };
        let sheet = self.sheet();
        let lost = match sheet.and_then(|sheet| sheet.unkept) {
            Some(_) if self.is_unknown() && self.kind == Kind::Comment => {
                "This comment may have been added already. Without the draft, Canopy can’t check that, and your latest text is lost."
                    .into()
            }
            None if self.is_unknown() && self.kind == Kind::Comment => {
                "This comment may have been added already. Without the draft, Canopy can’t check that."
                    .into()
            }
            _ if self.is_unknown() => {
                "Canopy couldn't confirm your last save, so it may or may not have arrived.".into()
            }
            Some(reason) => format!("{reason} If you discard it, your text is lost."),
            None if sheet.is_none() => "The file with the draft will be deleted.".into(),
            None => "Your text will be lost.".into(),
        };
        (heading, lost)
    }
}

fn line(id: &'static str, said: impl Into<String>, color: u32, role: Role) -> Stateful<Div> {
    let said = said.into();
    text(said.clone(), color, 13.).id(id).role(role).aria_label(said)
}

impl Desk {
    /// The buttons in the details that start or continue a comment and the description.
    pub(in super::super) fn writing_buttons(
        &self,
        issue: &Issue,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let l = look(cx);
        [("write-comment", Kind::Comment), ("write-description", Kind::Description)]
            .into_iter()
            .map(|(id, kind)| {
                let name = self.writing_name(issue, kind);
                let action = DeskAction::Edit(Action::Write(kind));
                self.btn(id, name, action, l.accent, cx).flex_none()
            })
            .collect()
    }

    pub(in super::super) fn writing_panel(
        &self,
        writing: &Writing,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        let busy = self.trial.edits.is_busy();
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(u(10.))
            .w_full()
            .p(u(18.))
            .rounded(u(10.))
            .bg(rgb(l.panel));
        let both = writing.sheet().is_some_and(|sheet| sheet.theirs.is_some());
        let heading = if writing.discard {
            let (heading, lost) = writing.question();
            panel = panel.child(line("edit-lost", lost, l.soft, Role::Paragraph));
            heading.to_owned()
        } else {
            panel = match &writing.stage {
                Stage::Opening(_) => {
                    panel.child(line("edit-busy", "Loading…", l.soft, Role::Status))
                }
                #[cfg(feature = "pilot")]
                Stage::Discarding(_) => {
                    panel.child(line("edit-busy", "Discarding…", l.soft, Role::Status))
                }
                Stage::Blocked(obstacle) => {
                    let said = match obstacle {
                        Obstacle::Formatted => FORMATTED.into(),
                        Obstacle::Unread(reason) => format!(
                            "Canopy has to read this description before you can edit it, and that needs a connection. {reason}"
                        ),
                        #[cfg(feature = "pilot")]
                        Obstacle::Draft { why, .. } => (*why).into(),
                    };
                    panel.child(line("edit-error", said, l.warning, Role::Alert))
                }
                Stage::Open(sheet) => {
                    panel.children(self.sheet_lines(writing, sheet, busy, w, cx))
                }
            };
            let name = match writing.kind {
                Kind::Comment => "Add comment",
                Kind::Description => "Edit description",
            };
            format!("{name}   ·   {}   ·   {}", writing.issue.key, self.edit_place())
        };
        let (main, other) = writing.answers();
        let key = Command::SendText.shortcut().filter(|_| !writing.discard);
        type Answer = (&'static str, Action);
        let answer = |id: &'static str, (name, action): Answer, cx: &mut Context<Self>| {
            Button::new(id)
                .accessibility_label(name)
                .small()
                .disabled(busy)
                .on_click(cx.listener(move |s, _, w, cx| s.edit_action(action, w, cx)))
                .label(match &key {
                    Some(key) if id == "primary" => format!("{name}   {}", key.shown),
                    _ => name.to_owned(),
                })
        };
        let address = self.issue_address(&writing.issue).map(|address| {
            Button::new("open-issue")
                .link()
                .small()
                .label(format!("Open in {}", writing.provider().name()))
                .on_click(move |_, _, cx| cx.open_url(&address))
        });
        let discard = (!writing.discard && writing.can_discard())
            .then(|| answer("discard", ("Discard draft", Action::Discard), cx).ghost());
        let buttons = bar()
            .flex_wrap()
            .children(address)
            .child(div().flex_1())
            .children(discard)
            .child(answer("secondary", other, cx).ghost())
            .children(main.map(|main| answer("primary", main, cx).outline()));
        self.card(heading, panel.child(buttons), if both { 940. } else { 620. }, cx)
            .track_scroll(&writing.card)
            .capture_key_down(cx.listener(Self::writing_key))
            // Shortcuts come before keys, so the text would be done composing by then.
            .capture_action(cx.listener(|s, _: &Escape, w, cx| {
                let input = s.sheet_mut().map(|sheet| sheet.input.clone());
                if let Some(input) = input.filter(|input| input.read(cx).is_composing()) {
                    input.update(cx, |input, cx| input.unmark_text(w, cx));
                    cx.stop_propagation();
                }
            }))
            // Tab leads to the buttons, as in every other card.
            .capture_action(cx.listener(|_, _: &IndentInline, w, cx| {
                w.focus_next(cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|_, _: &OutdentInline, w, cx| {
                w.focus_prev(cx);
                cx.stop_propagation();
            }))
            .into_any_element()
    }

    /// The text and everything there is to say about it.
    fn sheet_lines(
        &self,
        writing: &Writing,
        sheet: &Sheet,
        busy: bool,
        w: &Window,
        cx: &App,
    ) -> Vec<AnyElement> {
        let l = look(cx);
        let (provider, noun) = (writing.provider(), writing.noun());
        let view = w.viewport_size();
        let rem = w.rem_size();
        let wide = view.width >= u(760.).to_pixels(rem);
        let stacked = sheet.theirs.is_some() && !wide;
        let room = view.height - u(if stacked { 420. } else { 300. }).to_pixels(rem);
        let height = room.clamp(u(76.).to_pixels(rem), u(360.).to_pixels(rem));
        let paper = |state: &Entity<TextareaState>, name: String| {
            Textarea::new(state).small().h(height).bg(rgb(l.bg)).aria_label(name)
        };
        let mine = match &sheet.locked {
            Some(locked) => paper(locked, format!("{noun}, can’t be changed now"))
                .readonly(true)
                .text_color(rgb(l.soft)),
            None => paper(&sheet.input, noun.into()),
        };
        let texts = match &sheet.theirs {
            None => mine.into_any_element(),
            Some(theirs) => {
                let side = |name: String, id: &'static str, text: Textarea| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(u(5.))
                        .child(line(id, name, l.soft, Role::Paragraph))
                        .child(text)
                };
                let now = format!("Now in {}", provider.name());
                let theirs = paper(theirs, now.clone()).readonly(true);
                div()
                    .flex()
                    .gap(u(12.))
                    .when(!wide, |d| d.flex_col())
                    .child(side(now.clone(), "text-now", theirs))
                    .child(side("Your draft".into(), "text-mine", mine))
                    .into_any_element()
            }
        };
        let hint = match (provider, writing.kind) {
            _ if sheet.locked.is_some() => "",
            (Provider::Github, _) => "GitHub shows this as Markdown.",
            (Provider::Jira, Kind::Comment) => {
                "Plain text. Everyone who can see this issue in Jira will see the comment."
            }
            (Provider::Jira, Kind::Description) => {
                "Plain text. A blank line starts a new paragraph."
            }
        };
        let mut lines = vec![texts];
        if busy {
            let said = line("edit-busy", "Saving or checking…", l.soft, Role::Status);
            lines.push(said.into_any_element());
            return lines;
        }
        let mut say = |id, said: String, color, role| {
            lines.push(line(id, said, color, role).into_any_element())
        };
        if let Some((said, over)) = sheet.room(provider, cx) {
            let (color, role) =
                if over { (l.warning, Role::Alert) } else { (l.soft, Role::Status) };
            say("text-length", said, color, role);
        }
        if let Some(said) = writing.problem(self.unsendable()) {
            say("edit-error", said, l.warning, Role::Alert);
        }
        let twice = matches!(sheet.problem, Some(TextProblem::Held(why)) if Some(why) == sheet.unkept);
        if let Some(said) = sheet.unkept.filter(|_| !twice) {
            say("draft-error", said.into(), l.warning, Role::Alert);
        }
        let saved = sheet.kept && !sheet.changed && sheet.unkept.is_none();
        let saved = match (saved, self.live_edit_account()) {
            (false, _) => "",
            (true, true) => "Draft saved on this computer.",
            (true, false) => "Draft kept until you disconnect or quit.",
        };
        // Not announced, or a screen reader would talk while the person types.
        let said = [hint, saved].join(" ").trim().to_owned();
        if !said.is_empty() {
            say("text-hint", said, l.soft, Role::Paragraph);
        }
        lines
    }

    fn writing_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = self.writing() else {
            return;
        };
        let input = writing.sheet().map(|sheet| sheet.input.read(cx));
        if e.is_held || input.is_some_and(TextareaState::is_composing) {
            return;
        }
        let (main, other) = writing.answers();
        let area = if writing.discard { Area::Edit } else { Area::Writing };
        // Where nothing can be typed, Enter alone is enough, except to replace someone's text.
        let enter = e.keystroke.key == "enter"
            && !e.keystroke.modifiers.modified()
            && self.focus.is_focused(w)
            && !matches!(main, Some((_, Action::Overwrite)));
        let action = match pressed(&e.keystroke, area, cx) {
            Some(Command::OtherAnswer) => other.1,
            Some(Command::SendText) => match main {
                Some((_, action)) => action,
                None => return,
            },
            _ if enter => match main {
                Some((_, action)) => action,
                None => return,
            },
            _ => return,
        };
        cx.stop_propagation();
        w.prevent_default();
        self.edit_action(action, w, cx);
    }
}
