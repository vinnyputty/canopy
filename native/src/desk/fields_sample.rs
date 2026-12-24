//! What the offline sample offers for each field, and saving it in memory.

use super::{super::edit::Store, *};
use crate::fields::{Priority, Status, Transition};
#[cfg(test)]
use super::super::edit::Fault;

/// How many people or labels the sample gives at once.
const PART: usize = 5;

/// The steps of its Jira workflow: where they lead, whether that is done, their names, and whether
/// they need more than a click.
const STEPS: [(&str, bool, &str, bool); 5] = [
    ("Open", false, "Start over", false),
    ("Blocked", false, "Wait for something", false),
    ("Done", true, "Finish", false),
    ("Done", true, "Skip", false),
    ("Duplicate", true, "Mark as duplicate", true),
];
const PRIORITIES: [&str; 4] = ["Highest", "High", "Normal", "Low"];
const LABELS: [&str; 6] = ["bug", "customer", "docs", "performance", "release", "security"];

/// The sample's data has names only, so those tell its values apart.
fn id(name: &str) -> String {
    name.to_lowercase()
}

fn person(name: &str) -> Person {
    Person { id: id(name), name: name.into() }
}

pub(super) fn me(provider: Provider) -> Person {
    person(match provider {
        Provider::Github => "sample-user",
        Provider::Jira => "Sample User",
    })
}

fn choice(name: &str) -> Offered {
    Offered { id: id(name), name: name.into(), done: None, transition: None }
}

impl Store {
    pub(in super::super) fn field(&self, issue: &Issue, field: Facet) -> Current {
        if let Some(now) = self.fields.get(&(issue.identity.clone(), field)) {
            return now.clone();
        }
        let facts = &issue.facts;
        match field {
            Facet::Status => Current::Status(Status {
                id: facts.status_id.clone().unwrap_or_else(|| id(&issue.status)),
                name: issue.status.clone(),
                done: issue.done == Some(true),
            }),
            Facet::Priority => Current::Priority(issue.priority.as_ref().map(|name| Priority {
                id: facts.priority_id.clone().unwrap_or_else(|| id(name)),
                name: name.clone(),
            })),
            Facet::Assignee => {
                let people = assignees(issue).unwrap_or_else(|| vec![person(&issue.who)]);
                Current::Assignees(people)
            }
            Facet::Label => Current::Labels(issue.labels.clone()),
        }
    }

    pub(super) fn choices(
        &self,
        page: &Page,
        issue: &Issue,
        field: Facet,
        query: &str,
        start: u32,
    ) -> Result<Choices, &'static str> {
        #[cfg(test)]
        if matches!(self.fault, Fault::Unlisted) {
            return Err("Provider unavailable. Check your network and retry.");
        }
        let provider = page.provider();
        let current = self.field(issue, field);
        let named = |facet: Facet| {
            let offers = page.offers().into_iter().find(|(f, _)| *f == facet);
            let offers = offers.map(|(_, offers)| offers).unwrap_or_default();
            offers
                .into_iter()
                .filter(|offer| !matches!(offer.choice, Choice::Me | Choice::Missing))
                .map(|offer| offer.name)
        };
        let part = |mut names: Vec<String>| {
            names.sort_by_key(|name| id(name));
            names.dedup();
            names.retain(|name| id(name).contains(&id(query)));
            let start = names.len().min(start as usize);
            let end = names.len().min(start + PART);
            let next = (end < names.len()).then_some(end as u32);
            (names[start..end].iter().map(|name| choice(name)).collect(), next)
        };
        let (choices, next) = match (field, provider) {
            (Facet::Status, Provider::Github) => {
                let states = [("open", "Open", false), ("closed", "Closed", true)];
                let states = states.map(|(id, name, done)| Offered {
                    id: id.into(),
                    done: Some(done),
                    ..choice(name)
                });
                (states.into(), None)
            }
            (Facet::Status, Provider::Jira) => {
                let steps = STEPS.iter().filter(|(name, ..)| *name != current.words());
                let steps = steps.map(|(name, done, step, needs_fields)| Offered {
                    done: Some(*done),
                    transition: Some(Transition {
                        id: id(step),
                        name: (*step).into(),
                        needs_fields: *needs_fields,
                    }),
                    ..choice(name)
                });
                (steps.collect(), None)
            }
            (Facet::Priority, _) => (PRIORITIES.map(choice).into(), None),
            (Facet::Assignee, _) => {
                part(named(field).chain([me(provider).name]).collect())
            }
            (Facet::Label, _) => {
                part(named(field).chain(LABELS.map(str::to_owned)).collect())
            }
        };
        Ok(Choices { current, choices, next })
    }

    pub(super) fn save_field(
        &mut self,
        issue: &Issue,
        change: &Change,
        check_only: bool,
    ) -> Result<Current, FieldProblem> {
        if !self.enabled {
            return Err(FieldProblem::Denied);
        }
        #[cfg(test)]
        match self.fault {
            Fault::Denied => return Err(FieldProblem::Denied),
            Fault::Unreadable if check_only => return Err(FieldProblem::Unknown),
            _ => {}
        }
        let field = change.field();
        match change.confirm(self.field(issue, field)) {
            Err(FieldProblem::Retry) if !check_only => {}
            known => return known,
        }
        // A missing acknowledgement cannot tell us whether the write applied.
        self.write_field(issue, change);
        #[cfg(test)]
        if matches!(self.fault, Fault::Unreadable) {
            return Err(FieldProblem::Unknown);
        }
        change.confirm(self.field(issue, field))
    }

    fn write_field(&mut self, issue: &Issue, change: &Change) {
        #[cfg(test)]
        {
            self.writes += 1;
            if matches!(self.fault, Fault::TimeoutBefore) {
                return;
            }
        }
        let now = match change {
            Change::Status { value, .. } => {
                let steps = STEPS.iter().map(|(name, done, ..)| (*name, *done));
                let known = steps.chain([("Closed", true)]).find(|(name, _)| id(name) == *value);
                let Some((name, done)) = known else {
                    return;
                };
                Current::Status(Status { id: value.clone(), name: name.into(), done })
            }
            Change::Priority { value, .. } => {
                let Some(name) = PRIORITIES.iter().find(|name| id(name) == *value) else {
                    return;
                };
                Current::Priority(Some(Priority { id: value.clone(), name: (*name).into() }))
            }
            Change::Assignee { value, .. } => {
                Current::Assignees(value.clone().into_iter().collect())
            }
            Change::Labels { value, .. } => Current::Labels(value.clone()),
        };
        #[cfg(test)]
        let now = if matches!(self.fault, Fault::Concurrent) {
            tests::someone_elses(change.field())
        } else {
            now
        };
        self.fields.insert((issue.identity.clone(), change.field()), now);
    }

    /// Puts every change into a tree that was read again.
    pub(in super::super) fn apply_fields(&self, page: Page) -> Page {
        self.fields.iter().fold(page, |page, ((identity, _), now)| {
            page.with_issue(identity, |issue| now.put(issue, None)).unwrap_or(page)
        })
    }
}
