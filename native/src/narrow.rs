//! Which rows of a tree are shown, and in what order.

use super::{Data, Id, Issue, Page, Provider};
use icu_normalizer::DecomposingNormalizerBorrowed;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashSet},
};

/// What the provider says about an issue beyond what its row shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    /// `None` if the provider's data doesn't identify them.
    pub assignees: Option<Vec<Person>>,
    pub status_id: Option<String>,
    pub priority_id: Option<String>,
    /// Counts up from the most urgent priority of the site.
    pub priority_rank: Option<u32>,
    pub gaps: Gaps,
}

/// What could not be read about an issue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gaps {
    /// Some or all of its children. The issue says so itself in `children_unknown`.
    #[serde(skip)]
    pub children: bool,
    pub comments: bool,
    /// Its repository isn't selected, so nothing was asked about it.
    pub not_selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facet {
    Assignee,
    Status,
    Priority,
    Label,
}

impl Facet {
    pub const ALL: [Self; 4] = [Self::Assignee, Self::Status, Self::Priority, Self::Label];
    pub fn name(self) -> &'static str {
        match self {
            Self::Assignee => "Assignee",
            Self::Status => "Status",
            Self::Priority => "Priority",
            Self::Label => "Label",
        }
    }
}

/// One value a filter accepts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Choice {
    /// The signed-in account.
    Me,
    /// No assignee, or no priority.
    Missing,
    Name(String),
    Id {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
}

impl Choice {
    /// Whether both accept the same value, even if one was named differently at the time.
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Name(a), Self::Name(b)) => same_text(a, b),
            (Self::Id { id: a, .. }, Self::Id { id: b, .. }) => a == b,
            _ => self == other,
        }
    }
    /// A value the provider gave as `id` and `name`. Without an ID, the name decides.
    fn accepts(&self, id: Option<&str>, value: &str) -> bool {
        match self {
            Self::Me | Self::Missing => false,
            Self::Name(name) => same_text(name, value),
            Self::Id { id: wanted, name } => match id {
                Some(id) => id == wanted,
                None => name.as_deref().is_some_and(|name| same_text(name, value)),
            },
        }
    }
}

/// Choices within one facet widen the result. Each facet narrows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Filters(BTreeMap<Facet, Vec<Choice>>);

impl Filters {
    pub fn is_empty(&self) -> bool {
        self.0.values().all(Vec::is_empty)
    }
    pub fn has(&self, facet: Facet, choice: &Choice) -> bool {
        self.of(facet).iter().any(|c| c.is_same(choice))
    }
    pub fn of(&self, facet: Facet) -> &[Choice] {
        self.0.get(&facet).map(Vec::as_slice).unwrap_or_default()
    }
    pub fn iter(&self) -> impl Iterator<Item = (Facet, &Choice)> {
        self.0
            .iter()
            .flat_map(|(facet, choices)| choices.iter().map(|choice| (*facet, choice)))
    }
    pub fn toggle(&mut self, facet: Facet, choice: Choice) {
        let choices = self.0.entry(facet).or_default();
        let before = choices.len();
        choices.retain(|c| !c.is_same(&choice));
        if choices.len() == before {
            choices.push(choice);
        }
        self.0.retain(|_, choices| !choices.is_empty());
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    /// The provider's own order.
    #[default]
    Provider,
    Key,
    Title,
    Priority,
    Assignee,
    Status,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sort {
    pub by: SortBy,
    /// The most urgent priority comes first when this is false.
    pub descending: bool,
}

/// How a tab narrows and orders its tree, apart from the search text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Arrangement {
    pub filters: Filters,
    pub hide_done: bool,
    pub sort: Sort,
}

/// A value to choose, as it appears in the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub choice: Choice,
    pub name: String,
    /// False for a chosen value that no issue in the tree has now.
    pub present: bool,
}

/// The rows left by the search, the filters and Hide done.
pub(super) struct Shown {
    rows: HashSet<Id>,
    matches: HashSet<Id>,
    /// Issues that match, or have a linked row that does.
    found: usize,
    /// Issues with a row, if nothing were folded.
    left: usize,
}

impl Shown {
    pub(super) fn has(&self, id: Id) -> bool {
        self.rows.contains(&id)
    }
    pub(super) fn matches(&self, id: Id) -> bool {
        self.matches.contains(&id)
    }
}

impl Page {
    /// Searching or filtering shows each match with its parents, whatever is folded.
    pub fn is_narrowed(&self) -> bool {
        !self.query.is_empty() || !self.arrangement.filters.is_empty()
    }

    /// The signed-in person's ID at the provider.
    fn me(&self) -> Option<&'static str> {
        let account = self.data.issues[&self.root]
            .identity
            .project
            .connection
            .account;
        Some(account.split_once(':')?.1).filter(|id| !id.is_empty())
    }

    /// Why "Assigned to me" can't be answered here.
    pub fn me_unavailable(&self) -> Option<&'static str> {
        if self.me().is_none() {
            return Some("This tree was opened without a signed-in account.");
        }
        let members = self.members();
        let issues = || members.iter().map(|(id, _)| &self.data.issues[id]);
        let known = |issue: &Issue| !is_unassigned(issue) && !is_unidentified(issue);
        (issues().any(is_unidentified) && !issues().any(known))
            .then_some("This copy of the tree doesn't identify the assignees. Refresh it.")
    }

    /// What "Assigned to me" can't answer, if that filter is on.
    pub fn me_unchecked(&self) -> Option<String> {
        if !self.arrangement.filters.has(Facet::Assignee, &Choice::Me) {
            return None;
        }
        if self.me().is_none() {
            let why = self.me_unavailable()?;
            return Some(format!("“Assigned to me” can't be checked. {why}"));
        }
        let members = self.members();
        let unknown = members.iter().filter(|(id, _)| is_unidentified(&self.data.issues[id]));
        let (issues, assignees) = match unknown.count() {
            0 => return None,
            1 => ("1 issue".to_owned(), "its assignee"),
            count => (format!("{count} issues"), "their assignees"),
        };
        Some(format!(
            "“Assigned to me” can't be checked for {issues}. This copy of the tree doesn't identify {assignees}. Refresh it."
        ))
    }

    /// Whether the provider said which priority is more urgent.
    pub fn knows_priority_order(&self) -> bool {
        let mut issues = self.data.issues.values();
        issues.all(|issue| issue.priority.is_none() || issue.facts.priority_rank.is_some())
    }

    /// How urgent the provider says this priority is, if the tree has an issue with it.
    pub fn priority_rank(&self, id: &str) -> Option<u32> {
        let mut issues = self.data.issues.values();
        issues.find(|issue| issue.facts.priority_id.as_deref() == Some(id))?.facts.priority_rank
    }

    pub fn provider(&self) -> Provider {
        self.data.issues[&self.root]
            .identity
            .project
            .connection
            .provider
    }

    /// How many issues the tree has, hidden ones included.
    pub fn size(&self) -> usize {
        self.members().len()
    }

    /// How many issues match the search and filters, by themselves or through a linked issue. If only
    /// Hide done is on, how many it leaves. Folds don't matter. `None` if nothing is hidden.
    pub fn found(&self) -> Option<usize> {
        let shown = self.shown(&self.query.trim().to_lowercase())?;
        Some(if self.is_narrowed() { shown.found } else { shown.left })
    }

    /// The issues under the root with their parents, parents first.
    fn members(&self) -> Vec<(Id, Id)> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![(self.root, 0)];
        while let Some((id, parent)) = stack.pop() {
            if seen.insert(id) {
                out.push((id, parent));
                stack.extend(self.data.children_of(id).iter().map(|child| (*child, id)));
            }
        }
        out
    }

    fn passes(&self, issue: &Issue, me: Option<&str>) -> bool {
        let filters = &self.arrangement.filters;
        Facet::ALL.into_iter().all(|facet| {
            let choices = filters.of(facet);
            choices.is_empty() || choices.iter().any(|choice| has(issue, facet, choice, me))
        })
    }

    /// `None` if nothing is hidden. `query` is lowercase and trimmed.
    pub(super) fn shown(&self, query: &str) -> Option<Shown> {
        let filtered = !self.arrangement.filters.is_empty();
        let hide_done = self.arrangement.hide_done;
        if query.is_empty() && !filtered && !hide_done {
            return None;
        }
        let me = self.me();
        let hidden = |issue: &Issue| hide_done && issue.done == Some(true);
        let members = self.members();
        let mut shown = Shown {
            rows: HashSet::with_capacity(members.len()),
            matches: HashSet::with_capacity(members.len()),
            found: 0,
            left: 0,
        };
        // Children come after their parents, so a kept row is known before its parent is checked.
        for &(id, parent) in members.iter().rev() {
            let issue = &self.data.issues[&id];
            let admitted = !hidden(issue) && self.passes(issue, me);
            let matches = admitted && (query.is_empty() || self.matches_query(id, query));
            if matches {
                shown.matches.insert(id);
            }
            let links = if self.links { self.data.links_of(id) } else { &[] };
            let mut linked = false;
            for (row, _) in links {
                if hide_done && self.linked_done(*row) == Some(true) {
                    continue;
                }
                // A linked row belongs to its issue: the filters judge that issue, not the target.
                let found = !query.is_empty() && admitted && self.matches_query(*row, query);
                if found {
                    shown.matches.insert(*row);
                    linked = true;
                }
                if found || (query.is_empty() && (admitted || !filtered)) {
                    shown.rows.insert(*row);
                }
            }
            shown.found += usize::from(matches || linked);
            if matches || linked || self.revealed == Some(id) || shown.rows.contains(&id) {
                shown.rows.insert(id);
                shown.rows.insert(parent);
                shown.left += 1;
            }
        }
        Some(shown)
    }

    fn linked_done(&self, row: Id) -> Option<bool> {
        match self.destination(row) {
            Ok(id) => self.data.issues[&id].done,
            Err(_) => self.linked_preview(row)?.done,
        }
    }

    /// The children of one row in the chosen order. Equal and missing values keep the provider's.
    pub(super) fn sorted(&self, children: &[Id]) -> Vec<Id> {
        let Sort { by, descending } = self.arrangement.sort;
        if by == SortBy::Provider {
            return children.to_vec();
        }
        let mut order: Vec<_> = children
            .iter()
            .map(|id| (value(&self.data.issues[id], by), *id))
            .collect();
        order.sort_by(|(a, _), (b, _)| match (a, b) {
            (Some(a), Some(b)) if descending => b.compare(a),
            (Some(a), Some(b)) => a.compare(b),
            (a, b) => a.is_none().cmp(&b.is_none()),
        });
        order.into_iter().map(|(_, id)| id).collect()
    }

    /// Changes the filters, Hide done or the sort.
    pub fn arrange(&mut self, change: impl FnOnce(&mut Arrangement)) {
        let mut next = self.arrangement.clone();
        change(&mut next);
        if next == self.arrangement {
            return;
        }
        self.change(|view| {
            if (&next.filters, next.hide_done)
                != (&view.arrangement.filters, view.arrangement.hide_done)
            {
                view.revealed = None;
                view.away = None;
            }
            view.arrangement = next;
        });
    }

    /// The values of each facet, then the chosen ones that the tree no longer has.
    pub fn offers(&self) -> [(Facet, Vec<Offer>); 4] {
        let members = self.members();
        let issues: Vec<_> = members.iter().map(|(id, _)| &self.data.issues[id]).collect();
        Facet::ALL.map(|facet| (facet, self.offers_of(facet, &issues)))
    }

    fn offers_of(&self, facet: Facet, issues: &[&Issue]) -> Vec<Offer> {
        let mut found: BTreeMap<String, (Option<u32>, Offer)> = BTreeMap::new();
        let mut add = |key: String, rank: Option<u32>, choice: Choice, name: &str| {
            found.entry(key).or_insert_with(|| {
                let name = name.to_owned();
                (rank, Offer { choice, name, present: true })
            });
        };
        let mut missing = false;
        for issue in issues {
            missing |= has(issue, facet, &Choice::Missing, None);
            match facet {
                Facet::Status => {
                    let name = &issue.status;
                    add(name.to_lowercase(), None, Choice::Name(name.clone()), name);
                }
                Facet::Priority => {
                    if let Some(name) = &issue.priority {
                        let rank = issue.facts.priority_rank;
                        add(name.to_lowercase(), rank, Choice::Name(name.clone()), name);
                    }
                }
                Facet::Label => {
                    for name in &issue.labels {
                        add(name.to_lowercase(), None, Choice::Name(name.clone()), name);
                    }
                }
                Facet::Assignee => match &issue.facts.assignees {
                    Some(people) => {
                        for Person { id, name } in people {
                            let choice = Choice::Id {
                                id: id.clone(),
                                name: Some(name.clone()),
                            };
                            add(id.clone(), None, choice, name);
                        }
                    }
                    None if !is_unassigned(issue) => {
                        let name = &issue.who;
                        add(name.to_lowercase(), None, Choice::Name(name.clone()), name);
                    }
                    None => {}
                },
            }
        }
        let mut found: Vec<_> = found.into_values().collect();
        found.sort_by(|(a, x), (b, y)| {
            (a.is_none(), a)
                .cmp(&(b.is_none(), b))
                .then_with(|| natural(&folded(&x.name), &folded(&y.name)))
        });
        let mut offers: Vec<_> = found.into_iter().map(|(_, offer)| offer).collect();
        let special = |choice: Choice, present| Offer {
            name: special_name(facet, &choice).into(),
            choice,
            present,
        };
        match facet {
            Facet::Assignee => {
                offers.insert(0, special(Choice::Missing, missing));
                offers.insert(0, special(Choice::Me, true));
            }
            Facet::Priority if !offers.is_empty() => {
                offers.push(special(Choice::Missing, missing));
            }
            _ => {}
        }
        let filters = &self.arrangement.filters;
        for choice in filters.of(facet) {
            if offers.iter().any(|offer| offer.choice.is_same(choice)) {
                continue;
            }
            let name = self.choice_name(facet, choice);
            // A value chosen by its ID stands in for the one offered by the same name.
            if let Some(offer) = offers.iter_mut().find(|offer| {
                matches!(offer.choice, Choice::Name(_))
                    && same_text(&offer.name, &name)
                    && !filters.has(facet, &offer.choice)
            }) {
                offer.choice = choice.clone();
                continue;
            }
            offers.push(Offer {
                choice: choice.clone(),
                name,
                present: false,
            });
        }
        offers
    }

    /// The name of a chosen value. One known by ID takes the name the tree has for it.
    pub fn choice_name(&self, facet: Facet, choice: &Choice) -> String {
        match choice {
            Choice::Me | Choice::Missing => special_name(facet, choice).into(),
            Choice::Name(name) => name.clone(),
            Choice::Id { id, name } => self
                .data
                .issues
                .values()
                .find_map(|issue| match facet {
                    Facet::Assignee => issue
                        .facts
                        .assignees
                        .iter()
                        .flatten()
                        .find(|person| person.id == *id)
                        .map(|person| person.name.clone()),
                    Facet::Status => (issue.facts.status_id.as_ref() == Some(id))
                        .then(|| issue.status.clone()),
                    Facet::Priority => (issue.facts.priority_id.as_ref() == Some(id))
                        .then(|| issue.priority.clone())
                        .flatten(),
                    Facet::Label => None,
                })
                .or_else(|| name.clone())
                .unwrap_or_else(|| format!("ID {id}")),
        }
    }
}

impl Data {
    pub(super) fn children_of(&self, id: Id) -> &[Id] {
        self.children.get(&id).map(Vec::as_slice).unwrap_or_default()
    }
    pub(super) fn links_of(&self, id: Id) -> &[(Id, &'static str)] {
        self.links.get(&id).map(Vec::as_slice).unwrap_or_default()
    }
}

fn special_name(facet: Facet, choice: &Choice) -> &'static str {
    match (facet, choice) {
        (_, Choice::Me) => "Me",
        (Facet::Assignee, _) => "Unassigned",
        (Facet::Priority, _) => "No priority",
        (Facet::Status, _) => "No status",
        (Facet::Label, _) => "No labels",
    }
}

fn is_unassigned(issue: &Issue) -> bool {
    match &issue.facts.assignees {
        Some(people) => people.is_empty(),
        None => issue.who.is_empty() || issue.who == "Unassigned",
    }
}

/// Whether an issue has an assignee without the ID that tells people apart.
fn is_unidentified(issue: &Issue) -> bool {
    issue.facts.assignees.is_none() && !is_unassigned(issue)
}

fn has(issue: &Issue, facet: Facet, choice: &Choice, me: Option<&str>) -> bool {
    let facts = &issue.facts;
    match (facet, choice) {
        (Facet::Assignee, Choice::Me) => me.is_some_and(|me| {
            facts
                .assignees
                .iter()
                .flatten()
                .any(|person| person.id == me)
        }),
        (_, Choice::Me) => false,
        (Facet::Assignee, Choice::Missing) => is_unassigned(issue),
        (Facet::Priority, Choice::Missing) => issue.priority.is_none(),
        (Facet::Label, Choice::Missing) => issue.labels.is_empty(),
        (Facet::Status, Choice::Missing) => false,
        (Facet::Assignee, _) => match &facts.assignees {
            Some(people) => people
                .iter()
                .any(|person| choice.accepts(Some(&person.id), &person.name)),
            None => !is_unassigned(issue) && choice.accepts(None, &issue.who),
        },
        (Facet::Status, _) => choice.accepts(facts.status_id.as_deref(), &issue.status),
        (Facet::Priority, _) => issue
            .priority
            .as_deref()
            .is_some_and(|name| choice.accepts(facts.priority_id.as_deref(), name)),
        (Facet::Label, _) => issue.labels.iter().any(|label| choice.accepts(None, label)),
    }
}

fn same_text(a: &str, b: &str) -> bool {
    let lower = |text: &str| text.chars().flat_map(char::to_lowercase).collect::<Vec<_>>();
    a == b
        || if a.is_ascii() && b.is_ascii() {
            a.eq_ignore_ascii_case(b)
        } else {
            lower(a) == lower(b)
        }
}

enum Value {
    Rank(u32),
    Text(String),
}

impl Value {
    fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Rank(a), Self::Rank(b)) => a.cmp(b),
            (Self::Text(a), Self::Text(b)) => natural(a, b),
            _ => Ordering::Equal,
        }
    }
}

fn value(issue: &Issue, by: SortBy) -> Option<Value> {
    Some(match by {
        SortBy::Provider => return None,
        SortBy::Priority => Value::Rank(issue.facts.priority_rank?),
        SortBy::Key => Value::Text(folded(&issue.key)),
        SortBy::Title => Value::Text(folded(&issue.title)),
        SortBy::Status => Value::Text(folded(&issue.status)),
        SortBy::Assignee if is_unassigned(issue) => return None,
        SortBy::Assignee => Value::Text(folded(&issue.who)),
    })
}

/// Lowercase without accents.
pub(crate) fn folded(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(text)
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Compares runs of digits by their value, so 9 comes before 10.
pub(crate) fn natural(mut a: &str, mut b: &str) -> Ordering {
    let digits = |text: &str| {
        text.find(|c: char| !c.is_ascii_digit())
            .unwrap_or(text.len())
    };
    loop {
        let (x, y) = (digits(a), digits(b));
        if x > 0 && y > 0 {
            let (left, right) = (
                a[..x].trim_start_matches('0'),
                b[..y].trim_start_matches('0'),
            );
            let order = left.len().cmp(&right.len()).then_with(|| left.cmp(right));
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (&a[x..], &b[y..]);
            continue;
        }
        let (mut left, mut right) = (a.chars(), b.chars());
        match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (x, y) if x != y => return x.cmp(&y),
            _ => (a, b) = (left.as_str(), right.as_str()),
        }
    }
}

#[cfg(test)]
#[path = "narrow_tests.rs"]
mod tests;
