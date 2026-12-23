//! `--canopy-open`: the same commands, limits and refusals as Electron's `work-handoff.ts`.

use crate::accounts::Account;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    ffi::OsString,
    time::{Duration, Instant},
};

pub const SWITCH: &str = "--canopy-open";
pub const REFUSED: &str = "Canopy could not open the command. Use an existing connection, confirmed issue root or saved view and try again.";
pub const LIFETIME: Duration = Duration::from_secs(60);
const CAPACITY: usize = 16;
const LONGEST: usize = 2048;
/// How the path of the provider helper ends when Bazel starts the pilot.
const HELPER: &str = ".runfiles/_main/jira_pilot_/jira_pilot";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Refused;

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Issue {
        connection: String,
        provider: String,
        host: String,
        root: String,
        key: String,
    },
    View(String),
}

/// How the app was started.
#[derive(Debug, PartialEq)]
pub enum Start {
    /// The saved workspace, with the arguments a running copy would need.
    Workspace(Vec<String>),
    /// One tree for this session, described by the command line.
    Tree,
}

/// Reads the arguments after the program name. A Bazel launch puts the path of a provider helper
/// first.
pub fn start(arguments: Vec<OsString>) -> Start {
    let text = |argument: &OsString| argument.to_str().unwrap_or_default().to_owned();
    let mut rest = &arguments[..];
    // Finder used to add its own process number.
    if rest
        .first()
        .is_some_and(|first| text(first).starts_with("-psn_"))
    {
        rest = &rest[1..];
    }
    let command = rest.iter().any(|argument| {
        argument == SWITCH || argument.as_encoded_bytes().starts_with(b"--canopy-open=")
    });
    if !command {
        return if arguments.len() <= 1 {
            Start::Workspace(vec![])
        } else {
            Start::Tree
        };
    }
    if text(&rest[0]).ends_with(HELPER) {
        rest = &rest[1..];
    }
    Start::Workspace(
        if rest.len() > 2 || rest.iter().any(|a| a.len() > LONGEST) {
            vec!["--invalid-canopy-command".into()]
        } else {
            rest.iter().map(text).collect()
        },
    )
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

fn host(value: &str) -> bool {
    let labels: Vec<_> = value.split('.').collect();
    let Some((last, rest)) = labels.split_last() else {
        return false;
    };
    let edge = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    value.len() <= 253
        && !rest.is_empty()
        && rest.iter().all(|label| {
            let bytes = label.as_bytes();
            (1..=63).contains(&bytes.len())
                && edge(bytes[0])
                && edge(bytes[bytes.len() - 1])
                && bytes.iter().all(|b| edge(*b) || *b == b'-')
        })
        && (2..=63).contains(&last.len())
        && last.bytes().all(|b| b.is_ascii_lowercase())
}

fn number(value: &str) -> bool {
    (1..=16).contains(&value.len())
        && !value.starts_with('0')
        && value.bytes().all(|b| b.is_ascii_digit())
}

fn repository(value: &str) -> bool {
    let parts: Vec<_> = value.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|part| {
            (1..=100).contains(&part.len())
                && *part != "."
                && *part != ".."
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
}

fn jira_key(value: &str) -> bool {
    value.split_once('-').is_some_and(|(project, n)| {
        project.starts_with(|c: char| c.is_ascii_uppercase())
            && project
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            && number(n)
    })
}

fn issue(host_name: &str, provider: &str, root: &str, key: &str) -> bool {
    match provider {
        "github" => {
            let root_repository = match root.split_once('#') {
                Some((repository, n)) if number(n) => repository,
                Some(_) => return false,
                None => root,
            };
            host_name == "github.com"
                && repository(root_repository)
                && key
                    .split_once('#')
                    .is_some_and(|(found, n)| found == root_repository && number(n))
        }
        "jira" => jira_key(root) && jira_key(key),
        _ => false,
    }
}

fn payload(value: &str) -> Option<Target> {
    if value.len() > LONGEST {
        return None;
    }
    let (kind, rest) = value
        .strip_prefix("canopy://handoff/")?
        .split_once('?')
        .filter(|(kind, _)| ["issue", "view"].contains(kind))?;
    let query = match rest.split_once('#') {
        Some((query, "")) => query,
        Some(_) => return None,
        None => rest,
    };
    let fields: Vec<_> = form_urlencoded::parse(query.as_bytes()).collect();
    if fields.len() != if kind == "view" { 1 } else { 5 } {
        return None;
    }
    let field = |name: &str| {
        let (_, value) = fields.iter().find(|(found, _)| found == name)?;
        Some(value.to_string())
    };
    if kind == "view" {
        return field("view")
            .filter(|name| identifier(name))
            .map(Target::View);
    }
    let [connection, provider, host_name, root, key] =
        ["connection", "provider", "host", "root", "key"].map(field);
    let (connection, provider, host_name) = (connection?, provider?, host_name?);
    let (root, key) = (root?, key?);
    (connection.len() <= 128
        && connection.splitn(2, ':').all(identifier)
        && host(&host_name)
        && issue(&host_name, &provider, &root, &key))
    .then_some(Target::Issue {
        connection,
        provider,
        host: host_name,
        root,
        key,
    })
}

/// `None` when the launch asked for nothing in particular.
fn command(arguments: &[String]) -> Option<Result<Target, Refused>> {
    match arguments {
        [] => None,
        [switch, value] if switch == SWITCH => Some(payload(value).ok_or(Refused)),
        _ => Some(Err(Refused)),
    }
}

/// The ID Electron gives the same connection.
pub fn connection(account: &Account) -> String {
    let credentials = &account.credentials;
    let (prefix, name) = if credentials.provider == "github" {
        // Electron identifies the person by login, which native keeps as the label.
        let owner = credentials.scope().to_ascii_lowercase();
        ("github", format!("{}:{owner}", account.label))
    } else {
        let site = credentials.site.to_ascii_lowercase();
        ("token", format!("https://{site}:{}", account.id))
    };
    let hash: String = Sha256::digest(name.as_bytes())
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{prefix}:{hash}")
}

/// Commands waiting for the workspace, oldest first. The first may be the one being opened.
#[derive(Default)]
pub struct Queue {
    commands: VecDeque<(Target, Instant)>,
    opening: bool,
}

impl Queue {
    pub fn receive(&mut self, arguments: &[String], now: Instant) -> Result<(), Refused> {
        let Some(target) = command(arguments).transpose()? else {
            return Ok(());
        };
        if self.commands.iter().any(|(known, _)| *known == target) {
            return Ok(());
        }
        if self.commands.len() >= CAPACITY {
            return Err(Refused);
        }
        self.commands.push_back((target, now + LIFETIME));
        Ok(())
    }

    /// The next command to open, unless one is being opened.
    pub fn next(&mut self) -> Option<Target> {
        if self.opening {
            return None;
        }
        let (target, _) = self.commands.front()?;
        self.opening = true;
        Some(target.clone())
    }

    /// Lets the next command start.
    pub fn finish(&mut self) {
        if std::mem::take(&mut self.opening) {
            self.commands.pop_front();
        }
    }

    /// Keeps the command being opened for another try. It expires when it would have.
    pub fn postpone(&mut self) {
        self.opening = false;
    }

    pub fn opening(&self) -> bool {
        self.opening
    }

    /// Drops commands that are too old. Returns how many, and whether one was being opened.
    pub fn expire(&mut self, now: Instant) -> (usize, bool) {
        let before = self.commands.len();
        let opening = self.opening && self.commands.front().is_some_and(|(_, end)| *end <= now);
        if opening {
            self.opening = false;
        }
        self.commands.retain(|(_, end)| *end > now);
        (before - self.commands.len(), opening)
    }
}

#[cfg(test)]
#[path = "handoff_tests.rs"]
mod tests;
