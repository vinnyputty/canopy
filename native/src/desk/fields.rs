//! Changing the status, priority, assignee or labels of the selected issue.

use super::{
    edit::{Action, Editor, Next, unconfirmed},
    *,
};
use crate::commands::Plan;
use crate::fields::{
    Change, Choice as Offered, Choices, Current, FieldProblem, UNASSIGNED, assignees, shown,
};
use std::{cell::RefCell, time::Duration};

#[path = "fields_panel.rs"]
mod panel;
#[path = "fields_sample.rs"]
mod sample;

/// How long typing has to pause before the provider is asked.
const PAUSE: Duration = Duration::from_millis(300);
/// How many choices are drawn before the person asks for more.
const ROOM: usize = 100;
pub(super) const SEVERAL: &str = "This issue has more than one assignee. Change them on GitHub.";
const NEEDS_MORE: &str = "Needs more information. Open in Jira.";
const UNIDENTIFIED: &str = "This copy of the tree doesn't identify the assignee. Refresh it.";

/// What a person can ask to change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ask {
    Change(Facet),
    AssignToMe,
    Close,
    Reopen,
}

impl Ask {
    fn of(command: Command) -> Option<Self> {
        Some(match command {
            Command::ChangeStatus => Self::Change(Facet::Status),
            Command::ChangePriority => Self::Change(Facet::Priority),
            Command::ChangeAssignee => Self::Change(Facet::Assignee),
            Command::ChangeLabels => Self::Change(Facet::Label),
            Command::AssignToMe => Self::AssignToMe,
            Command::CloseIssue => Self::Close,
            Command::ReopenIssue => Self::Reopen,
            _ => return None,
        })
    }
    fn field(self) -> Facet {
        match self {
            Self::Change(field) => field,
            Self::AssignToMe => Facet::Assignee,
            Self::Close | Self::Reopen => Facet::Status,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Change(Facet::Status) => "Change status",
            Self::Change(Facet::Priority) => "Change priority",
            Self::Change(Facet::Assignee) => "Change assignee",
            Self::Change(Facet::Label) => "Change labels",
            Self::AssignToMe => Command::AssignToMe.name(),
            Self::Close => Command::CloseIssue.name(),
            Self::Reopen => Command::ReopenIssue.name(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Loading {
    First,
    Search,
    More,
}

/// What choosing a row does.
#[derive(Clone)]
enum Act {
    /// It is what the issue has already.
    Keep,
    Save(Change),
    Label(String),
}

/// One row of the list.
#[derive(Clone)]
struct Item {
    /// Tells it from every other row, also after the list was loaded again.
    mark: String,
    name: String,
    about: Option<String>,
    on: bool,
    blocked: Option<&'static str>,
    act: Act,
}

/// The card that changes one field.
pub(super) struct Pick {
    ask: Ask,
    /// The issue as the tree had it when the card opened.
    issue: Issue,
    find: Entity<InputState>,
    _typed: Subscription,
    list: FocusHandle,
    scroll: ScrollHandle,
    card: ScrollHandle,
    /// Whether the focus is in the list or below it, and what else decides if that is in sight:
    /// the size of the window and its text, and how much is said above the list.
    seen: Cell<(bool, Size<Pixels>, Pixels, usize)>,
    chosen: Option<String>,
    /// Whether the chosen row can't be chosen and the person tried.
    refused: bool,
    query: String,
    /// What the choices were searched for.
    answered: String,
    loading: Option<Loading>,
    /// Replacing or dropping it also drops the answer it waits for.
    read: Option<Task<()>>,
    error: Option<&'static str>,
    /// What the provider said last that the issue has. A change starts from this.
    current: Option<Current>,
    choices: Vec<Offered>,
    next: Option<u32>,
    room: usize,
    added: Vec<String>,
    removed: Vec<String>,
    /// The change that isn't known to be saved, and the words for it.
    unsaved: Option<(Change, String)>,
    problem: Option<FieldProblem>,
    /// Whether some of the labels in the last change were saved.
    in_part: bool,
    pub(super) discard: bool,
    pub(super) close_after_discard: bool,
    /// Whether the person came from the search field of the tree.
    from_search: bool,
}

/// What the search field of the list is called.
fn find_name(field: Facet) -> &'static str {
    match field {
        Facet::Status => "Find a status",
        Facet::Priority => "Find a priority",
        Facet::Assignee => "Find a person",
        Facet::Label => "Find a label",
    }
}

fn is_same(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|label| b.contains(label))
}

fn flip(labels: &mut Vec<String>, label: &str) {
    let before = labels.len();
    labels.retain(|l| l != label);
    if labels.len() == before {
        labels.push(label.to_owned());
    }
}

impl Pick {
    fn field(&self) -> Facet {
        self.ask.field()
    }
    fn provider(&self) -> Provider {
        self.issue.identity.project.connection.provider
    }
    /// Whether the provider does the searching.
    fn is_searched(&self) -> bool {
        matches!(self.field(), Facet::Assignee | Facet::Label)
    }
    fn has_several(&self) -> bool {
        matches!(&self.current, Some(Current::Assignees(people)) if people.len() > 1)
    }
    pub(super) fn is_unconfirmed(&self) -> bool {
        self.problem.as_ref().is_some_and(FieldProblem::is_unknown)
    }
    #[cfg(feature = "pilot")]
    pub(super) fn has_failed(&self) -> bool {
        self.problem.is_some()
    }
    fn lists(&self) -> bool {
        matches!(self.ask, Ask::Change(_)) && !self.has_several() && !self.is_unconfirmed()
    }
    fn is_on(&self, label: &String) -> bool {
        let Some(Current::Labels(now)) = &self.current else {
            return false;
        };
        self.added.contains(label) || now.contains(label) && !self.removed.contains(label)
    }
    fn toggle(&mut self, label: &str) {
        let Some(Current::Labels(now)) = &self.current else {
            return;
        };
        if now.iter().any(|l| l == label) {
            self.added.retain(|l| l != label);
            flip(&mut self.removed, label);
        } else {
            self.removed.retain(|l| l != label);
            flip(&mut self.added, label);
        }
        self.forget();
    }
    /// Drops what the last save said, because the person chose something else.
    fn forget(&mut self) {
        (self.unsaved, self.problem, self.in_part) = (None, None, false);
    }
    /// The labels the person wants now, unless the issue has exactly those.
    fn new_labels(&self) -> Option<(Change, String)> {
        let Some(Current::Labels(now)) = &self.current else {
            return None;
        };
        let kept = now.iter().filter(|l| !self.removed.contains(l));
        let added = self.added.iter().filter(|l| !now.contains(l));
        let value: Vec<_> = kept.chain(added).cloned().collect();
        (!is_same(&value, now)).then(|| {
            let words = Current::Labels(value.clone()).words();
            (Change::Labels { original: now.clone(), value }, words)
        })
    }
    /// Whether something was chosen that isn't known to be saved.
    pub(super) fn has_draft(&self) -> bool {
        self.unsaved.is_some() || self.new_labels().is_some()
    }

    fn items(&self) -> Vec<Item> {
        let Some(current) = &self.current else {
            return vec![];
        };
        let typed = self.query.to_lowercase();
        let has = |name: &str| name.to_lowercase().contains(&typed);
        // The provider can find a person by something other than the name.
        let answered = self.is_searched() && self.answered == self.query;
        let found = self.choices.iter().filter(|c| {
            answered || has(&c.name) || c.transition.as_ref().is_some_and(|step| has(&step.name))
        });
        let item = |mark: &str, name: &str, on, act| Item {
            mark: mark.into(),
            name: name.into(),
            about: None,
            on,
            blocked: None,
            act: if on { Act::Keep } else { act },
        };
        let mut items = vec![];
        match current {
            Current::Status(now) => {
                if has(&now.name) && !self.choices.iter().any(|c| c.id == now.id) {
                    items.push(item(&now.id, &now.name, true, Act::Keep));
                }
                items.extend(found.map(|c| {
                    let step = c.transition.as_ref();
                    let save = Act::Save(Change::Status {
                        original: now.id.clone(),
                        value: c.id.clone(),
                        transition: step.map(|step| step.id.clone()),
                    });
                    let mark = match step {
                        Some(step) => format!("{}/{}", c.id, step.id),
                        None => c.id.clone(),
                    };
                    let shared = self.choices.iter().filter(|other| other.id == c.id).count() > 1;
                    Item {
                        about: step.filter(|_| shared).map(|step| step.name.clone()),
                        blocked: step.filter(|step| step.needs_fields).map(|_| NEEDS_MORE),
                        ..item(&mark, &c.name, c.id == now.id, save)
                    }
                }));
            }
            Current::Priority(now) => {
                let original = now.as_ref().map(|now| now.id.clone());
                items.extend(found.map(|c| {
                    let save = Act::Save(Change::Priority {
                        original: original.clone(),
                        value: c.id.clone(),
                    });
                    item(&c.id, &c.name, original.as_ref() == Some(&c.id), save)
                }));
            }
            Current::Assignees(now) => {
                let now = now.first();
                let original = now.map(|now| now.id.clone());
                if has(UNASSIGNED) {
                    let save = Act::Save(Change::Assignee {
                        original: original.clone(),
                        value: None,
                    });
                    items.push(item("", UNASSIGNED, now.is_none(), save));
                }
                if let Some(now) = now
                    && has(&now.name)
                    && !self.choices.iter().any(|c| c.id == now.id)
                {
                    items.push(item(&now.id, &now.name, true, Act::Keep));
                }
                items.extend(found.map(|c| {
                    let save = Act::Save(Change::Assignee {
                        original: original.clone(),
                        value: Some(Person { id: c.id.clone(), name: c.name.clone() }),
                    });
                    item(&c.id, &c.name, original.as_ref() == Some(&c.id), save)
                }));
            }
            Current::Labels(now) => {
                let mine = now.iter().chain(self.added.iter().filter(|l| !now.contains(l)));
                let mine: Vec<_> = mine.collect();
                let others = found.map(|c| &c.id).filter(|label| !mine.contains(label));
                let labels = mine.iter().copied().filter(|label| has(label)).chain(others);
                items.extend(labels.map(|label| Item {
                    act: Act::Label(label.clone()),
                    ..item(label, label, self.is_on(label), Act::Keep)
                }));
            }
        }
        items
    }
}

impl Desk {
    /// Who "me" is when an issue is assigned.
    pub(super) fn me(&self) -> Option<Person> {
        #[cfg(feature = "pilot")]
        if let Some((account, _)) = self.trial.edits.live() {
            return Some(Person {
                id: account.id.clone(),
                name: account.label.clone(),
            });
        }
        self.trial.can_edit().then(|| sample::me(self.trial.provider()))
    }

    /// Opening something that changes the selected issue, or why that can't be done.
    pub(super) fn edit_plan(&self, action: Action) -> Plan<DeskAction> {
        let old = self.trial.is_old(self.page.root);
        let n = self.page.selected;
        Plan::to(DeskAction::Edit(action))
            .unless(!self.rows.iter().any(|row| row.id == n), offers::NO_ISSUE)
            .unless(old, "Editing is off until this tree updates.")
            .unless(!self.editable(), "The selected issue can’t be edited here.")
    }

    /// The same for the commands that change one field. `None` if this issue doesn't have it.
    pub(super) fn field_plan(&self, command: Command) -> Option<Plan<DeskAction>> {
        let ask = Ask::of(command)?;
        if !self.trial.connected() || self.trial.review && !self.live_edit_account() {
            return None;
        }
        let issue = self.page.issue(self.page.selected);
        let github = self.page.provider() == Provider::Github;
        let plan = self.edit_plan(Action::Pick(ask));
        match ask {
            Ask::Change(Facet::Priority) => (!github).then_some(plan),
            Ask::Change(_) => Some(plan),
            Ask::Close => (github && issue.done == Some(false)).then_some(plan),
            Ask::Reopen => (github && issue.done == Some(true)).then_some(plan),
            Ask::AssignToMe => {
                let me = self.me()?;
                let now = self.assigned(&issue);
                if matches!(now.as_deref(), Some([only]) if only.id == me.id) {
                    return None;
                }
                Some(
                    plan.unless(now.is_none(), UNIDENTIFIED)
                        .unless(now.is_some_and(|now| now.len() > 1), SEVERAL),
                )
            }
        }
    }

    /// What turning editing on leads to if this was asked for: the words on the button, and what
    /// happens to the issue. `None` if the person still has to choose something.
    pub(super) fn enable_and(&self, next: Next) -> Option<(&'static str, String)> {
        let Next::Pick(ask) = next else {
            return None;
        };
        let issue = self.page.issue(self.page.selected);
        let key = &issue.key;
        Some(match ask {
            Ask::Change(_) => return None,
            Ask::Close => ("Enable and close", format!("Then {key} is closed.")),
            Ask::Reopen => ("Enable and reopen", format!("Then {key} is reopened.")),
            Ask::AssignToMe => {
                let me = self.me()?.name;
                let old = self.assigned(&issue).into_iter().flatten().next();
                let instead = old.map(|old| format!(" instead of {}", old.name));
                let instead = instead.unwrap_or_default();
                ("Enable and assign", format!("Then {key} is assigned to {me}{instead}."))
            }
        })
    }

    /// Why a check can't run right now.
    pub(super) fn unchecked(&self) -> Option<&'static str> {
        #[cfg(feature = "pilot")]
        if let Some(reason) = self.held() {
            return Some(reason);
        }
        self.edit_plan(Action::Check).blocked
    }

    fn assigned(&self, issue: &Issue) -> Option<Vec<Person>> {
        if self.live_edit_account() {
            return assignees(issue);
        }
        match self.trial.edits.field(issue, Facet::Assignee) {
            Current::Assignees(people) => Some(people),
            _ => None,
        }
    }

    /// Starts to change a field, once editing is allowed.
    pub(super) fn open_pick(&mut self, ask: Ask, w: &mut Window, cx: &mut Context<Self>) {
        let issue = self.page.issue(self.page.selected);
        let direct = match ask {
            Ask::Change(_) => None,
            Ask::AssignToMe => {
                let (Some(me), Some(now)) = (self.me(), self.assigned(&issue)) else {
                    return;
                };
                if now.len() > 1 {
                    return;
                }
                let original = now.first().map(|now| now.id.clone());
                let words = me.name.clone();
                Some((Change::Assignee { original, value: Some(me) }, words))
            }
            Ask::Close | Ask::Reopen => {
                let (value, words) = match ask {
                    Ask::Close => ("closed", "Closed"),
                    _ => ("open", "Open"),
                };
                let original = issue.facts.status_id.clone();
                let original = original.unwrap_or_else(|| issue.status.to_lowercase());
                let value = value.to_owned();
                let change = Change::Status { original, value, transition: None };
                Some((change, words.to_owned()))
            }
        };
        let find = cx.new(|cx| InputState::new(w, cx).placeholder(find_name(ask.field())));
        let typed = cx.subscribe_in(&find, w, |s: &mut Self, find, event, w, cx| {
            if matches!(event, InputEvent::Change) {
                let query = find.read(cx).value().trim().to_owned();
                s.find_choice(query, w, cx);
            }
        });
        let from_search = self.input.focus_handle(cx).is_focused(w);
        self.menu = None;
        self.notice = None;
        self.editor = Some(Editor::Pick(Box::new(Pick {
            ask,
            issue,
            find,
            _typed: typed,
            list: cx.focus_handle().tab_index(0).tab_stop(true),
            scroll: ScrollHandle::new(),
            card: ScrollHandle::new(),
            seen: Cell::default(),
            chosen: None,
            refused: false,
            query: String::new(),
            answered: String::new(),
            loading: None,
            read: None,
            error: None,
            current: None,
            choices: vec![],
            next: None,
            room: ROOM,
            added: vec![],
            removed: vec![],
            unsaved: direct.clone(),
            problem: None,
            in_part: false,
            discard: false,
            close_after_discard: false,
            from_search,
        })));
        self.focus_pick(w, cx);
        match direct {
            Some(_) => self.send(false, w, cx),
            None => self.load(Loading::First, w, cx),
        }
    }

    fn pick(&mut self) -> Option<&mut Pick> {
        match &mut self.editor {
            Some(Editor::Pick(pick)) => Some(pick),
            _ => None,
        }
    }

    /// Whether the rows of the list can be used now.
    fn can_choose(&self, pick: &Pick) -> bool {
        pick.lists() && !pick.discard && !self.trial.edits.is_busy()
    }

    /// Gives the focus to the search field, or to the card if there is nothing to search or its
    /// main answer comes first.
    pub(super) fn focus_pick(&self, w: &mut Window, cx: &mut Context<Self>) {
        match &self.editor {
            Some(Editor::Pick(pick)) if self.can_choose(pick) && pick.problem.is_none() => {
                pick.find.update(cx, |find, cx| find.focus(w, cx))
            }
            _ => self.focus.focus(w, cx),
        }
    }

    fn load(&mut self, kind: Loading, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "pilot")]
        let live = self.trial.edits.live();
        let Some(pick) = self.pick() else {
            return;
        };
        let start = match kind {
            Loading::More => pick.next.unwrap_or(0),
            Loading::First | Loading::Search => 0,
        };
        (pick.loading, pick.error) = (Some(kind), None);
        let (issue, field, query) = (pick.issue.clone(), pick.field(), pick.query.clone());
        cx.notify();
        #[cfg(feature = "pilot")]
        if let Some((account, edits)) = live {
            let read = cx.spawn_in(w, async move |this, cx| {
                if kind == Loading::Search {
                    cx.background_executor().timer(PAUSE).await;
                }
                let asked = query.clone();
                let list = cx.background_spawn(async move {
                    (edits.list)(&account, &issue, field, &asked, start)
                });
                let list = list.await;
                let _ = this.update_in(cx, |s, w, cx| s.listed(kind, query, list, w, cx));
            });
            if let Some(pick) = self.pick() {
                pick.read = Some(read);
            }
            return;
        }
        let _ = PAUSE;
        let list = self.trial.edits.choices(&self.page, &issue, field, &query, start);
        self.listed(kind, query, list, w, cx);
    }

    fn listed(
        &mut self,
        kind: Loading,
        query: String,
        list: Result<Choices, &'static str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pick) = self.pick() else {
            return;
        };
        pick.loading = None;
        match list {
            Err(reason) => pick.error = Some(reason),
            Ok(list) => {
                pick.current = Some(list.current);
                if kind != Loading::More {
                    pick.choices.clear();
                }
                for choice in list.choices {
                    if !pick.choices.contains(&choice) {
                        pick.choices.push(choice);
                    }
                }
                (pick.next, pick.answered) = (list.next, query);
                let items = pick.items();
                pick.chosen = pick.chosen.take().filter(|m| items.iter().any(|i| i.mark == *m));
                if !pick.lists() {
                    self.focus.focus(w, cx);
                }
            }
        }
        cx.notify();
    }

    fn find_choice(&mut self, query: String, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pick) = self.pick().filter(|pick| pick.query != query) else {
            return;
        };
        pick.query = query;
        (pick.chosen, pick.refused, pick.room) = (None, false, ROOM);
        pick.scroll = ScrollHandle::new();
        if pick.is_searched() {
            self.load(Loading::Search, w, cx);
        }
        cx.notify();
    }

    fn show_more(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pick) = self.pick() else {
            return;
        };
        // The button may go away, and Down then leads to the first new row.
        let items = pick.items();
        if let Some(last) = items.iter().take(pick.room).last() {
            (pick.chosen, pick.refused) = (Some(last.mark.clone()), false);
            pick.list.focus(w, cx);
        }
        if items.len() > pick.room {
            pick.room += ROOM;
            cx.notify();
        } else if pick.next.is_some() {
            pick.room += ROOM;
            self.load(Loading::More, w, cx);
        }
    }

    /// Asks again after a list could not be read.
    fn load_again(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let more = self.pick().is_some_and(|pick| {
            pick.current.is_some() && pick.next.is_some() && pick.answered == pick.query
        });
        self.load(if more { Loading::More } else { Loading::First }, w, cx);
        self.focus_pick(w, cx);
    }

    /// Does what the row called `mark` says.
    fn choose_item(&mut self, mark: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Editor::Pick(pick)) = &self.editor else {
            return;
        };
        if !self.can_choose(pick) {
            return;
        }
        let Some(item) = pick.items().into_iter().find(|item| item.mark == mark) else {
            return;
        };
        let pick = self.pick().unwrap();
        pick.chosen = Some(item.mark);
        pick.refused = item.blocked.is_some();
        cx.notify();
        if pick.refused {
            return;
        }
        match item.act {
            Act::Keep => self.close_pick(w, cx),
            Act::Label(label) => pick.toggle(&label),
            Act::Save(change) => {
                pick.forget();
                pick.unsaved = Some((change, item.name));
                self.send(false, w, cx);
            }
        }
    }

    /// Sends the change, or only asks whether it arrived.
    fn send(&mut self, check_only: bool, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "pilot")]
        let (held, live) = (self.held(), self.trial.edits.live());
        let eligible = self.editable();
        let issue = self.page.issue(self.page.selected);
        let Some(pick) = self.pick() else {
            return;
        };
        let Some((change, _)) = pick.unsaved.clone() else {
            return;
        };
        cx.notify();
        #[cfg(feature = "pilot")]
        if let Some(reason) = held {
            // Whether an earlier save arrived is still unknown. The card says so.
            if !check_only {
                pick.problem = Some(FieldProblem::Held(reason));
                self.focus.focus(w, cx);
            }
            return;
        }
        if !eligible || issue.identity != pick.issue.identity {
            if !check_only {
                self.sent(Err(FieldProblem::Denied), w, cx);
            }
            return;
        }
        // A list on its way was read before this change.
        (pick.read, pick.loading) = (None, None);
        #[cfg(feature = "pilot")]
        if let Some((account, edits)) = live {
            self.trial.edits.begin();
            self.focus.focus(w, cx);
            let save = cx.background_spawn(async move {
                (edits.field)(&account, &issue, &change, check_only)
            });
            cx.spawn_in(w, async move |this, cx| {
                let result = save.await;
                let _ = this.update_in(cx, |s, w, cx| {
                    s.trial.edits.end();
                    s.sent(result, w, cx)
                });
            })
            .detach();
            return;
        }
        let result = self.trial.edits.save_field(&issue, &change, check_only);
        self.sent(result, w, cx);
    }

    fn sent(
        &mut self,
        result: Result<Current, FieldProblem>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let live = self.live_edit_account();
        let Some(pick) = self.pick() else {
            return;
        };
        let problem = match result {
            Ok(now) => {
                pick.current = Some(now);
                self.close_pick(w, cx);
                self.notice = Some(if live { "Saved and verified" } else { "Saved in this trial" });
                return;
            }
            Err(problem) => problem,
        };
        let mut again = false;
        match &problem {
            FieldProblem::Retry
            | FieldProblem::Held(_)
            | FieldProblem::Unknown
            | FieldProblem::Unchecked(_) => {}
            FieldProblem::Conflict(now) => {
                if let (Some((Change::Labels { original, value }, _)), Current::Labels(now)) =
                    (&pick.unsaved, now)
                {
                    let added = value.iter().filter(|l| !original.contains(l));
                    let removed = original.iter().filter(|l| !value.contains(l));
                    pick.in_part = added.into_iter().any(|l| now.contains(l))
                        || removed.into_iter().any(|l| !now.contains(l));
                } else {
                    // What can be chosen may depend on what the issue has.
                    pick.ask = Ask::Change(pick.field());
                    again = true;
                }
                pick.current = Some(now.clone());
                pick.unsaved = None;
            }
            FieldProblem::SeveralAssignees(people) => {
                pick.current = Some(Current::Assignees(people.clone()));
                pick.unsaved = None;
            }
            FieldProblem::OldAssigneeLeft { old, new } => {
                pick.current = Some(Current::Assignees(vec![old.clone(), new.clone()]));
                pick.unsaved = None;
            }
            FieldProblem::Unavailable => {
                pick.ask = Ask::Change(pick.field());
                (pick.unsaved, again) = (None, true);
            }
            FieldProblem::Invalid
            | FieldProblem::Denied
            | FieldProblem::NeedsFields
            | FieldProblem::Refused => pick.unsaved = None,
        }
        pick.problem = Some(problem);
        if again {
            self.load(Loading::First, w, cx);
        }
        self.focus.focus(w, cx);
        cx.notify();
    }

    /// Closes the card. The tree takes over what the provider said meanwhile.
    fn close_pick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Editor::Pick(pick)) = self.editor.take_if(|e| matches!(e, Editor::Pick(_))) else {
            return;
        };
        if let Some(now) = &pick.current
            && !now.is_shown(&pick.issue)
        {
            self.show_change(&pick.issue.identity, now, cx);
        }
        if pick.from_search {
            self.input.update(cx, |input, cx| input.focus(w, cx));
        } else {
            self.focus.focus(w, cx);
        }
        cx.notify();
    }

    /// Shows what an issue has now wherever it appears.
    fn show_change(&mut self, identity: &Identity, now: &Current, cx: &mut Context<Self>) {
        let changed = |page: &Page| {
            let rank = match now {
                Current::Priority(Some(now)) => page.priority_rank(&now.id),
                _ => None,
            };
            page.with_issue(identity, |issue| now.put(issue, rank))
        };
        self.change_everywhere(changed, cx);
    }

    /// Changes every view for which `changed` has another tree.
    pub(super) fn change_everywhere(
        &mut self,
        changed: impl Fn(&Page) -> Option<Page>,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "pilot")]
        self.trial.edits.mark_changed();
        // Many views share one tree, and go on sharing the new one.
        let done: RefCell<Vec<(Page, Option<Page>)>> = Default::default();
        let renewed = |page: &Page| {
            let known = done.borrow().iter().find(|(old, _)| old.shares_data(page)).cloned();
            if let Some((_, fresh)) = known {
                return fresh;
            }
            let fresh = changed(page);
            done.borrow_mut().push((page.clone(), fresh.clone()));
            fresh
        };
        self.renew(renewed, cx);
    }

    /// The buttons and Escape of this card, and the windows that ask before they close.
    pub(super) fn pick_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pick) = self.pick() else {
            return;
        };
        match action {
            Action::Save if !pick.discard && !pick.is_unconfirmed() => {
                if pick.field() == Facet::Label {
                    pick.unsaved = pick.new_labels();
                }
                if pick.unsaved.is_some() {
                    self.send(false, w, cx)
                } else if pick.lists() && pick.field() == Facet::Label && pick.current.is_some() {
                    self.close_pick(w, cx)
                }
            }
            Action::Check if !pick.discard && pick.is_unconfirmed() => self.send(true, w, cx),
            Action::Cancel | Action::Keep if pick.discard => {
                (pick.discard, pick.close_after_discard) = (false, false);
                self.focus_pick(w, cx);
            }
            Action::Cancel if pick.has_draft() => {
                pick.discard = true;
                self.focus.focus(w, cx);
            }
            Action::Cancel => self.close_pick(w, cx),
            Action::Discard if pick.discard => {
                let leave = pick.close_after_discard;
                self.close_pick(w, cx);
                if leave {
                    w.remove_window();
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// What the card offers: its main answer, if it has one, and the way out.
    pub(super) fn pick_answers(
        &self,
        pick: &Pick,
    ) -> (Option<(&'static str, Action)>, (&'static str, Action)) {
        if pick.discard {
            return (Some(("Discard", Action::Discard)), ("Keep editing", Action::Keep));
        }
        let main = match &pick.problem {
            Some(problem) if problem.is_unknown() => Some(("Check", Action::Check)),
            Some(problem) if problem.can_retry() => Some(("Retry", Action::Save)),
            _ if pick.lists() && pick.field() == Facet::Label => {
                Some((Command::MainAnswer.name(), Action::Save))
            }
            _ => None,
        };
        (main, (Command::OtherAnswer.name(), Action::Cancel))
    }
}

#[cfg(test)]
#[path = "fields_tests.rs"]
pub(super) mod tests;

#[cfg(all(test, feature = "pilot"))]
#[path = "fields_live_tests.rs"]
mod live_tests;
