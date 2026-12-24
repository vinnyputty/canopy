//! Reads a workspace that Electron saved. Nothing in its folder is ever written.

use crate::{live::Check, model::Arrangement};
use serde::Deserialize;
use serde_json::Value;
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{ErrorKind, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const WORKSPACE: &str = "workspace.json";
const SIGN_INS: &str = "credentials.json";
/// Electron saves up to four million characters, of up to three bytes each.
const LARGEST: u64 = 12_000_000;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Root {
    pub connection: String,
    pub root: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub expanded: Vec<String>,
    pub rows: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tab {
    pub connection: String,
    pub root: String,
    pub arrangement: Arrangement,
    pub place: Option<Place>,
    pub selected: Option<String>,
    /// The issue whose part of the tree was the only one shown.
    pub focus: Option<String>,
    /// Whether linked issues were unfolded.
    pub links: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub name: String,
    pub roots: Vec<Root>,
    /// Accounts the view covers as a whole.
    pub connections: Vec<String>,
    pub arrangement: Arrangement,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Look {
    pub theme: String,
    pub palette: String,
    pub text_size: String,
    pub spacing: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unreadable {
    pub views: bool,
    pub layouts: usize,
}

/// What `native-import.ts` finds in the file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub backup: bool,
    /// Only a backup describes its accounts.
    pub connections: Vec<Connection>,
    pub tabs: Vec<Tab>,
    pub active: Option<usize>,
    pub closed: Vec<Tab>,
    pub pinned: Vec<Root>,
    pub recent: Vec<Root>,
    pub views: Vec<View>,
    pub look: Look,
    pub defaults: Vec<String>,
    pub arranged: Vec<Root>,
    pub layout: bool,
    pub shortcuts: bool,
    pub inbox: bool,
    pub template: bool,
    pub transitions: bool,
    pub titles: bool,
    pub unreadable: Unreadable,
}

/// Why a file can't be used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    Missing,
    Private,
    NotAFile,
    Unreadable,
    Large,
    Changed,
    Damaged,
    Newer,
    NoReader,
}

impl Problem {
    pub fn explain(self, path: &Path) -> String {
        let shown = path.display();
        let why = match self {
            Self::Missing => format!("{shown} isn't there any more. Choose another file."),
            Self::Private => format!(
                "Canopy doesn't open {shown}, because Canopy Electron keeps sign-ins and other private data there. Choose workspace.json, or a backup that you exported from Canopy Electron."
            ),
            Self::NotAFile => format!(
                "{shown} isn't a file. Choose workspace.json, or a backup that you exported from Canopy Electron."
            ),
            Self::Unreadable => format!(
                "Canopy can't open {shown}. Check that you're allowed to read it, then try again."
            ),
            Self::Large => format!(
                "{shown} is over 4 MB. Canopy Electron doesn't save files that large, so this is probably another kind of file. Choose workspace.json, or a backup that you exported from Canopy Electron."
            ),
            Self::Changed => format!(
                "{shown} changed while Canopy was reading it. Quit Canopy Electron, then try again."
            ),
            Self::Damaged => format!(
                "{shown} is damaged, or it isn't a Canopy workspace. The file was left as it is. Open Canopy Electron to check that your workspace still loads there, or choose a backup that you exported from it."
            ),
            Self::Newer => format!(
                "{shown} was made by a newer version of Canopy Electron. Update Canopy, then try again."
            ),
            Self::NoReader => format!(
                "Canopy couldn't start the part of the app that reads {shown}. Quit Canopy, open it again and try once more. If that doesn't help, install Canopy again."
            ),
        };
        format!("{why} Nothing was imported.")
    }
}

/// Where Electron keeps its workspace.
pub fn usual(folder: &Path) -> PathBuf {
    folder.join(WORKSPACE)
}

fn identity(path: &Path) -> Option<(u64, u64)> {
    fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

/// Whether the file may hold sign-ins or other private data, whatever it is called. `folder` is
/// Electron's.
fn is_private(path: &Path, folder: Option<&Path>) -> bool {
    let name = path.file_name().unwrap_or_default();
    if name.eq_ignore_ascii_case(SIGN_INS) {
        return true;
    }
    let Some(folder) = folder else {
        return false;
    };
    if let Some(sign_ins) = identity(&folder.join(SIGN_INS))
        && identity(path) == Some(sign_ins)
    {
        return true;
    }
    let Some(folder) = identity(folder) else {
        return false;
    };
    let mut parents = path.ancestors().skip(1);
    let within = parents.position(|parent| identity(parent) == Some(folder));
    within.is_some_and(|depth| depth > 0 || name != WORKSPACE)
}

fn stamp(file: &Metadata) -> [i64; 6] {
    [
        file.size() as i64,
        // None are left once another file takes its place.
        file.nlink() as i64,
        file.mtime(),
        file.mtime_nsec(),
        file.ctime(),
        file.ctime_nsec(),
    ]
}

/// The whole text of the file, read once.
pub fn read(path: &Path, folder: Option<&Path>) -> Result<String, Problem> {
    read_during(path, folder, || {})
}

fn read_during(
    path: &Path,
    folder: Option<&Path>,
    during: impl FnOnce(),
) -> Result<String, Problem> {
    let refused = |error: std::io::Error| match error.kind() {
        ErrorKind::NotFound => Problem::Missing,
        _ => Problem::Unreadable,
    };
    if is_private(path, None) {
        return Err(Problem::Private);
    }
    let found = path.canonicalize().map_err(refused)?;
    if is_private(&found, folder) {
        return Err(Problem::Private);
    }
    let mut file = OpenOptions::new()
        .read(true)
        // Opening a pipe must not wait.
        .custom_flags(libc::O_NONBLOCK)
        .open(&found)
        .map_err(refused)?;
    let before = file.metadata().map_err(refused)?;
    if !before.is_file() {
        return Err(Problem::NotAFile);
    }
    let contents = read_at_most(&mut file, LARGEST).map_err(refused)?;
    during();
    if contents.len() as u64 > LARGEST {
        return Err(Problem::Large);
    }
    let after = file.metadata().map_err(refused)?;
    if stamp(&before) != stamp(&after) || contents.len() as u64 != after.len() {
        return Err(Problem::Changed);
    }
    String::from_utf8(contents).map_err(|_| Problem::Damaged)
}

fn read_at_most(file: &mut File, most: u64) -> std::io::Result<Vec<u8>> {
    let mut contents = Vec::new();
    file.take(most + 1).read_to_end(&mut contents)?;
    Ok(contents)
}

/// Asks the reader, which checks the file the way Electron does, what `contents` say.
pub fn parse(
    contents: &str,
    ask: impl FnOnce(&Value) -> Check<Value>,
) -> Result<Workspace, Problem> {
    let mut answer =
        ask(&serde_json::json!({ "contents": contents })).map_err(|_| Problem::NoReader)?;
    if answer["ok"] == true {
        return serde_json::from_value(answer["data"].take()).map_err(|_| Problem::NoReader);
    }
    Err(match answer["error"].as_str() {
        Some("newer") => Problem::Newer,
        Some("large") => Problem::Large,
        _ => Problem::Damaged,
    })
}

#[cfg(test)]
#[path = "electron_tests.rs"]
pub(crate) mod tests;
