//! Reads and saves the description of an issue, and adds comments to it.

use super::{Account, DENIED, DETAILS, EXPIRED, note, reader, request};
use crate::{
    drafts::{Draft, Drafts, Kind, Mark, SENT},
    limits::wait_message,
    live::Check,
    model::{Issue, Provider},
    saved_trees::{Permit, Turn},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::SystemTime;

const UNSETTLED: &str = "It can take a minute until the provider can say.";
const NOT_WAITING: &str = "No comment on this issue is waiting for a check.";
const MOST_SEEN: usize = 1000;

/// The description as it can be edited, or `None` if it has formatting that Canopy can't keep.
pub(crate) type ReadDescription = fn(&Account, &Issue) -> Check<Option<String>>;
/// Saves a new description over the one the person saw, or only checks whether one arrived.
pub(crate) type SaveDescription =
    fn(&Account, &Issue, &str, &str, bool) -> Result<String, TextProblem>;
pub(crate) type SendComment =
    fn(&Account, &Drafts, &Permit, &Issue, &str) -> Result<(), TextProblem>;
pub(crate) type CheckComment = fn(&Account, &Drafts, &Permit, &Issue) -> Check<Arrival>;

#[derive(Debug, PartialEq)]
pub(crate) enum TextProblem {
    /// There is no text, or it has characters that no provider takes.
    Invalid,
    TooLong,
    Denied,
    /// The description is another one now.
    Conflict(String),
    /// The description has formatting now that Canopy can't keep.
    Formatted,
    Unavailable,
    /// The provider said no for a reason of its own.
    Refused,
    /// Nothing was sent, and why.
    Held(&'static str),
    /// Nothing was saved. The same text may be sent again.
    Retry,
    Unknown,
}

/// What became of a comment after its answer was lost.
#[derive(Debug, PartialEq)]
pub(crate) enum Arrival {
    Added,
    /// It may be sent again.
    NotAdded,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Text {
    #[serde(deserialize_with = "Option::deserialize")]
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Added {
    #[serde(deserialize_with = "Option::deserialize")]
    added: Option<String>,
}

fn is_id(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()) && !id.starts_with('0')
}

impl Added {
    fn parse(data: Value) -> Option<Self> {
        serde_json::from_value(data)
            .ok()
            .filter(|Self { added }| added.as_deref().is_none_or(is_id))
    }
}

/// How many characters a provider takes in a comment or description, as it counts them.
pub(crate) fn longest(provider: Provider) -> usize {
    match provider {
        Provider::Github => 65_536,
        Provider::Jira => 32_767,
    }
}

pub(crate) fn length(provider: Provider, text: &str) -> usize {
    match provider {
        Provider::Github => text.chars().count(),
        Provider::Jira => text.encode_utf16().count(),
    }
}

/// Whether two texts differ at most in how lines end and in blank space at the very end.
pub(crate) fn is_same(a: &str, b: &str) -> bool {
    let plain = |text: &str| {
        let text = text.replace("\r\n", "\n");
        text.trim_end_matches([' ', '\t', '\r', '\n']).to_owned()
    };
    plain(a) == plain(b)
}

impl TextProblem {
    fn of(provider: Provider, text: &str) -> Option<Self> {
        if text.contains('\0') {
            return Some(Self::Invalid);
        }
        (length(provider, text) > longest(provider)).then_some(Self::TooLong)
    }
}

impl Account {
    fn may_write(&self, issue: &Issue) -> bool {
        self.may_edit(issue) && self.reaches(issue)
    }

    fn message(&self, action: &str, issue: &Issue, more: Value) -> Value {
        let mut message = json!({
            "action": action,
            "account": self.credentials,
            "key": issue.key,
            "id": issue.identity.native_id,
        });
        if let (Some(message), Value::Object(more)) = (message.as_object_mut(), more) {
            message.extend(more);
        }
        message
    }

    /// Why nothing can be sent now, if the provider asked for a pause.
    fn paused(&self, now: SystemTime) -> Option<&'static str> {
        let until = self.limit.until(now)?;
        Some(wait_message(self.provider_name(), now, until))
    }

    pub(crate) fn read_description(&self, issue: &Issue) -> Check<Option<String>> {
        self.read_description_with(issue, |message| reader()?.exchange(message))
    }

    fn read_description_with(
        &self,
        issue: &Issue,
        send: impl FnOnce(&Value) -> Check<Value>,
    ) -> Check<Option<String>> {
        if !self.may_write(issue) {
            return Err(DENIED);
        }
        let message = self.message("description", issue, json!({}));
        let data = request(&self.limit, SystemTime::now, &message, send)?;
        serde_json::from_value(data)
            .map(|Text { text }| text)
            .map_err(|_| "Invalid provider response")
    }

    pub(crate) fn save_description(
        &self,
        issue: &Issue,
        original: &str,
        value: &str,
        check_only: bool,
    ) -> Result<String, TextProblem> {
        self.save_description_with(issue, original, value, check_only, |message| {
            reader()?.exchange(message)
        })
    }

    /// Saves a description unless the issue has another one by now. It is sent once at most.
    fn save_description_with(
        &self,
        issue: &Issue,
        original: &str,
        value: &str,
        check_only: bool,
        send: impl FnOnce(&Value) -> Check<Value>,
    ) -> Result<String, TextProblem> {
        if !self.may_write(issue) {
            return Err(TextProblem::Denied);
        }
        if let Some(problem) = TextProblem::of(issue.identity.project.connection.provider, value) {
            return Err(problem);
        }
        let more = json!({"original": original, "value": value, "checkOnly": check_only});
        let message = self.message("save-description", issue, more);
        let data = self.write(&message, check_only, send)?;
        let now = match serde_json::from_value(data) {
            Ok(Text { text: Some(now) }) => now,
            Ok(Text { text: None }) => return Err(TextProblem::Formatted),
            Err(_) => return Err(TextProblem::Unknown),
        };
        if is_same(&now, value) {
            Ok(now)
        } else if is_same(&now, original) {
            Err(TextProblem::Retry)
        } else {
            Err(TextProblem::Conflict(now))
        }
    }

    /// Sends what may change something. Only `Unknown` leaves open whether it did.
    fn write(
        &self,
        message: &Value,
        check_only: bool,
        send: impl FnOnce(&Value) -> Check<Value>,
    ) -> Result<Value, TextProblem> {
        let not_sent = |now| match self.paused(now) {
            _ if check_only => TextProblem::Unknown,
            Some(reason) => TextProblem::Held(reason),
            None => TextProblem::Retry,
        };
        let sent = SystemTime::now();
        if self.limit.until(sent).is_some() {
            return Err(not_sent(sent));
        }
        let mut reply = send(message).map_err(|_| TextProblem::Unknown)?;
        let now = SystemTime::now();
        note(&self.limit, sent, now, &reply);
        if reply["ok"] == true {
            return Ok(reply["data"].take());
        }
        Err(match reply["error"].as_str() {
            Some("expired" | "denied") => TextProblem::Denied,
            Some("invalid") => TextProblem::Invalid,
            Some("unavailable") => TextProblem::Unavailable,
            Some("refused") => TextProblem::Refused,
            // The reader says `unknown` once something was sent.
            Some("limited" | "offline") => not_sent(now),
            _ => TextProblem::Unknown,
        })
    }

    pub(crate) fn send_comment(
        &self,
        drafts: &Drafts,
        permit: &Permit,
        issue: &Issue,
        text: &str,
    ) -> Result<(), TextProblem> {
        let mut worker = super::Worker::new(reader);
        self.send_comment_with(drafts, permit, issue, text, |message| worker.exchange(message))
    }

    /// Adds a comment and removes its draft.
    ///
    /// The draft says that the comment was sent before it is, and until its outcome is certain. A
    /// comment that may have been sent already isn't sent again, whoever asks.
    fn send_comment_with(
        &self,
        drafts: &Drafts,
        permit: &Permit,
        issue: &Issue,
        text: &str,
        mut send: impl FnMut(&Value) -> Check<Value>,
    ) -> Result<(), TextProblem> {
        if !self.may_write(issue) {
            return Err(TextProblem::Denied);
        }
        if text.trim().is_empty() {
            return Err(TextProblem::Invalid);
        }
        if let Some(problem) = TextProblem::of(issue.identity.project.connection.provider, text) {
            return Err(problem);
        }
        let message = self.message("comment-mark", issue, json!({"author": self.id}));
        let mark = request(&self.limit, SystemTime::now, &message, &mut send)
            .and_then(|data| {
                serde_json::from_value(data)
                    .ok()
                    .filter(|Mark { time, seen }| {
                        *time > 0 && seen.len() <= MOST_SEEN && seen.iter().all(|id| is_id(id))
                    })
                    .ok_or("Invalid provider response")
            })
            .map_err(|reason| match reason {
                DENIED | EXPIRED => TextProblem::Denied,
                reason => TextProblem::Held(self.paused(SystemTime::now()).unwrap_or(reason)),
            })?;
        drafts
            .begin(permit, issue, text, &mark)
            .map_err(|reason| match reason {
                SENT => TextProblem::Unknown,
                reason => TextProblem::Held(reason),
            })?;
        let more = json!({"author": self.id, "value": text, "mark": mark});
        let message = self.message("comment", issue, more);
        let outcome = self.write(&message, false, &mut send).and_then(|data| {
            match Added::parse(data) {
                Some(Added { added: Some(_) }) => Ok(()),
                _ => Err(TextProblem::Unknown),
            }
        });
        // If the draft can't be changed, it still says that the comment was sent, and a check
        // settles it.
        match &outcome {
            Ok(()) => {
                let _ = drafts.remove(permit, issue, Kind::Comment, Turn::next());
            }
            Err(TextProblem::Unknown) => {}
            Err(_) => {
                let _ = drafts.not_sent(permit, issue);
            }
        }
        outcome
    }

    pub(crate) fn check_comment(
        &self,
        drafts: &Drafts,
        permit: &Permit,
        issue: &Issue,
    ) -> Check<Arrival> {
        self.check_comment_with(drafts, permit, issue, |message| reader()?.exchange(message))
    }

    /// Looks for a comment that was sent, and settles its draft. After an error it is as unknown as
    /// before.
    fn check_comment_with(
        &self,
        drafts: &Drafts,
        permit: &Permit,
        issue: &Issue,
        send: impl FnOnce(&Value) -> Check<Value>,
    ) -> Check<Arrival> {
        if !self.may_write(issue) {
            return Err(DENIED);
        }
        let Some(Draft::Comment {
            text,
            sent: Some(mark),
        }) = drafts.get(permit, issue, Kind::Comment)?
        else {
            return Err(NOT_WAITING);
        };
        let more = json!({"author": self.id, "value": text, "mark": mark});
        let message = self.message("comment-check", issue, more);
        let data = request(&self.limit, SystemTime::now, &message, send).map_err(|reason| {
            match reason {
                DETAILS => UNSETTLED,
                reason => self.paused(SystemTime::now()).unwrap_or(reason),
            }
        })?;
        match Added::parse(data).ok_or(UNSETTLED)?.added {
            Some(_) => {
                let _ = drafts.remove(permit, issue, Kind::Comment, Turn::next());
                Ok(Arrival::Added)
            }
            None => drafts.not_sent(permit, issue).map(|()| Arrival::NotAdded),
        }
    }
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
