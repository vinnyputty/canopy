//! The controls that narrow and order a tree, and what they say about it.

use super::*;
use gpui_kit::component::{
    Disableable as _, Selectable as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    popover::Popover,
    radio::{Radio, RadioGroup},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Menu {
    Filters,
    Sort,
}

const SORTS: [SortBy; 6] = [
    SortBy::Provider,
    SortBy::Key,
    SortBy::Title,
    SortBy::Priority,
    SortBy::Assignee,
    SortBy::Status,
];

const PRIORITY_PROBLEM: &str = "Jira hasn't said which priority is more urgent, so issues stay in Jira's order. Canopy asks again every few minutes.";

pub(super) fn sort_name(by: SortBy, provider: Provider) -> &'static str {
    match (by, provider) {
        (SortBy::Provider, Provider::Jira) => "Jira rank",
        (SortBy::Provider, Provider::Github) => "GitHub order",
        (SortBy::Key, _) => "Issue key",
        (SortBy::Title, _) => "Title",
        (SortBy::Priority, _) => "Priority",
        (SortBy::Assignee, _) => "Assignee",
        (SortBy::Status, _) => "Status",
    }
}

pub(super) fn direction_names(by: SortBy) -> [&'static str; 2] {
    if by == SortBy::Priority {
        ["Highest first", "Lowest first"]
    } else {
        ["Ascending", "Descending"]
    }
}

pub(super) fn hide_done_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Jira => "Hide done",
        Provider::Github => "Hide closed",
    }
}

pub(super) fn filter_name(facet: Facet, choice: &Choice, name: &str) -> String {
    match choice {
        Choice::Me => "Assigned to me".into(),
        Choice::Missing => name.into(),
        _ => format!("{}: {name}", facet.name()),
    }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

impl Desk {
    /// Changes the filters, Hide done or the sort without moving the reader more than it must.
    pub(super) fn arrange(
        &mut self,
        change: impl FnOnce(&mut Arrangement),
        cx: &mut Context<Self>,
    ) {
        if self.editor.is_some() {
            return;
        }
        self.cancel_follow();
        self.notice = None;
        let before = (self.page.selected, self.page.opened);
        let sort = self.page.arrangement.sort;
        let top = self.list.logical_scroll_top();
        let first = self.rows.get(top.item_ix).map(|row| row.id);
        self.page.arrange(change);
        if before.1 != self.page.opened {
            self.scroll_body(Point::default());
        }
        let rows = self.page.rows();
        let kept = first
            .filter(|_| sort == self.page.arrangement.sort)
            .and_then(|id| rows.iter().position(|row| row.id == id));
        self.reset_rows(rows, kept.map(|item_ix| ListOffset { item_ix, ..top }));
        if kept.is_none() || before.0 != self.page.selected {
            self.reveal_selection();
        }
        self.reveal_node = self.graph;
        cx.notify();
    }

    /// Adds a filter, or takes it away if it is set.
    pub(super) fn toggle_filter(&mut self, facet: Facet, choice: Choice, cx: &mut Context<Self>) {
        self.arrange(|a| a.filters.toggle(facet, choice), cx);
    }

    pub(super) fn toggle_menu(
        &mut self,
        menu: Option<Menu>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = menu.filter(|menu| self.menu != Some(*menu));
        match self.menu {
            Some(Menu::Filters) => {
                self.options.rewind();
                self.find_filter
                    .update(cx, |input, cx| input.set_value("", w, cx));
            }
            Some(Menu::Sort) => self.orders.rewind(),
            None => {}
        }
        cx.notify();
    }

    fn popover(
        &self,
        menu: Menu,
        name: &'static str,
        trigger: Button,
        focus: &FocusHandle,
        cx: &mut Context<Self>,
        content: fn(&mut Self, &mut Window, &mut Context<Self>) -> AnyElement,
    ) -> Popover {
        let view = cx.entity();
        let changed = view.downgrade();
        let pressed = view.downgrade();
        // The popover answers the mouse and the keys itself. This is for a screen reader's press.
        let trigger = trigger
            .ghost()
            .xsmall()
            .h(u(26.))
            .px(u(8.))
            .aria_expanded(self.menu == Some(menu))
            .on_click(move |e, w, cx| {
                if e.is_keyboard() {
                    let _ = pressed.update(cx, |s, cx| s.toggle_menu(Some(menu), w, cx));
                }
            });
        let popover = Popover::new(name)
            .trigger(trigger)
            .open(self.menu == Some(menu))
            .track_focus(focus)
            .on_open_change(move |open, w, cx| {
                let _ = changed.update(cx, |s, cx| {
                    if *open != (s.menu == Some(menu)) {
                        s.toggle_menu(Some(menu), w, cx)
                    }
                });
            })
            .content(move |_, w, cx| view.update(cx, |s, cx| content(s, w, cx)));
        settings::above(popover, cx)
    }

    fn sort_label(&self) -> String {
        let by = self.page.arrangement.sort.by;
        if by == SortBy::Provider {
            return Command::Sort.name().into();
        }
        let name = sort_name(by, self.page.provider());
        let off = if self.lacks_order() { " (off)" } else { "" };
        format!("Sort: {name}{off}")
    }

    /// Whether the chosen sort can't be done.
    fn lacks_order(&self) -> bool {
        self.page.arrangement.sort.by == SortBy::Priority && !self.page.knows_priority_order()
    }

    /// Filters, Hide done and Sort for the row of tools.
    pub(super) fn narrowing_tools(&self, cx: &mut Context<Self>) -> [AnyElement; 3] {
        let provider = self.page.provider();
        let Arrangement {
            filters,
            hide_done,
            sort,
        } = &self.page.arrangement;
        let count = filters.iter().count();
        let filter = Button::new("filters")
            .label(if count == 0 {
                Command::Filters.name().to_owned()
            } else {
                format!("Filters ({count})")
            })
            .accessibility_label(if count == 0 {
                "Filters, none active".to_owned()
            } else {
                format!("Filters, {count} active")
            })
            .selected(count > 0);
        let sort_label = sort_name(sort.by, provider);
        let direction = direction_names(sort.by)[usize::from(sort.descending)];
        let sorted = sort.by != SortBy::Provider;
        let order = Button::new("sort")
            .label(self.sort_label())
            .accessibility_label(if self.lacks_order() {
                format!("Sort: {sort_label}, not in use. {PRIORITY_PROBLEM}")
            } else if sorted {
                format!("Sort: {sort_label}, {direction}")
            } else {
                format!("Sort: {sort_label}")
            })
            .selected(sorted);
        let find = self.find_filter.read(cx).focus_handle(cx);
        let hide = hide_done_name(provider);
        [
            self.popover(Menu::Filters, "filter-menu", filter, &find, cx, Self::filter_menu)
                .into_any_element(),
            Button::new("hide-done")
                .ghost()
                .xsmall()
                .h(u(26.))
                .px(u(8.))
                .label(if *hide_done {
                    format!("✓ {hide}")
                } else {
                    hide.to_owned()
                })
                .accessibility_label(hide)
                .selected(*hide_done)
                .toggled(*hide_done)
                .on_click(cx.listener(|s, e: &ClickEvent, w, cx| {
                    s.do_it(DeskAction::HideDone, w, cx);
                    if !e.is_keyboard() {
                        s.focus.focus(w, cx)
                    }
                }))
                .into_any_element(),
            self.popover(
                Menu::Sort,
                "sort-menu",
                order,
                &self.orders.focus,
                cx,
                Self::sort_menu,
            )
            .into_any_element(),
        ]
    }

    /// How tall a menu can be without leaving the window.
    fn menu_height(w: &Window) -> Pixels {
        let u = |size| u(size).to_pixels(w.rem_size());
        (w.viewport_size().height - u(185.)).clamp(u(120.), u(420.))
    }

    /// The orders to sort by can't scroll to the chosen one, so they get all the room there is.
    fn sort_height(w: &Window) -> Pixels {
        w.viewport_size().height - u(45.).to_pixels(w.rem_size())
    }

    fn filter_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let sought = self.find_filter.read(cx).value().trim().to_lowercase();
        let unavailable = self.page.me_unavailable();
        let mut items = vec![];
        for (facet, offers) in self.page.offers() {
            let mut heading = Some(text(facet.name(), l.soft, 12.).pt(u(4.)));
            for (ix, offer) in offers.into_iter().enumerate() {
                if !offer.name.to_lowercase().contains(&sought) {
                    continue;
                }
                items.extend(heading.take().map(IntoElement::into_any_element));
                let on = self.page.arrangement.filters.has(facet, &offer.choice);
                let me = offer.choice == Choice::Me;
                let special = matches!(offer.choice, Choice::Me | Choice::Missing);
                let mut name = if me { "Me".to_owned() } else { offer.name.clone() };
                if !offer.present && !special {
                    name.push_str(" (not in this tree)");
                }
                let reason = unavailable.filter(|_| me);
                let spoken = match reason {
                    Some(reason) => format!("Assigned to me, unavailable. {reason}"),
                    None if me => "Assigned to me".into(),
                    None => format!("{}: {name}", facet.name()),
                };
                let choice = offer.choice;
                let check = Checkbox::new((facet.name(), ix))
                    .label(name)
                    .accessibility_label(spoken)
                    .checked(on)
                    .disabled(reason.is_some() && !on)
                    .on_change(cx.listener(move |s, _, _, cx| {
                        s.toggle_filter(facet, choice.clone(), cx)
                    }));
                items.push(
                    div()
                        .child(check)
                        .children(reason.map(|reason| text(reason, l.soft, 12.).pl(u(24.))))
                        .into_any_element(),
                );
            }
        }
        if items.is_empty() {
            let none = "No filter has that name.";
            items.push(
                text(none, l.soft, 13.)
                    .id("no-filter")
                    .role(Role::Status)
                    .aria_label(none)
                    .into_any_element(),
            );
        }
        let find = Input::new(&self.find_filter)
            .bg(rgb(l.bg))
            .aria_label("Find a filter")
            .small()
            .into_any_element();
        div()
            .id("filter-choices")
            .role(Role::Group)
            .aria_label("Filters")
            .w(u(280.))
            .child(self.options.draw(
                "filter-options",
                Some(find),
                items,
                Self::menu_height(w),
                w,
                cx,
            ))
            .into_any_element()
    }

    pub(super) fn sorts(&self) -> Vec<SortBy> {
        let (provider, chosen) = (self.page.provider(), self.page.arrangement.sort.by);
        // GitHub issues have no priority.
        let known = |by: &SortBy| {
            *by != SortBy::Priority || provider == Provider::Jira || chosen == *by
        };
        SORTS.into_iter().filter(known).collect()
    }

    fn sort_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let provider = self.page.provider();
        let sort = self.page.arrangement.sort;
        let sorts = self.sorts();
        let chosen = sorts.iter().position(|by| *by == sort.by);
        let radios = sorts
            .iter()
            .enumerate()
            .map(|(ix, by)| Radio::new(("by", ix)).label(sort_name(*by, provider)));
        let by = RadioGroup::vertical("sort-by")
            .gap(u(7.))
            .children(radios)
            .selected_index(chosen)
            .on_change(cx.listener(move |s, ix: &usize, w, cx| {
                s.do_it(DeskAction::SortBy(sorts[*ix]), w, cx)
            }));
        let directions = direction_names(sort.by);
        let direction = RadioGroup::vertical("sort-direction")
            .gap(u(7.))
            .children(directions.map(|name| Radio::new(name).label(name)))
            .selected_index(Some(usize::from(sort.descending)))
            .disabled(sort.by == SortBy::Provider)
            .on_change(cx.listener(|s, ix: &usize, w, cx| {
                s.do_it(DeskAction::SortDescending(*ix == 1), w, cx)
            }));
        let unknown = self.lacks_order().then(|| {
            text(PRIORITY_PROBLEM, l.soft, 12.)
                .id("priority-order")
                .role(Role::Status)
                .aria_label(PRIORITY_PROBLEM)
        });
        let column = |name: &'static str, choices: RadioGroup| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(u(6.))
                .child(text(name, l.soft, 12.))
                .child(choices)
        };
        let items = vec![
            div()
                .flex()
                .gap(u(12.))
                .child(column("Sort by", by))
                .child(column("Direction", direction).children(unknown))
                .into_any_element(),
        ];
        div()
            .id("sort-choices")
            .role(Role::Group)
            .aria_label("Sort issues under each parent")
            .w(u(280.))
            .child(
                self.orders
                    .draw("sort-options", None, items, Self::sort_height(w), w, cx),
            )
            .into_any_element()
    }

    /// Says what narrows the tree, with a way to take each part away. `None` if nothing does.
    pub(super) fn narrowing_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let l = look(cx);
        let Arrangement {
            filters, hide_done, ..
        } = &self.page.arrangement;
        if !self.page.is_narrowed() && !hide_done {
            return None;
        }
        let total = self.page.size();
        let found = self.page.found().unwrap_or(total);
        let count = if self.page.is_narrowed() {
            format!(
                "{} in {}",
                plural(found, "match", "matches"),
                plural(total, "issue", "issues")
            )
        } else {
            format!("{found} of {} shown", plural(total, "issue", "issues"))
        };
        let chip = |id: ElementId, name: String| {
            Button::new(id)
                .outline()
                .xsmall()
                .accessibility_label(format!("Remove filter {name}"))
                .max_w_full()
                .child(div().min_w_0().truncate().child(name))
                .child(div().flex_none().child("×"))
        };
        let mut chips = vec![];
        for (ix, (facet, choice)) in filters.iter().enumerate() {
            let name = filter_name(facet, choice, &self.page.choice_name(facet, choice));
            let choice = choice.clone();
            chips.push(chip(("active", ix).into(), name).on_click(cx.listener(
                move |s, _, w, cx| {
                    s.toggle_filter(facet, choice.clone(), cx);
                    s.focus.focus(w, cx);
                },
            )));
        }
        if *hide_done {
            let name = hide_done_name(self.page.provider());
            chips.push(chip("active-hide-done".into(), name.into()).on_click(cx.listener(
                |s, _, w, cx| {
                    s.do_it(DeskAction::HideDone, w, cx);
                    s.focus.focus(w, cx);
                },
            )));
        }
        let unchecked = self.page.me_unchecked().map(|note| {
            text(note.clone(), l.soft, 12.)
                .id("me-unchecked")
                .role(Role::Label)
                .aria_label(note)
        });
        let line = div()
            .flex()
            .items_start()
            .gap(u(9.))
            .child(
                text(count.clone(), l.ink, 12.)
                    .id("match-count")
                    .role(Role::Label)
                    .aria_label(count)
                    .flex_none(),
            )
            .child(
                div()
                    .id("active-filters")
                    .role(Role::Group)
                    .aria_label("Active filters")
                    .flex_1()
                    .min_w_0()
                    .max_h(u(82.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .gap(u(5.))
                    .children(chips),
            )
            .child(self.reset_button("reset-filters", cx).flex_none());
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(u(4.))
                .px(u(14.))
                .py(u(5.))
                .border_b_1()
                .border_color(rgb(l.edge))
                .child(line)
                .children(unchecked)
                .into_any_element(),
        )
    }

    fn reset_button(&self, id: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(id)
            .ghost()
            .xsmall()
            .label(Command::ResetFilters.name())
            .on_click(cx.listener(|s, _, w, cx| s.do_it(DeskAction::ResetFilters, w, cx)))
    }

    /// Why no row is left.
    fn empty_reason(&self) -> String {
        let Arrangement {
            filters, hide_done, ..
        } = &self.page.arrangement;
        let searching = !self.page.query.trim().is_empty();
        if !self.page.is_narrowed() {
            return "Every issue in this tree is done, and done issues are hidden.".into();
        }
        let mut reason = match (searching, filters.is_empty()) {
            (false, _) => "No issue matches the filters.",
            (true, true) => "No issue matches the search.",
            (true, false) => "No issue matches both the search and the filters.",
        }
        .to_owned();
        if *hide_done {
            let mut all = self.page.clone();
            all.arrange(|a| a.hide_done = false);
            if all.rows().iter().any(|row| row.matched) {
                reason = "Only done issues match, and done issues are hidden.".into();
            }
        }
        reason
    }

    pub(super) fn empty_tree(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let reason = self.empty_reason();
        div()
            .flex_1()
            .min_h_0()
            .p_6()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(12.))
            .child(
                text(reason.clone(), l.ink, 14.)
                    .id("empty-search")
                    .role(Role::Status)
                    .aria_label(reason),
            )
            .child(
                Button::new("reset-empty")
                    .outline()
                    .small()
                    .label("Reset filters and show the tree")
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.do_it(DeskAction::ResetFilters, w, cx)
                    })),
            )
            .into_any_element()
    }
}

/// Short descriptions of what a saved view narrows and orders.
#[cfg(feature = "pilot")]
pub(crate) fn arrangement_summary(arrangement: &Arrangement) -> Vec<String> {
    let mut out = vec![];
    let filters = arrangement.filters.iter().count();
    if filters > 0 {
        out.push(plural(filters, "filter", "filters"));
    }
    if arrangement.hide_done {
        out.push("done hidden".into());
    }
    if arrangement.sort.by != SortBy::Provider {
        let name = sort_name(arrangement.sort.by, Provider::Jira).to_lowercase();
        out.push(format!("sorted by {name}"));
    }
    out
}

#[cfg(all(test, feature = "pilot"))]
#[path = "narrowing_tests.rs"]
mod tests;
