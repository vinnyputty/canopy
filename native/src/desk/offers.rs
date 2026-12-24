//! What a person can do in a tree right now, for its keys and for the list of commands.

use super::*;
use crate::{
    commands::{Group, Plan},
    palette::{Contents, Entry, Run},
    texts::Kind,
};

const EDITING: &str = "Finish editing first.";
const SAVING: &str = "Wait until the save has finished.";
pub(super) const NO_ISSUE: &str = "Select an issue first.";

impl Desk {
    /// What `command` would do now, or nothing if this screen doesn't have it.
    pub(super) fn plan(&self, command: Command) -> Option<Plan<DeskAction>> {
        use DeskAction::*;
        let (live, page) = (self.trial.is_live(), &self.page);
        let n = page.selected;
        let row = self.rows.iter().find(|row| row.id == n);
        Some(match command {
            Command::Outline => Plan::to(Graph(false)).on(!self.graph),
            Command::Graph => Plan::to(Graph(true)).on(self.graph),
            Command::OtherView => Plan::to(Graph(!self.graph)),
            Command::NextTasks => Plan::to(Tasks).on(self.tasks.is_some()),
            Command::Help => Plan::to(Help).on(self.help),
            Command::Back => {
                Plan::to(Back).unless(self.history.is_empty(), "There’s nothing to go back to.")
            }
            Command::Forward => Plan::to(Forward)
                .unless(self.forward.is_empty(), "There’s nothing to go forward to."),
            Command::Refresh if self.trial.connected() => {
                Plan::to(Refresh).named(self.refresh_label())
            }
            Command::Search => Plan::to(Search),
            Command::Filters => {
                let count = page.arrangement.filters.iter().count();
                let plan = Plan::to(Menu(narrowing::Menu::Filters));
                if count > 0 { plan.about(format!("{count} on")) } else { plan }
            }
            Command::HideDone => Plan::to(HideDone)
                .named(narrowing::hide_done_name(page.provider()))
                .on(page.arrangement.hide_done),
            Command::Sort => {
                let by = narrowing::sort_name(page.arrangement.sort.by, page.provider());
                Plan::to(Menu(narrowing::Menu::Sort)).about(by)
            }
            Command::ResetFilters => {
                let on = page.is_narrowed() || page.arrangement.hide_done;
                Plan::to(ResetFilters).unless(!on, "No search or filter is on.")
            }
            Command::LinkedIssues if !live => Plan::to(Links).on(page.links),
            Command::OpenDetails if page.opened == Some(n) => return None,
            Command::OpenDetails if row.is_none() => Plan::never(NO_ISSUE),
            Command::OpenDetails => Plan::to(Toggle(n)),
            Command::CloseDetails => {
                page.opened?;
                Plan::to(Close)
            }
            Command::Fold | Command::Unfold => {
                let folded = row.is_some_and(|row| row.branch) && page.folded.contains(&n);
                if folded != (command == Command::Unfold) {
                    return None;
                }
                match row {
                    None => Plan::never(NO_ISSUE),
                    Some(row) if !row.branch => {
                        Plan::never("The selected issue has no children in this tree.")
                    }
                    Some(_) if page.is_narrowed() => {
                        Plan::never("Folding is off while a search or filter is on.")
                    }
                    Some(_) => Plan::to(Fold(n)),
                }
            }
            Command::Follow => self.follow_plan(row.is_some()),
            Command::SameStatus => {
                let status = page.issue(n).status;
                if row.is_none() || status.is_empty() {
                    Plan::never(NO_ISSUE)
                } else {
                    let on = page
                        .arrangement
                        .filters
                        .has(Facet::Status, &Choice::Name(status.clone()));
                    Plan::to(Filter(n)).named(format!("Filter by {status}")).on(on)
                }
            }
            Command::Edit if self.trial.connected() => {
                if self.trial.review && !self.live_edit_account() {
                    return None;
                }
                self.edit_plan(edit::Action::Open).named(self.edit_name())
            }
            Command::ChangeStatus
            | Command::ChangePriority
            | Command::ChangeAssignee
            | Command::AssignToMe
            | Command::ChangeLabels
            | Command::CloseIssue
            | Command::ReopenIssue => return self.field_plan(command),
            Command::AddComment => return self.writing_plan(Kind::Comment),
            Command::EditDescription => return self.writing_plan(Kind::Description),
            Command::ShowTask => {
                let tasks = self.tasks.as_ref()?;
                Plan::to(RevealTask(tasks.ids[tasks.cursor?]))
            }
            Command::Leave => Plan::to(if self.help {
                Help
            } else {
                self.tasks.as_ref()?;
                Tasks
            }),
            Command::CloseTab => Plan::to(CloseTab)
                .about(page.heading(page.root).0)
                .unless(self.tabs.len() < 2, "Keep one tab open."),
            Command::GithubTrial | Command::JiraTrial if !live && !self.trial.review => {
                Plan::to(match command {
                    _ if self.trial.connected() => Disconnect,
                    Command::JiraTrial => JiraSetup,
                    _ => TrialSetup,
                })
            }
            Command::EndTrial if self.trial.connected() && !self.trial.review => {
                Plan::to(Disconnect)
            }
            Command::ConnectTrial if self.trial.confirming() => Plan::to(Connect),
            Command::CancelTrial if self.trial.confirming() => Plan::to(CancelTrial),
            Command::MainAnswer | Command::SendText | Command::OtherAnswer => {
                let (main, other) = self.answers()?;
                let sends = self.area() == Area::Writing;
                let (name, action) = match command {
                    Command::OtherAnswer => other,
                    _ if (command == Command::SendText) == sends => main?,
                    _ => return None,
                };
                Plan::to(Edit(action))
                    .named(name)
                    .unless(self.trial.edits.is_busy(), SAVING)
            }
            Command::DiscardDraft if self.can_discard_draft() => {
                Plan::to(Edit(edit::Action::Discard))
            }
            #[cfg(feature = "pilot")]
            Command::Pin => Plan::to(Ask(position::Ask::Pin)),
            #[cfg(feature = "pilot")]
            Command::Roots => Plan::to(Ask(position::Ask::Roots)),
            #[cfg(feature = "pilot")]
            Command::ReopenTab => Plan::to(Ask(position::Ask::Reopen)),
            _ => return None,
        })
    }

    fn follow_plan(&self, selected: bool) -> Plan<DeskAction> {
        let (page, n) = (&self.page, self.page.selected);
        if !selected {
            return Plan::never(NO_ISSUE);
        }
        if page.destination(n) != Ok(n) {
            return Plan::to(DeskAction::Jump(n));
        }
        if self.trial.is_live() && !page.query.is_empty() {
            return Plan::to(DeskAction::Jump(n)).named("Reveal in tree");
        }
        match page.links_for(n).first() {
            Some(&(link, relation)) => Plan::to(DeskAction::Jump(link))
                .about(format!("{relation} {}", page.issue(link).key)),
            None => Plan::never("The selected issue has no link to follow."),
        }
    }

    /// Why nothing but the card on screen can be used.
    fn holding(&self) -> Option<&'static str> {
        if self.trial.edits.is_busy() {
            Some(SAVING)
        } else {
            self.editor.as_ref().map(|_| EDITING)
        }
    }

    /// Leaves Help and Next tasks for something in the tree.
    fn show_tree(&mut self) {
        self.help = false;
        self.tasks = None;
    }

    fn area(&self) -> Area {
        if matches!(&self.editor, Some(edit::Editor::Write(writing)) if !writing.discard) {
            Area::Writing
        } else if self.editor.is_some() {
            Area::Edit
        } else if self.help {
            Area::Help
        } else if self.tasks.is_some() {
            Area::NextTasks
        } else {
            Area::Tree
        }
    }

    /// Everything to choose in this tree.
    pub(crate) fn offers(&self, cx: &mut Context<Self>) -> Contents {
        let view = cx.weak_entity();
        let run = |act: fn(&mut Self, Command, &mut Window, &mut Context<Self>), command| -> Run {
            let view = view.clone();
            Rc::new(move |w, cx| {
                let _ = view.update(cx, |s, cx| act(s, command, w, cx));
            })
        };
        let (held, area) = (self.holding(), self.area());
        let mut entries = vec![];
        for &command in Command::ALL {
            // The window around the tree lists its own.
            let elsewhere = matches!(command, Command::Pin | Command::Roots | Command::ReopenTab);
            let trial = matches!(command, Command::GithubTrial | Command::JiraTrial)
                && (self.trial.connected() || self.trial.confirming());
            if elsewhere || trial || command == Command::OtherView {
                continue;
            }
            let Some(plan) = self.plan(command) else { continue };
            let answer = matches!(
                command,
                Command::MainAnswer
                    | Command::OtherAnswer
                    | Command::SendText
                    | Command::DiscardDraft
            );
            let shown = matches!(plan.act, Some(DeskAction::Menu(menu)) if self.menu == Some(menu));
            let mut entry = Entry::command(command, &plan, run(Self::choose, command))
                .shown(shown)
                .blocked(held.filter(|_| !answer));
            let key = match command {
                Command::Outline if self.graph => Command::OtherView,
                Command::Graph if !self.graph => Command::OtherView,
                Command::EndTrial if self.trial.provider() == Provider::Jira => Command::JiraTrial,
                Command::EndTrial => Command::GithubTrial,
                other => other,
            };
            let works = key.definition().places.contains(&area)
                || self.trial.confirming() && key.definition().places.contains(&Area::Trial);
            entry.shortcut = key.shortcut().filter(|_| works);
            entries.push(entry);
        }
        self.offer_tabs(area, held, &mut entries, cx);
        self.offer_choices(held, &mut entries, cx);
        entries.extend(settings::offers(cx));
        let (open, menu) = (view.clone(), view.clone());
        Contents {
            entries,
            trees: self.trees(),
            open: Rc::new(move |root, id, w, cx| {
                let _ = open.update(cx, |s, cx| {
                    s.show_tree();
                    s.do_it(DeskAction::Show(root, id), w, cx)
                });
            }),
            held,
            close_menus: Rc::new(move |w, cx| {
                let _ = menu.update(cx, |s, cx| s.close_menu(false, w, cx));
            }),
        }
    }

    /// Closes Filters or Sort. The tree gets the focus if one of them, or the `other` menu, was open.
    pub(crate) fn close_menu(&mut self, other: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() || other {
            self.focus.focus(w, cx);
            cx.notify();
        }
    }

    /// Runs `command` from the list of commands, as its button would.
    fn choose(&mut self, command: Command, w: &mut Window, cx: &mut Context<Self>) {
        let Some(act) = self.plan(command).and_then(|plan| plan.act) else {
            return;
        };
        match command {
            // These have a use in Help or Next tasks.
            Command::Help | Command::Leave | Command::Refresh => {}
            Command::NextTasks | Command::ShowTask => self.help = false,
            _ if self.editor.is_none() => self.show_tree(),
            _ => {}
        }
        self.do_it(act, w, cx);
        cx.notify();
    }

    /// The loaded trees. All tabs of the sample share one.
    fn trees(&self) -> Vec<Page> {
        if !self.trial.is_live() {
            return vec![self.page.clone()];
        }
        let tab = |id: &Id| match *id == self.page.root {
            true => Some(self.page.clone()),
            false => self.saved.get(id).map(|tab| tab.page.clone()),
        };
        self.tabs.iter().filter_map(tab).collect()
    }

    fn offer_tabs(
        &self,
        area: Area,
        held: Option<&'static str>,
        entries: &mut Vec<Entry>,
        cx: &mut Context<Self>,
    ) {
        for (ix, &id) in self.tabs.iter().enumerate() {
            let page = self.saved.get(&id).map_or(&self.page, |tab| &tab.page);
            let page = if id == self.page.root { &self.page } else { page };
            let (key, title) = page.heading(id);
            let view = cx.weak_entity();
            let run: Run = Rc::new(move |w, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.show_tree();
                    s.do_it(DeskAction::Tab(id), w, cx);
                    cx.notify();
                });
            });
            let mut entry = Entry::new(Group::Tabs, format!("{key}  {title}"), run)
                .key(key)
                .on(id == self.page.root)
                .blocked(held);
            if area == Area::Tree {
                entry.shortcut = Command::SwitchTab.nth_shortcut(ix);
            }
            entries.push(entry);
        }
    }

    /// Every filter and order, which the menus show one at a time.
    fn offer_choices(
        &self,
        held: Option<&'static str>,
        entries: &mut Vec<Entry>,
        cx: &mut Context<Self>,
    ) {
        let mut add = |id: String,
                       name: String,
                       on: bool,
                       blocked: Option<&'static str>,
                       act: Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>| {
            let view = cx.weak_entity();
            let run: Run = Rc::new(move |w, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.show_tree();
                    act(s, w, cx);
                    cx.notify();
                });
            });
            entries.push(
                Entry::new(Group::Filters, name, run)
                    .id(id)
                    .on(on)
                    .quiet()
                    .blocked(held.or(blocked)),
            );
        };
        let provider = self.page.provider();
        let arrangement = &self.page.arrangement;
        for by in self.sorts() {
            let name = format!("Sort by {}", narrowing::sort_name(by, provider));
            let act = move |s: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                s.do_it(DeskAction::SortBy(by), w, cx)
            };
            add(String::new(), name, arrangement.sort.by == by, None, Rc::new(act));
        }
        let unsorted = arrangement.sort.by == SortBy::Provider;
        for (name, down) in narrowing::direction_names(arrangement.sort.by).into_iter().zip([false, true]) {
            let act = move |s: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                s.do_it(DeskAction::SortDescending(down), w, cx)
            };
            add(
                String::new(),
                format!("Sort direction: {name}"),
                !unsorted && arrangement.sort.descending == down,
                unsorted.then_some("Choose what to sort by first."),
                Rc::new(act),
            );
        }
        let unknown = self.page.me_unavailable();
        for (facet, offers) in self.page.offers() {
            for offer in offers {
                let on = arrangement.filters.has(facet, &offer.choice);
                let blocked = unknown.filter(|_| offer.choice == Choice::Me && !on);
                let name = narrowing::filter_name(facet, &offer.choice, &offer.name);
                let choice = offer.choice;
                // Two people can have the same name.
                let id = format!("{choice:?}");
                let act = move |s: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                    s.toggle_filter(facet, choice.clone(), cx)
                };
                add(id, name, on, blocked, Rc::new(act));
            }
        }
    }
}
