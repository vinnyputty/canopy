//! What an issue has in the fields that can be changed, and a change to one of them.

use crate::model::{Facet, Issue, Person};
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) done: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Priority {
    pub(crate) id: String,
    pub(crate) name: String,
}

/// What the provider says the issue has now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Current {
    Status(Status),
    Priority(Option<Priority>),
    /// Jira has one at most.
    Assignees(Vec<Person>),
    Labels(Vec<String>),
}

/// The step in a Jira workflow that leads to a status.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Transition {
    pub(crate) id: String,
    pub(crate) name: String,
    /// Jira asks for more than Canopy can fill in, so this one can't be saved.
    pub(crate) needs_fields: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    /// A label is its own ID. Two Jira transitions can lead to the same status.
    pub(crate) id: String,
    pub(crate) name: String,
    /// Known for every status and nothing else.
    pub(crate) done: Option<bool>,
    pub(crate) transition: Option<Transition>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choices {
    pub(crate) current: Current,
    pub(crate) choices: Vec<Choice>,
    /// Where to go on reading if there may be more.
    pub(crate) next: Option<u32>,
}

/// What the person saw, and what they want instead.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    Status {
        original: String,
        value: String,
        /// Jira needs it and GitHub has none.
        transition: Option<String>,
    },
    Priority {
        original: Option<String>,
        value: String,
    },
    /// The name of a GitHub person is their login, which is how GitHub takes a new assignee.
    Assignee {
        original: Option<String>,
        value: Option<Person>,
    },
    Labels {
        original: Vec<String>,
        value: Vec<String>,
    },
}

#[derive(Debug, PartialEq)]
#[cfg_attr(not(feature = "pilot"), expect(dead_code))]
pub(crate) enum FieldProblem {
    Invalid,
    Denied,
    /// The issue has something else now, perhaps only some of the new labels.
    Conflict(Current),
    /// Only GitHub allows that. Saving one would drop the others.
    SeveralAssignees(Vec<Person>),
    /// GitHub added the new person and didn't remove the old one.
    OldAssigneeLeft { old: Person, new: Person },
    /// The provider doesn't offer this value, or not for this issue.
    Unavailable,
    NeedsFields,
    /// The provider said no for a reason of its own, such as a rule in a Jira workflow.
    Refused,
    /// Nothing was sent, and why.
    Held(&'static str),
    /// The issue is as it was. The same change may be sent again.
    Retry,
    Unknown,
    /// As unknown as before, and why a check couldn't tell.
    Unchecked(&'static str),
}

impl FieldProblem {
    pub(crate) fn can_retry(&self) -> bool {
        matches!(self, Self::Held(_) | Self::Retry)
    }
    pub(crate) fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown | Self::Unchecked(_))
    }
}

/// The words for an issue without a priority, an assignee or labels.
const NO_PRIORITY: &str = "No priority";
pub(crate) const UNASSIGNED: &str = "Unassigned";
const NO_LABELS: &str = "No labels";

fn names(people: &[Person]) -> String {
    let names: Vec<_> = people.iter().map(|person| person.name.as_str()).collect();
    match names.is_empty() {
        true => UNASSIGNED.into(),
        false => names.join(", "),
    }
}

/// The people an issue in the tree is assigned to, unless the tree only has their names.
pub(crate) fn assignees(issue: &Issue) -> Option<Vec<Person>> {
    let nobody = issue.who.is_empty() || issue.who == UNASSIGNED;
    issue.facts.assignees.clone().or(nobody.then(Vec::new))
}

/// What the tree says an issue has.
pub(crate) fn shown(issue: &Issue, field: Facet) -> String {
    match field {
        Facet::Status => issue.status.clone(),
        Facet::Priority => issue.priority.clone().unwrap_or(NO_PRIORITY.into()),
        Facet::Assignee if issue.who.is_empty() => UNASSIGNED.into(),
        Facet::Assignee => issue.who.clone(),
        Facet::Label if issue.labels.is_empty() => NO_LABELS.into(),
        Facet::Label => issue.labels.join(", "),
    }
}

impl Current {
    pub(crate) fn words(&self) -> String {
        match self {
            Self::Status(status) => status.name.clone(),
            Self::Priority(None) => NO_PRIORITY.into(),
            Self::Priority(Some(priority)) => priority.name.clone(),
            Self::Assignees(people) => names(people),
            Self::Labels(labels) if labels.is_empty() => NO_LABELS.into(),
            Self::Labels(labels) => labels.join(", "),
        }
    }

    /// Whether the tree says that the issue has this. Names decide only where it has no IDs.
    pub(crate) fn is_shown(&self, issue: &Issue) -> bool {
        let facts = &issue.facts;
        match self {
            Self::Status(now) => match &facts.status_id {
                Some(id) => *id == now.id,
                None => issue.status == now.name,
            },
            Self::Priority(now) => match (&facts.priority_id, now) {
                (Some(id), Some(now)) => *id == now.id,
                (_, now) => issue.priority.as_ref() == now.as_ref().map(|now| &now.name),
            },
            Self::Assignees(now) => match assignees(issue) {
                Some(people) => {
                    people.len() == now.len()
                        && now.iter().all(|a| people.iter().any(|b| a.id == b.id))
                }
                None => issue.who == names(now),
            },
            Self::Labels(now) => {
                now.len() == issue.labels.len() && now.iter().all(|l| issue.labels.contains(l))
            }
        }
    }

    /// Puts this into an issue of the tree. `rank` is how urgent the priority is, if known.
    pub(crate) fn put(&self, issue: &mut Issue, rank: Option<u32>) {
        let facts = &mut issue.facts;
        match self {
            Self::Status(now) => {
                issue.status.clone_from(&now.name);
                issue.done = Some(now.done);
                facts.status_id = Some(now.id.clone());
            }
            Self::Priority(now) => {
                issue.priority = now.as_ref().map(|now| now.name.clone());
                facts.priority_id = now.as_ref().map(|now| now.id.clone());
                facts.priority_rank = rank;
            }
            Self::Assignees(now) => {
                issue.who = names(now);
                facts.assignees = Some(now.clone());
            }
            Self::Labels(now) => issue.labels.clone_from(now),
        }
    }
}

impl Change {
    pub(crate) fn field(&self) -> Facet {
        match self {
            Self::Status { .. } => Facet::Status,
            Self::Priority { .. } => Facet::Priority,
            Self::Assignee { .. } => Facet::Assignee,
            Self::Labels { .. } => Facet::Label,
        }
    }

    /// Whether an issue that has `current` got this change.
    pub(crate) fn confirm(&self, current: Current) -> Result<Current, FieldProblem> {
        let (saved, original) = match (self, &current) {
            (
                Self::Status {
                    original, value, ..
                },
                Current::Status(now),
            ) => (now.id == *value, now.id == *original),
            (Self::Priority { original, value }, Current::Priority(now)) => {
                let now = now.as_ref().map(|p| &p.id);
                (now == Some(value), now == original.as_ref())
            }
            (Self::Assignee { original, value }, Current::Assignees(now)) if now.len() <= 1 => {
                let now = now.first().map(|p| &p.id);
                (
                    now == value.as_ref().map(|p| &p.id),
                    now == original.as_ref(),
                )
            }
            // Labels that other people add or remove don't matter to whether these ones arrived.
            (Self::Labels { original, value }, Current::Labels(now)) => (
                value
                    .iter()
                    .all(|l| original.contains(l) || now.contains(l))
                    && original
                        .iter()
                        .all(|l| value.contains(l) || !now.contains(l)),
                now.len() == original.len() && now.iter().all(|l| original.contains(l)),
            ),
            _ => (false, false),
        };
        match current {
            current if saved => Ok(current),
            _ if original => Err(FieldProblem::Retry),
            Current::Assignees(people) if people.len() > 1 => {
                let find = |id: &String| people.iter().find(|person| person.id == *id).cloned();
                let both = match self {
                    Self::Assignee { original: Some(old), value: Some(new) }
                        if people.len() == 2 =>
                    {
                        find(old).zip(find(&new.id))
                    }
                    _ => None,
                };
                Err(match both {
                    Some((old, new)) => FieldProblem::OldAssigneeLeft { old, new },
                    None => FieldProblem::SeveralAssignees(people),
                })
            }
            current => Err(FieldProblem::Conflict(current)),
        }
    }
}

#[cfg(test)]
#[path = "fields_tests.rs"]
mod tests;
