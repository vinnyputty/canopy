//! Finds commands and issues by what a person types.
//!
//! Case and accents don't matter, and words can come in any order. The order of the results is:
//! exact keys and names, keys that begin with the text, names that begin with it, results where
//! every word begins a word, and then the rest. Among equals, commands keep their places in the
//! list and come before issues, which go by key.

use super::{Contents, Entry};
use crate::model::{Id, Page, folded, natural};

/// The most results shown at once.
pub(super) const MOST: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Found {
    Entry(usize),
    Issue { tree: usize, id: Id },
}

/// Everything there is to find, without case and accents.
pub(super) struct Index {
    entries: Vec<Words>,
    issues: Vec<(usize, Id, Words)>,
}

struct Words {
    /// The key, the name and whatever else can be typed to find it.
    text: String,
    /// Where the key ends, and where the name does.
    key: usize,
    name: usize,
}

impl Words {
    fn of(parts: [&str; 3]) -> Self {
        let mut text = folded(parts[0]);
        let key = text.len();
        text.push(' ');
        text.push_str(&folded(parts[1]));
        let name = text.len();
        if !parts[2].is_empty() {
            text.push(' ');
            text.push_str(&folded(parts[2]));
        }
        Self { text, key, name }
    }
    fn key(&self) -> &str {
        &self.text[..self.key]
    }
    fn name(&self) -> &str {
        &self.text[self.key + 1..self.name]
    }
    /// The number of a key such as `team-12` or `owner/repo#12`.
    fn number(&self) -> &str {
        let key = self.key();
        key.rfind(['-', '#']).map_or("", |at| &key[at + 1..])
    }
}

struct Query {
    whole: String,
    words: Vec<String>,
}

impl Query {
    fn new(text: &str) -> Self {
        let words: Vec<_> = folded(text).split_whitespace().map(str::to_owned).collect();
        Self {
            whole: words.join(" "),
            words,
        }
    }

    /// How well `words` fit, from 0 for the best, or nothing if a word is missing.
    fn rank(&self, words: &Words) -> Option<u8> {
        let (key, whole) = (words.key(), self.whole.as_str());
        let mut starts = true;
        for word in &self.words {
            starts &= begins_word(&words.text, word)?;
        }
        Some(if key == whole || words.name() == whole || words.number() == whole {
            0
        } else if key.starts_with(whole) || words.number().starts_with(whole) {
            1
        } else if words.name().starts_with(whole) {
            2
        } else if starts {
            3
        } else {
            4
        })
    }
}

/// Whether `word` begins a word of `text`, or nothing if it isn't there at all.
fn begins_word(text: &str, word: &str) -> Option<bool> {
    let mut found = None;
    for (at, _) in text.match_indices(word) {
        if !text[..at].ends_with(char::is_alphanumeric) {
            return Some(true);
        }
        found = Some(false);
    }
    found
}

/// What to show before anything is typed, and how much there is in all.
pub(super) fn start(contents: &Contents) -> (Vec<Found>, usize) {
    let entries = &contents.entries;
    let mut all: Vec<_> = (0..entries.len()).filter(|ix| !entries[*ix].quiet).collect();
    all.sort_by_key(|ix| entries[*ix].group);
    let total = all.len();
    (all.into_iter().take(MOST).map(Found::Entry).collect(), total)
}

impl Index {
    pub(super) fn new(contents: &Contents) -> Self {
        let entry = |entry: &Entry| {
            let more = format!("{} {}", entry.about, entry.group.name());
            Words::of([&entry.key, &entry.name, &more])
        };
        let issues = |(tree, page): (usize, &Page)| {
            page.headings()
                .map(|(id, key, title)| (tree, id, Words::of([key, title, ""])))
                .collect::<Vec<_>>()
        };
        Self {
            entries: contents.entries.iter().map(entry).collect(),
            issues: contents.trees.iter().enumerate().flat_map(issues).collect(),
        }
    }

    /// The best results for `text`, which has at least one word, and how many there are in all.
    pub(super) fn find(&self, text: &str, contents: &Contents) -> (Vec<Found>, usize) {
        let query = Query::new(text);
        let mut found = vec![];
        for (ix, words) in self.entries.iter().enumerate() {
            found.extend(query.rank(words).map(|rank| (rank, false, ix)));
        }
        for (ix, (_, _, words)) in self.issues.iter().enumerate() {
            found.extend(query.rank(words).map(|rank| (rank, true, ix)));
        }
        let order = |a: &(u8, bool, usize), b: &(u8, bool, usize)| {
            (a.0, a.1).cmp(&(b.0, b.1)).then_with(|| {
                let keys = match a.1 {
                    true => natural(self.issues[a.2].2.key(), self.issues[b.2].2.key()),
                    false => contents.entries[a.2].group.cmp(&contents.entries[b.2].group),
                };
                keys.then(a.2.cmp(&b.2))
            })
        };
        let total = found.len();
        if total > MOST {
            found.select_nth_unstable_by(MOST, order);
            found.truncate(MOST);
        }
        found.sort_by(order);
        let found = found.into_iter().map(|(_, issue, ix)| match issue {
            true => {
                let (tree, id, _) = self.issues[ix];
                Found::Issue { tree, id }
            }
            false => Found::Entry(ix),
        });
        (found.collect(), total)
    }
}

#[cfg(all(test, feature = "pilot"))]
#[path = "search_tests.rs"]
mod tests;
