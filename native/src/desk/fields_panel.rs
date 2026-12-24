//! How the card that changes one field looks, and its keys.

use super::*;
use gpui_kit::component::{
    Disableable as _,
    button::{Button, ButtonVariants as _},
    input,
};

/// The issue's own page at the provider.
#[cfg(feature = "pilot")]
pub(in super::super) fn address(site: &str, issue: &Issue) -> Option<String> {
    let key = &issue.key;
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./#".contains(c);
    if !key.chars().all(plain) {
        return None;
    }
    match issue.identity.project.connection.provider {
        Provider::Jira => Some(format!("https://{site}/browse/{key}")),
        Provider::Github => {
            let (repository, number) = key.split_once('#')?;
            Some(format!("https://github.com/{repository}/issues/{number}"))
        }
    }
}

impl Item {
    fn spoken(&self) -> String {
        let mut said = self.name.clone();
        for more in self.about.iter().map(String::as_str).chain(self.on.then_some("on")) {
            said.push_str(&format!(", {more}"));
        }
        if let Some(reason) = self.blocked {
            said.push_str(&format!(", unavailable. {reason}"));
        }
        said
    }
}

impl Pick {
    /// What the list has to say, and whether that needs attention.
    fn summary(&self, items: &[Item]) -> (String, bool) {
        if self.refused
            && let Some(item) = items.iter().find(|item| Some(&item.mark) == self.chosen.as_ref())
            && let Some(reason) = item.blocked
        {
            return (format!("{} isn’t available here. {reason}", item.name), true);
        }
        if let Some(error) = self.error {
            return (error.into(), true);
        }
        let said = match self.loading {
            Some(Loading::First) => "Loading…".into(),
            Some(Loading::Search) => "Searching…".into(),
            Some(Loading::More) => "Loading more…".into(),
            None => {
                let more = self.next.is_some() || items.len() > self.room;
                let shown = items.len().min(self.room);
                let results = if shown == 1 { "result" } else { "results" };
                match (shown, more) {
                    (0, true) => "Nothing found so far.".into(),
                    (0, false) if self.query.is_empty() => "There is nothing to choose.".into(),
                    (0, false) => format!("Nothing matches “{}”.", self.query),
                    (_, true) => format!("First {shown} {results}. Type to narrow them down."),
                    (_, false) => format!("{shown} {results}"),
                }
            }
        };
        (said, false)
    }
}

impl Desk {
    /// Each field of an issue that can be edited, with a button that changes it.
    pub(in super::super) fn field_buttons(
        &self,
        issue: &Issue,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let l = look(cx);
        let jira = self.page.provider() == Provider::Jira;
        [Facet::Status, Facet::Priority, Facet::Assignee, Facet::Label]
            .into_iter()
            .filter(|field| jira || *field != Facet::Priority)
            .enumerate()
            .map(|(ix, field)| {
                let ask = Ask::Change(field);
                let action = DeskAction::Edit(Action::Pick(ask));
                let name = if field == Facet::Label { "Labels" } else { field.name() };
                let button = self
                    .btn(("change", ix), "Change", action, l.accent, cx)
                    .aria_label(ask.name())
                    .flex_none();
                let value = format!("{name}: {}", shown(issue, field));
                bar()
                    .gap(u(2.))
                    .min_w_0()
                    .max_w_full()
                    .child(
                        text(value.clone(), l.soft, 12.)
                            .id(("field", ix))
                            .role(Role::Paragraph)
                            .aria_label(value)
                            .min_w_0(),
                    )
                    .child(button)
            })
            .collect()
    }

    /// Where the person can go on at the provider. The sample has no such place.
    pub(in super::super) fn issue_address(&self, issue: &Issue) -> Option<String> {
        #[cfg(feature = "pilot")]
        if let Some((account, _)) = self.trial.edits.live() {
            return address(&account.credentials.site, issue);
        }
        let _ = issue;
        None
    }

    fn pick_message(&self, pick: &Pick) -> Option<String> {
        let provider = pick.provider().name();
        Some(match pick.problem.as_ref()? {
            FieldProblem::Invalid => "This can’t be saved. Choose something else.".into(),
            FieldProblem::Denied => "Edit access unavailable. Cancel and reconnect.".into(),
            FieldProblem::Conflict(now) if pick.in_part => {
                format!("Only part of this was saved. Current value: {}", now.words())
            }
            FieldProblem::Conflict(now) => {
                format!("Changed during editing. Current value: {}", now.words())
            }
            FieldProblem::SeveralAssignees(_) => return None,
            FieldProblem::OldAssigneeLeft { old, new } => {
                let (old, new) = (&old.name, &new.name);
                format!("{new} was added, but {old} is still assigned. Remove {old} on GitHub.")
            }
            FieldProblem::Unavailable => {
                format!("{provider} doesn’t offer this for the issue now. Choose something else.")
            }
            FieldProblem::NeedsFields => NEEDS_MORE.into(),
            FieldProblem::Refused => {
                format!("{provider} refused this change. Look at the issue in {provider}.")
            }
            FieldProblem::Held(reason) => format!("Change was not sent. {reason}"),
            FieldProblem::Retry => "Change was not saved. You can retry.".into(),
            FieldProblem::Unknown => unconfirmed(pick.provider(), self.unchecked()),
            FieldProblem::Unchecked(reason) => {
                unconfirmed(pick.provider(), self.unchecked().or(Some(reason)))
            }
        })
    }

    pub(in super::super) fn pick_panel(
        &self,
        pick: &Pick,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        // In a low window the card scrolls, and what has the focus stays in sight.
        let low = self.focus.contains_focused(w, cx)
            && !self.focus.is_focused(w)
            && !pick.find.focus_handle(cx).is_focused(w);
        let wanted = pick.unsaved.as_ref().map(|(_, words)| words.clone());
        let wanted = wanted.or_else(|| pick.new_labels().map(|(_, words)| words));
        let busy = self.trial.edits.is_busy();
        let problem = if busy { None } else { self.pick_message(pick) };
        let above = [&wanted, &problem].into_iter().flatten().map(String::len).sum();
        let seen = (low, w.viewport_size(), w.rem_size(), above);
        let before = pick.seen.replace(seen);
        if low && before != seen {
            pick.card.scroll_to_bottom();
        } else if before.0 && !low {
            pick.card.set_offset(Point::default());
        }
        let (main, other) = self.pick_answers(pick);
        let line = |id: &'static str, said: String, color, role| {
            text(said.clone(), color, 13.).id(id).role(role).aria_label(said)
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(u(10.))
            .w_full()
            .max_w(u(620.))
            .p(u(18.))
            .rounded(u(10.))
            .bg(rgb(l.panel));
        let heading = if pick.discard {
            let lost = if pick.is_unconfirmed() {
                "Canopy couldn't confirm your last save, so it may or may not have arrived."
            } else {
                "Your unsaved change will be lost."
            };
            panel = panel.child(line("edit-lost", lost.into(), l.soft, Role::Paragraph));
            let heading = if pick.close_after_discard {
                "Discard changes and close?"
            } else {
                "Discard changes?"
            };
            heading.to_owned()
        } else {
            let field = pick.field();
            let current = pick.current.as_ref();
            let now = current.map_or_else(|| shown(&pick.issue, field), Current::words);
            panel = panel.child(line("edit-now", format!("Now: {now}"), l.soft, Role::Paragraph));
            panel = panel.children(wanted.map(|wanted| {
                line("edit-new", format!("New: {wanted}"), l.ink, Role::Paragraph)
            }));
            let is_half_done = matches!(pick.problem, Some(FieldProblem::OldAssigneeLeft { .. }));
            // The person never saw this value, so it is pointed out before they change it.
            let news = current
                .filter(|now| problem.is_none() && !now.is_shown(&pick.issue))
                .map(|_| {
                    let before = shown(&pick.issue, field);
                    format!("Changed since this tree was read. The tree shows: {before}")
                });
            panel = panel
                .children(news.map(|said| line("edit-news", said, l.warning, Role::Status)))
                .children(problem.map(|said| line("edit-error", said, l.warning, Role::Alert)));
            if busy {
                let said = "Saving or checking…".to_owned();
                panel = panel.child(line("edit-busy", said, l.soft, Role::Status));
            } else if pick.has_several() {
                let said = (!is_half_done).then(|| SEVERAL.to_owned());
                panel = panel.children(
                    said.map(|said| line("edit-several", said, l.warning, Role::Alert)),
                );
            } else if pick.lists() {
                panel = panel.child(self.pick_list(pick, w, cx));
            }
            format!("{}   ·   {}   ·   {}", pick.ask.name(), pick.issue.key, self.edit_place())
        };
        type Answer = (&'static str, Action);
        let answer = |id: &'static str, (name, action): Answer, cx: &mut Context<Self>| {
            Button::new(id)
                .label(name)
                .small()
                .disabled(busy)
                .on_click(cx.listener(move |s, _, w, cx| s.edit_action(action, w, cx)))
        };
        let address = self.issue_address(&pick.issue).map(|address| {
            Button::new("open-issue")
                .link()
                .small()
                .label(format!("Open in {}", pick.provider().name()))
                .on_click(move |_, _, cx| cx.open_url(&address))
        });
        let buttons = bar()
            .flex_wrap()
            .children(address)
            .child(div().flex_1())
            .child(answer("secondary", other, cx).ghost())
            .children(main.map(|main| answer("primary", main, cx).outline()));
        self.edit_card(heading, panel.child(buttons), cx)
            .track_scroll(&pick.card)
            .capture_key_down(cx.listener(Self::pick_key))
            .into_any_element()
    }

    fn pick_list(&self, pick: &Pick, w: &Window, cx: &mut Context<Self>) -> Div {
        let l = look(cx);
        let items = pick.items();
        let (said, warns) = pick.summary(&items);
        let more = pick.loading.is_none()
            && pick.error.is_none()
            && (pick.next.is_some() || items.len() > pick.room);
        let button =
            |id: &'static str, name: &'static str| Button::new(id).label(name).outline().xsmall();
        let summary = bar()
            .flex_wrap()
            .child(
                text(said.clone(), if warns { l.warning } else { l.soft }, 12.)
                    .id("choice-count")
                    .role(if warns { Role::Alert } else { Role::Status })
                    .aria_label(said),
            )
            .when(pick.error.is_some(), |d| {
                d.child(button("load-again", "Try again").on_click(cx.listener(|s, _, w, cx| {
                    s.load_again(w, cx)
                })))
            })
            .when(more, |d| {
                d.child(button("more-choices", "Show more").on_click(cx.listener(|s, _, w, cx| {
                    s.show_more(w, cx)
                })))
            });
        let labels = pick.field() == Facet::Label;
        let shown = items.len().min(pick.room);
        let rows = items.iter().take(shown).enumerate().map(|(ix, item)| {
            let active = pick.chosen.as_ref() == Some(&item.mark);
            let mark = item.mark.clone();
            let color = if item.blocked.is_some() { l.soft } else { l.ink };
            let about = item.blocked.map(str::to_owned).or_else(|| item.about.clone());
            div()
                .id(ElementId::Name(format!("choice-{}", item.mark).into()))
                .role(Role::ListBoxOption)
                .aria_label(item.spoken())
                .aria_selected(active)
                .aria_position_in_set(ix + 1)
                .aria_size_of_set(shown)
                .when(labels, |d| {
                    d.aria_toggled(if item.on { Toggled::True } else { Toggled::False })
                })
                .when(active, |d| d.aria_active_descendant())
                .flex_none()
                .flex()
                .items_center()
                .gap(u(10.))
                .min_h(u(28.))
                .px(u(8.))
                .rounded(u(5.))
                .border_l_2()
                .border_color(rgb(if active { l.accent } else { l.panel }))
                .bg(rgb(if active { l.selected } else { l.panel }))
                .hover(|d| d.bg(rgb(l.hover)))
                .cursor_pointer()
                .on_click(cx.listener(move |s, _, w, cx| s.choose_item(&mark, w, cx)))
                .child(div().w(u(14.)).flex_none().when(item.on, |d| d.child("✓")))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(color))
                        .child(item.name.clone()),
                )
                .children(about.map(|about| {
                    div()
                        .flex_1()
                        .min_w(u(60.))
                        .truncate()
                        .text_size(u(12.))
                        .text_color(rgb(l.soft))
                        .child(about)
                }))
        });
        let rows: Vec<_> = rows.collect();
        let rem = w.rem_size();
        let room = w.viewport_size().height - u(275.).to_pixels(rem);
        div()
            .flex()
            .flex_col()
            .gap(u(8.))
            .child(Input::new(&pick.find).aria_label(find_name(pick.field())).bg(rgb(l.bg)).small())
            .child(summary)
            .when(!rows.is_empty(), |d| {
                d.child(
                    div()
                        .id("choices")
                        .role(Role::ListBox)
                        .aria_label(pick.ask.name())
                        .track_focus(&pick.list)
                        .max_h(room.clamp(u(84.).to_pixels(rem), u(420.).to_pixels(rem)))
                        .overflow_y_scroll()
                        .track_scroll(&pick.scroll)
                        .flex()
                        .flex_col()
                        .children(rows),
                )
            })
    }

    /// Moves in the list as in the list of commands. Typing there goes on in the search field.
    fn pick_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let (key, held) = (&e.keystroke, e.keystroke.modifiers);
        if held.platform || held.control || held.alt {
            return;
        }
        let Some(Editor::Pick(pick)) = &self.editor else {
            return;
        };
        let name = key.key.as_str();
        let (main, other) = self.pick_answers(pick);
        let usable = self.can_choose(pick);
        let (in_list, in_find) = (
            pick.list.is_focused(w),
            pick.find.focus_handle(cx).is_focused(w),
        );
        // A button in the card answers its own keys.
        let on_card = self.focus.is_focused(w);
        let marks: Vec<_> =
            pick.items().into_iter().take(pick.room).map(|item| item.mark).collect();
        let at = marks.iter().position(|mark| Some(mark) == pick.chosen.as_ref());
        let last = marks.len().saturating_sub(1);
        let labels = pick.field() == Facet::Label;
        let page = 8;
        let listed = usable && !marks.is_empty();
        let go = match name {
            "escape" | "enter" if e.is_held => return,
            "escape" => {
                self.edit_action(other.1, w, cx);
                None
            }
            "enter" if on_card || !usable && in_find => {
                if let Some((_, action)) = main {
                    self.edit_action(action, w, cx)
                }
                None
            }
            "enter" if in_find => listed.then_some(at.unwrap_or(0)),
            "enter" | "space" if in_list && (name == "enter" || labels) => {
                if let Some(at) = at {
                    self.choose_item(&marks[at], w, cx)
                }
                None
            }
            "down" | "pagedown" if (on_card || in_find) && listed => Some(at.unwrap_or(0)),
            _ if !in_list || !listed => return,
            "up" if at.is_none_or(|at| at == 0) => {
                pick.find.update(cx, |find, cx| find.focus(w, cx));
                None
            }
            "up" => at.map(|at| at - 1),
            "down" => Some(at.map_or(0, |at| (at + 1).min(last))),
            "pageup" => Some(at.unwrap_or(0).saturating_sub(page)),
            "pagedown" => Some((at.unwrap_or(0) + page).min(last)),
            "home" => Some(0),
            "end" => Some(last),
            "backspace" => {
                pick.find.update(cx, |find, cx| find.focus(w, cx));
                w.dispatch_action(Box::new(input::Backspace), cx);
                None
            }
            _ => {
                let text = key.key_char.clone();
                let Some(text) = text.filter(|text| !text.contains(char::is_control)) else {
                    return;
                };
                pick.find.update(cx, |find, cx| {
                    find.focus(w, cx);
                    find.insert(text, w, cx)
                });
                None
            }
        };
        if let (Some(ix), Some(Editor::Pick(pick))) = (go, &mut self.editor) {
            pick.chosen = Some(marks[ix].clone());
            pick.refused = false;
            pick.scroll.scroll_to_item(ix);
            pick.list.focus(w, cx);
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
    }
}
