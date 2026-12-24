//! Comments and descriptions of the offline sample, in memory.

use super::*;
#[cfg(test)]
use super::super::edit::Fault;
use super::super::edit::Store;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(in super::super) struct Texts {
    pub(super) descriptions: BTreeMap<Identity, String>,
    comments: BTreeMap<Identity, Vec<String>>,
    drafts: BTreeMap<(Identity, Kind), Kept>,
    /// The issues, of a saved account too, whose new description may or may not have arrived.
    pub(super) unsettled: BTreeSet<Identity>,
}

impl Texts {
    pub(super) fn draft(&self, issue: &Issue, kind: Kind) -> Option<Kept> {
        self.drafts.get(&(issue.identity.clone(), kind)).cloned()
    }
    pub(super) fn keep(&mut self, issue: &Issue, kind: Kind, draft: Option<Kept>) {
        let key = (issue.identity.clone(), kind);
        match draft {
            Some(draft) => self.drafts.insert(key, draft),
            None => self.drafts.remove(&key),
        };
    }
}

impl Store {
    #[cfg(not(feature = "pilot"))]
    pub(super) fn has_draft(&self, issue: &Issue, kind: Kind) -> bool {
        self.texts.draft(issue, kind).is_some()
    }

    fn body(&self, issue: &Issue) -> String {
        let saved = self.texts.descriptions.get(&issue.identity).cloned();
        saved.unwrap_or_else(|| match &issue.body {
            Description::Text(text) | Description::Rich(text) => text.clone(),
            _ => String::new(),
        })
    }

    pub(super) fn description(&self, issue: &Issue) -> Result<Option<String>, &'static str> {
        #[cfg(test)]
        match self.fault {
            Fault::Unlisted => return Err("Provider unavailable. Check your network and retry."),
            Fault::Formatted => return Ok(None),
            _ => {}
        }
        Ok(Some(self.body(issue)))
    }

    pub(super) fn save_description(
        &mut self,
        issue: &Issue,
        original: &str,
        value: &str,
        check_only: bool,
    ) -> Result<Option<String>, TextProblem> {
        self.may_send(check_only)?;
        #[cfg(test)]
        if matches!(self.fault, Fault::Formatted) {
            return Err(TextProblem::Formatted);
        }
        let now = self.body(issue);
        if is_same(&now, value) {
            return Ok(Some(now));
        }
        if !is_same(&now, original) {
            return Err(TextProblem::Conflict(now));
        }
        if check_only {
            return Err(TextProblem::Retry);
        }
        if self.arrives() {
            #[cfg(test)]
            let value = match self.fault {
                Fault::Concurrent => "Another change",
                _ => value,
            };
            self.texts.descriptions.insert(issue.identity.clone(), value.into());
        }
        #[cfg(test)]
        if matches!(self.fault, Fault::Unreadable) {
            return Err(TextProblem::Unknown);
        }
        let now = self.body(issue);
        if is_same(&now, value) {
            Ok(Some(now))
        } else if is_same(&now, original) {
            Err(TextProblem::Retry)
        } else {
            Err(TextProblem::Conflict(now))
        }
    }

    pub(super) fn send_comment(
        &mut self,
        issue: &Issue,
        text: &str,
        check_only: bool,
    ) -> Result<Option<String>, TextProblem> {
        self.may_send(check_only)?;
        let added = self.texts.comments.get(&issue.identity);
        if check_only {
            let found = added.is_some_and(|comments| comments.iter().any(|c| c == text));
            return if found { Ok(None) } else { Err(TextProblem::Retry) };
        }
        let arrives = self.arrives();
        if arrives {
            let comments = self.texts.comments.entry(issue.identity.clone()).or_default();
            comments.push(text.into());
        }
        #[cfg(test)]
        if !arrives || matches!(self.fault, Fault::Unreadable) {
            return Err(TextProblem::Unknown);
        }
        Ok(None)
    }

    fn may_send(&self, check_only: bool) -> Result<(), TextProblem> {
        if !self.enabled {
            return Err(TextProblem::Denied);
        }
        #[cfg(test)]
        match self.fault {
            Fault::Denied if !check_only => return Err(TextProblem::Denied),
            Fault::Unreadable if check_only => return Err(TextProblem::Unknown),
            _ => {}
        }
        let _ = check_only;
        Ok(())
    }

    /// Whether what is sent now reaches the sample's provider.
    fn arrives(&mut self) -> bool {
        #[cfg(test)]
        {
            self.writes += 1;
            return !matches!(self.fault, Fault::TimeoutBefore);
        }
        #[cfg(not(test))]
        true
    }

    /// Puts every new text into a tree that was read again.
    pub(in super::super) fn apply_texts(&self, page: Page) -> Page {
        let page = self.texts.descriptions.iter().fold(page, |page, (identity, text)| {
            let changed = page.with_issue(identity, |issue| {
                issue.body = match &issue.body {
                    Description::Rich(_) => Description::Rich(text.clone()),
                    _ => Description::Text(text.clone()),
                }
            });
            changed.unwrap_or(page)
        });
        self.texts.comments.iter().fold(page, |page, (identity, comments)| {
            let name = match identity.project.connection.provider {
                Provider::Github => "@sample-user",
                Provider::Jira => "Sample User",
            };
            let changed = page.with_issue(identity, |issue| {
                issue.comments.extend(comments.iter().map(|text| format!("{name}: {text}")))
            });
            changed.unwrap_or(page)
        })
    }
}
