//! Lists the choices for one field of one issue, and saves one of them.

use super::{Account, DENIED, UNAVAILABLE, note, reader, request, unanswered};
use crate::{
    fields::{Change, Choice, Choices, Current, FieldProblem, Priority, Status, Transition},
    live::Check,
    model::{Facet, Issue, Provider},
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{collections::BTreeSet, time::SystemTime};

const MAX_CHOICES: usize = 1000;
const MAX_LABELS: usize = 100;

pub(crate) type ListChoices = fn(&Account, &Issue, Facet, &str, u32) -> Check<Choices>;
/// Sends a change to the provider, or only checks whether one arrived.
pub(crate) type SaveField = fn(&Account, &Issue, &Change, bool) -> Result<Current, FieldProblem>;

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

impl Change {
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
            return Err(match check_only {
                true => FieldProblem::Unchecked(DENIED),
                false => FieldProblem::Denied,
            });
        }
        let provider = issue.identity.project.connection.provider;
        if !change.makes_sense(provider) {
            return Err(FieldProblem::Invalid);
        }
        let unchecked = |reason: Option<_>| {
            reason.map_or(FieldProblem::Unknown, FieldProblem::Unchecked)
        };
        let not_sent = |now| match self.paused(now) {
            reason if check_only => unchecked(reason),
            Some(reason) => FieldProblem::Held(reason),
            None => FieldProblem::Retry,
        };
        let sent = SystemTime::now();
        if self.limit.until(sent).is_some() {
            return Err(not_sent(sent));
        }
        let mut reply = send(&change.message(self, issue, check_only))
            .map_err(|_| FieldProblem::Unknown)?;
        let now = SystemTime::now();
        note(&self.limit, sent, now, &reply);
        if reply["ok"] != true {
            return Err(match reply["error"].as_str() {
                // Whether an earlier save arrived is still unknown.
                error if check_only => unchecked(self.paused(now).or(unanswered(error))),
                Some("expired" | "denied") => FieldProblem::Denied,
                Some("invalid") => FieldProblem::Invalid,
                Some("unavailable") => FieldProblem::Unavailable,
                Some("needs-fields") => FieldProblem::NeedsFields,
                Some("refused") => FieldProblem::Refused,
                // The reader says `unknown` once something was sent.
                Some("limited" | "offline") => not_sent(now),
                _ => FieldProblem::Unknown,
            });
        }
        let current = reply
            .get_mut("data")
            .and_then(|data| data.get_mut("current"))
            .and_then(|current| Current::parse(provider, change.field(), current))
            .ok_or(FieldProblem::Unknown)?;
        change.confirm(current)
    }
}

#[cfg(test)]
#[path = "fields_tests.rs"]
mod tests;
