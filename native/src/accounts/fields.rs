//! Lists the choices for one field of one issue, and saves one of them.

use super::{Account, DENIED, UNAVAILABLE, note, reader, request};
use crate::{
    live::Check,
    model::{Facet, Issue, Person, Provider},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{collections::BTreeSet, time::SystemTime};

const MAX_CHOICES: usize = 1000;
const MAX_LABELS: usize = 100;

pub(crate) type ListChoices = fn(&Account, &Issue, Facet, &str, u32) -> Check<Choices>;
/// Sends a change to the provider, or only checks whether one arrived.
pub(crate) type SaveField = fn(&Account, &Issue, &Change, bool) -> Result<Current, FieldProblem>;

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
pub(crate) enum FieldProblem {
    Invalid,
    Denied,
    /// The issue has something else now, perhaps only some of the new labels.
    Conflict(Current),
    /// Only GitHub allows that. Saving one would drop the others.
    SeveralAssignees(Vec<Person>),
    /// The provider doesn't offer this value, or not for this issue.
    Unavailable,
    NeedsFields,
    /// The provider said no for a reason of its own, such as a rule in a Jira workflow.
    Refused,
    /// The issue is as it was. The same change may be sent again.
    Retry,
    Unknown,
}

fn is_text(value: &str) -> bool {
    !value.trim().is_empty() && !value.contains(char::is_control) && value.chars().count() <= 255
}

fn are_labels(labels: &[String]) -> bool {
    labels.len() <= MAX_LABELS
        && labels.iter().all(|label| is_text(label))
        && labels.iter().collect::<BTreeSet<_>>().len() == labels.len()
}

fn typed<T: DeserializeOwned>(value: &mut Value) -> Option<T> {
    serde_json::from_value(value.take()).ok()
}

impl Current {
    fn parse(provider: Provider, field: Facet, value: &mut Value) -> Option<Self> {
        let current = match field {
            Facet::Status => Self::Status(typed(value)?),
            Facet::Priority => Self::Priority(typed(value)?),
            Facet::Assignee => Self::Assignees(typed(value)?),
            Facet::Label => Self::Labels(typed(value)?),
        };
        let makes_sense = match &current {
            Self::Status(Status { id, name, done }) => {
                is_text(id) && is_text(name) && offers(provider, id, *done)
            }
            Self::Priority(None) => true,
            Self::Priority(Some(Priority { id, name })) => is_text(id) && is_text(name),
            Self::Assignees(people) => {
                (provider == Provider::Github || people.len() <= 1)
                    && people.iter().all(|p| is_text(&p.id) && is_text(&p.name))
            }
            Self::Labels(labels) => are_labels(labels),
        };
        makes_sense.then_some(current)
    }
}

/// GitHub has two states, and Jira any number.
fn offers(provider: Provider, status: &str, done: bool) -> bool {
    provider == Provider::Jira || status == if done { "closed" } else { "open" }
}

impl Choice {
    fn makes_sense(&self, provider: Provider, field: Facet) -> bool {
        is_text(&self.id)
            && is_text(&self.name)
            && match (field, self.done) {
                (Facet::Status, Some(done)) => offers(provider, &self.id, done),
                (Facet::Status, None) => false,
                (_, done) => done.is_none(),
            }
            && match &self.transition {
                Some(Transition { id, name, .. }) => {
                    field == Facet::Status
                        && provider == Provider::Jira
                        && is_text(id)
                        && is_text(name)
                }
                None => field != Facet::Status || provider == Provider::Github,
            }
    }
}

impl Choices {
    fn parse(provider: Provider, field: Facet, start: u32, mut data: Value) -> Option<Self> {
        let next = match data.get("next") {
            None => None,
            Some(next) => Some(u32::try_from(next.as_u64()?).ok().filter(|n| *n > start)?),
        };
        let choices: Vec<Choice> = typed(data.get_mut("choices")?)?;
        (choices.len() <= MAX_CHOICES && choices.iter().all(|c| c.makes_sense(provider, field)))
            .then_some(())?;
        Some(Self {
            current: Current::parse(provider, field, data.get_mut("current")?)?,
            choices,
            next,
        })
    }
}

/// How the value an issue has compares with a change.
enum Outcome {
    Saved,
    Original,
    Other,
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

    fn makes_sense(&self, provider: Provider) -> bool {
        match self {
            Self::Status {
                original,
                value,
                transition,
            } => {
                is_text(original)
                    && is_text(value)
                    && match (provider, transition) {
                        (Provider::Github, None) => true,
                        (Provider::Jira, Some(id)) => is_text(id),
                        _ => false,
                    }
            }
            Self::Priority { original, value } => {
                provider == Provider::Jira
                    && original.as_deref().is_none_or(is_text)
                    && is_text(value)
            }
            Self::Assignee { original, value } => {
                original.as_deref().is_none_or(is_text)
                    && value
                        .as_ref()
                        .is_none_or(|p| is_text(&p.id) && is_text(&p.name))
            }
            Self::Labels { original, value } => are_labels(original) && are_labels(value),
        }
    }

    fn outcome(&self, current: &Current) -> Outcome {
        let (saved, original) = match (self, current) {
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
        match (saved, original) {
            (true, _) => Outcome::Saved,
            (_, true) => Outcome::Original,
            _ => Outcome::Other,
        }
    }

    fn message(&self, account: &Account, issue: &Issue, check_only: bool) -> Value {
        let mut message = json!({
            "action": "save",
            "account": account.credentials,
            "key": issue.key,
            "id": issue.identity.native_id,
            "field": self.field(),
            "checkOnly": check_only,
        });
        let (original, value) = match self {
            Self::Status {
                original,
                value,
                transition,
            } => {
                if let Some(transition) = transition {
                    message["transition"] = json!(transition);
                }
                (json!(original), json!(value))
            }
            Self::Priority { original, value } => (json!(original), json!(value)),
            Self::Assignee { original, value } => {
                if let Some(person) = value.as_ref().filter(|_| !account.is_jira()) {
                    message["login"] = json!(person.name);
                }
                (json!(original), json!(value.as_ref().map(|p| &p.id)))
            }
            Self::Labels { original, value } => (json!(original), json!(value)),
        };
        message["original"] = original;
        message["value"] = value;
        message
    }
}

impl Account {
    fn is_jira(&self) -> bool {
        self.credentials.provider == "jira"
    }

    /// Reads what an issue has now, and what it could have instead.
    ///
    /// People and labels are searched by the provider and come in parts, so only they use `query`
    /// and `start`. Every status and priority is listed at once.
    pub(crate) fn list_choices(
        &self,
        issue: &Issue,
        field: Facet,
        query: &str,
        start: u32,
    ) -> Check<Choices> {
        self.list_choices_with(issue, field, query, start, |message| {
            reader()?.exchange(message)
        })
    }

    fn list_choices_with(
        &self,
        issue: &Issue,
        field: Facet,
        query: &str,
        start: u32,
        send: impl FnOnce(&Value) -> Check<Value>,
    ) -> Check<Choices> {
        if !self.may_edit(issue) || !self.reaches(issue) {
            return Err(DENIED);
        }
        let provider = issue.identity.project.connection.provider;
        if field == Facet::Priority && provider == Provider::Github {
            return Err(UNAVAILABLE);
        }
        let (query, start) = match field {
            Facet::Status | Facet::Priority => ("", 0),
            Facet::Assignee | Facet::Label => (query, start),
        };
        if query.contains(char::is_control) || query.chars().count() > 255 {
            return Err("Search for something shorter.");
        }
        let data = request(
            &self.limit,
            SystemTime::now,
            &json!({
                "action": "choices",
                "account": self.credentials,
                "key": issue.key,
                "id": issue.identity.native_id,
                "field": field,
                "query": query,
                "start": start,
            }),
            send,
        )?;
        Choices::parse(provider, field, start, data).ok_or("Invalid provider response")
    }

    /// Saves a change unless the issue has something else by now. It is sent once at most.
    pub(crate) fn save_field(
        &self,
        issue: &Issue,
        change: &Change,
        check_only: bool,
    ) -> Result<Current, FieldProblem> {
        self.save_field_with(issue, change, check_only, |message| {
            reader()?.exchange(message)
        })
    }

    fn save_field_with(
        &self,
        issue: &Issue,
        change: &Change,
        check_only: bool,
        send: impl FnOnce(&Value) -> Check<Value>,
    ) -> Result<Current, FieldProblem> {
        if !self.may_edit(issue) || !self.reaches(issue) {
            return Err(FieldProblem::Denied);
        }
        let provider = issue.identity.project.connection.provider;
        if !change.makes_sense(provider) {
            return Err(FieldProblem::Invalid);
        }
        let not_sent = if check_only {
            FieldProblem::Unknown
        } else {
            FieldProblem::Retry
        };
        let sent = SystemTime::now();
        if self.limit.until(sent).is_some() {
            return Err(not_sent);
        }
        let mut reply = send(&change.message(self, issue, check_only))
            .map_err(|_| FieldProblem::Unknown)?;
        note(&self.limit, sent, SystemTime::now(), &reply);
        if reply["ok"] != true {
            return Err(match reply["error"].as_str() {
                Some("expired" | "denied") => FieldProblem::Denied,
                Some("invalid") => FieldProblem::Invalid,
                Some("unavailable") => FieldProblem::Unavailable,
                Some("needs-fields") => FieldProblem::NeedsFields,
                Some("refused") => FieldProblem::Refused,
                // The reader says `unknown` once something was sent.
                Some("limited" | "offline") => not_sent,
                _ => FieldProblem::Unknown,
            });
        }
        let current = reply
            .get_mut("data")
            .and_then(|data| data.get_mut("current"))
            .and_then(|current| Current::parse(provider, change.field(), current))
            .ok_or(FieldProblem::Unknown)?;
        match (change.outcome(&current), current) {
            (Outcome::Saved, current) => Ok(current),
            (Outcome::Original, _) => Err(FieldProblem::Retry),
            (Outcome::Other, Current::Assignees(people)) if people.len() > 1 => {
                Err(FieldProblem::SeveralAssignees(people))
            }
            (Outcome::Other, current) => Err(FieldProblem::Conflict(current)),
        }
    }
}

#[cfg(test)]
#[path = "fields_tests.rs"]
mod tests;
