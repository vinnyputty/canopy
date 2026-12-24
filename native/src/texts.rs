//! Comments and descriptions as a person writes them.

use crate::model::Provider;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Comment,
    Description,
}

/// What a person has typed and not sent yet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Kept {
    pub(crate) text: String,
    /// What the provider had when the person started. A comment starts from nothing.
    pub(crate) base: String,
    /// The comment was sent, or was about to be, and nobody knows whether it was added.
    pub(crate) sent: bool,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(feature = "pilot"), expect(dead_code))]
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
    /// As unknown as before, and why a check couldn't tell.
    Unchecked(&'static str),
    /// As unknown as before, because the account added another comment since.
    Another,
    /// Nothing was sent now. What the draft on the disk says was sent before is still unknown.
    Sent,
    /// The comment was added as it was before the last changes, with this text.
    Earlier(String),
}

impl TextProblem {
    pub(crate) fn of(provider: Provider, text: &str) -> Option<Self> {
        if text.contains('\0') {
            return Some(Self::Invalid);
        }
        (length(provider, text) > longest(provider)).then_some(Self::TooLong)
    }
    pub(crate) fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown | Self::Unchecked(_) | Self::Another | Self::Sent)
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
