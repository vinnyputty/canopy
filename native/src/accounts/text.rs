//! Reads and saves the description of an issue, and adds comments to it.

use super::{ANOTHER, Account, DENIED, DETAILS, EXPIRED, note, reader, request, unanswered};
use crate::{
    drafts::{Draft, Drafts, Mark, NOT_SAVED, OUTDATED, SENT, STUCK},
    live::Check,
    model::Issue,
    saved_trees::{Permit, Turn},
    texts::{Kind, TextProblem, is_same},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::SystemTime;

const UNSETTLED: &str = "It can take two minutes until the provider can say.";
const NOT_WAITING: &str = "Its draft has changed since. Close this, then open it again.";
const MOST_SEEN: usize = 1000;

/// The description as it can be edited, or `None` if it has formatting that Canopy can't keep.
pub(crate) type ReadDescription = fn(&Account, &Issue) -> Check<Option<String>>;
/// Saves a new description over the one the person saw, or only checks whether one arrived.
pub(crate) type SaveDescription =
    fn(&Account, &Issue, &str, &str, bool) -> Result<String, TextProblem>;
pub(crate) type SendComment =
    fn(&Account, &Drafts, &Permit, &Issue, &str) -> Settled<Result<(), TextProblem>>;
pub(crate) type CheckComment = fn(&Account, &Drafts, &Permit, &Issue) -> Settled<Check<Arrival>>;

/// What became of a comment. Then whether its draft on the disk is as it should be after that, if
/// anything was done with it.
pub(crate) type Settled<T> = (T, Option<Check<()>>);

/// What became of a comment after its answer was lost.
#[derive(Debug, PartialEq)]
pub(crate) enum Arrival {
    /// It was added with this text.
    Added(String),
    /// It may be sent again.
    NotAdded,
    /// It is still unknown, because the account added another comment since.
    Another,
}

/// Sends a comment with `post`, and settles its draft.
///
/// The draft says that the comment was sent before it is, and until its outcome is certain. A
/// comment that may have been sent already isn't sent again, whoever asks.
pub(crate) fn send_noted(
    drafts: &Drafts,
    (permit, issue): (&Permit, &Issue),
    text: &str,
    mark: &Mark,
    post: impl FnOnce() -> Result<(), TextProblem>,
) -> Settled<Result<(), TextProblem>> {
    let place = (permit.clone(), issue.clone());
    let (undone, note) = (place.clone(), (text.to_owned(), mark.clone()));
    let turn = Turn::next();
    let noted = drafts.in_time(
        move |drafts| drafts.begin(&place.0, &place.1, &note.0, &note.1, turn),
        // Nothing is sent anymore by then. A note that was there before isn't this one's to undo.
        move |drafts, noted| {
            if noted != Err(SENT) {
                let _ = drafts.not_sent(&undone.0, &undone.1, turn);
            }
        },
    );
    match noted.unwrap_or(Err(NOT_SAVED)) {
        Ok(()) => {}
        Err(SENT) => return (Err(TextProblem::Sent), Some(Err(SENT))),
        Err(reason) => return (Err(TextProblem::Held(reason)), Some(Err(reason))),
    }
    let outcome = post();
    let draft = match &outcome {
        Ok(()) => forget(drafts, permit, issue),
        // Only a check settles it.
        Err(problem) if problem.is_unknown() => Ok(()),
        Err(_) => take_back(drafts, permit, issue),
    };
    (outcome, Some(draft))
}

/// Looks with `find` for the comment that the draft says was sent, and settles the draft. After an
/// error it is as unknown as before.
pub(crate) fn check_noted(
    drafts: &Drafts,
    (permit, issue): (&Permit, &Issue),
    find: impl FnOnce(&str, &Mark) -> Check<Arrival>,
) -> Settled<Check<Arrival>> {
    let place = (permit.clone(), issue.clone());
    let saved = drafts.in_time(move |drafts| drafts.get(&place.0, &place.1, Kind::Comment), |_, _| ());
    let (text, mark) = match saved.unwrap_or(Err(STUCK)) {
        Ok(Some(Draft::Comment { text, sent: Some(mark) })) => (text, mark),
        Ok(_) => return (Err(NOT_WAITING), None),
        Err(reason) => return (Err(reason), None),
    };
    let found = find(&text, &mark);
    let draft = match &found {
        Ok(Arrival::Added(_)) => Some(forget(drafts, permit, issue)),
        Ok(Arrival::NotAdded) => Some(take_back(drafts, permit, issue)),
        Ok(Arrival::Another) | Err(_) => None,
    };
    (found, draft)
}

fn forget(drafts: &Drafts, permit: &Permit, issue: &Issue) -> Check<()> {
    let (place, turn) = ((permit.clone(), issue.clone()), Turn::next());
    drafts
        .in_time(move |drafts| drafts.remove(&place.0, &place.1, Kind::Comment, turn), |_, _| ())
        .unwrap_or_else(|| Err(drafts.left(permit, issue, Kind::Comment)))
}

fn take_back(drafts: &Drafts, permit: &Permit, issue: &Issue) -> Check<()> {
    let (place, turn) = ((permit.clone(), issue.clone()), Turn::next());
    drafts
        .in_time(move |drafts| drafts.not_sent(&place.0, &place.1, turn), |_, _| ())
        .unwrap_or(Err(OUTDATED))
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
            return Err(match check_only {
                true => TextProblem::Unchecked(DENIED),
                false => TextProblem::Denied,
            });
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
        let unchecked = |reason: Option<_>| {
            reason.map_or(TextProblem::Unknown, TextProblem::Unchecked)
        };
        let not_sent = |now| match self.paused(now) {
            reason if check_only => unchecked(reason),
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
            // Whether an earlier save arrived is still unknown.
            error if check_only => unchecked(self.paused(now).or(unanswered(error))),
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
    ) -> Settled<Result<(), TextProblem>> {
        let mut worker = super::Worker::new(reader, Default::default());
        self.send_comment_with(drafts, permit, issue, text, |message| worker.exchange(message))
    }

    fn send_comment_with(
        &self,
        drafts: &Drafts,
        permit: &Permit,
        issue: &Issue,
        text: &str,
        mut send: impl FnMut(&Value) -> Check<Value>,
    ) -> Settled<Result<(), TextProblem>> {
        let mark = match self.mark(issue, text, &mut send) {
            Ok(mark) => mark,
            Err(problem) => return (Err(problem), None),
        };
        send_noted(drafts, (permit, issue), text, &mark, || {
            let more = json!({"author": self.id, "value": text, "mark": mark});
            let message = self.message("comment", issue, more);
            match Added::parse(self.write(&message, false, &mut send)?) {
                Some(Added { added: Some(_) }) => Ok(()),
                _ => Err(TextProblem::Unknown),
            }
        })
    }

    /// Finds out what a later check has to know, if the comment may be sent at all.
    fn mark(
        &self,
        issue: &Issue,
        text: &str,
        send: impl FnOnce(&Value) -> Check<Value>,
    ) -> Result<Mark, TextProblem> {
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
        request(&self.limit, SystemTime::now, &message, send)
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
            })
    }

    pub(crate) fn check_comment(
        &self,
        drafts: &Drafts,
        permit: &Permit,
        issue: &Issue,
    ) -> Settled<Check<Arrival>> {
        self.check_comment_with(drafts, permit, issue, |message| reader()?.exchange(message))
    }

    fn check_comment_with(
        &self,
        drafts: &Drafts,
        permit: &Permit,
        issue: &Issue,
        send: impl FnOnce(&Value) -> Check<Value>,
    ) -> Settled<Check<Arrival>> {
        if !self.may_write(issue) {
            return (Err(DENIED), None);
        }
        check_noted(drafts, (permit, issue), |text, mark| {
            let more = json!({"author": self.id, "value": text, "mark": mark});
            let message = self.message("comment-check", issue, more);
            match request(&self.limit, SystemTime::now, &message, send) {
                Ok(data) => Ok(match Added::parse(data).ok_or(UNSETTLED)?.added {
                    Some(_) => Arrival::Added(text.into()),
                    None => Arrival::NotAdded,
                }),
                Err(ANOTHER) => Ok(Arrival::Another),
                Err(DETAILS) => Err(UNSETTLED),
                Err(reason) => Err(self.paused(SystemTime::now()).unwrap_or(reason)),
            }
        })
    }
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
