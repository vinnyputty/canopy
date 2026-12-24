//! Comments and descriptions that a person has typed and not sent yet.

use crate::{
    accounts::Account,
    live::{Check, intern_name},
    model::Issue,
    profile::{Profile, staged},
    saved_trees::{Permit, Permits, Turn, folder},
    texts::{Kept, Kind},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    fs::{self, DirBuilder, File},
    io::{ErrorKind, Read},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, mpsc},
    thread,
    time::Duration,
};

const VERSION: u64 = 1;
const LARGEST: u64 = 1024 * 1024;
/// How long the disk may take before nobody waits for it anymore.
const PATIENCE: Duration = Duration::from_secs(5);

pub(crate) const NOT_SAVED: &str = "Your draft isn't saved on this computer. Check the space left on the disk and the folder's permissions.";
pub(crate) const TOO_LARGE: &str =
    "Your draft isn't saved on this computer, because it's too long. Shorten it.";
pub(crate) const NEWER: &str = "The draft saved for this issue is from a newer version of Canopy. Update Canopy to continue it.";
pub(crate) const SENT: &str = "Your latest text isn't saved on this computer. Canopy first has to know whether the comment you sent was added.";
pub(crate) const STUCK: &str = "The disk takes too long to answer.";
pub(crate) const OUTDATED: &str =
    "The draft on this computer may be out of date, because the disk takes too long to answer.";
pub(crate) const DISCONNECTED: &str = "This account was disconnected.";

/// What the provider had right before a comment was sent, to tell later whether it was added.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Mark {
    /// By the provider's clock, in milliseconds since 1970.
    pub(crate) time: u64,
    /// This account's newest comments, by ID.
    pub(crate) seen: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Draft {
    Comment {
        text: String,
        /// The comment was sent, or was about to be, and nobody knows whether it was added.
        sent: Option<Mark>,
    },
    Description {
        text: String,
        /// What the provider had when the person started.
        base: String,
    },
}

impl Draft {
    fn kind(&self) -> Kind {
        match self {
            Self::Comment { .. } => Kind::Comment,
            Self::Description { .. } => Kind::Description,
        }
    }
}

impl From<Draft> for Kept {
    fn from(draft: Draft) -> Self {
        match draft {
            Draft::Comment { text, sent } => Self {
                text,
                base: String::new(),
                sent: sent.is_some(),
            },
            Draft::Description { text, base } => Self { text, base, sent: false },
        }
    }
}

/// Which issues of an account have a draft, even one that can't be read.
#[derive(Default)]
pub(crate) struct Listed(BTreeSet<OsString>);

impl Listed {
    pub(crate) fn has(&self, issue: &Issue, kind: Kind) -> bool {
        self.0.contains(OsStr::new(&file_name(issue, kind)))
    }
}

fn file_name(issue: &Issue, kind: Kind) -> String {
    let kind = match kind {
        Kind::Comment => "comment",
        Kind::Description => "description",
    };
    format!("{}-{kind}.json", folder(&issue.identity.native_id))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedDraft {
    version: u64,
    account: String,
    issue: String,
    /// For a person who looks at the file. The issue can get another key.
    key: String,
    draft: Draft,
}

/// Every copy uses the same files and waits for the others.
#[derive(Clone)]
pub(crate) struct Drafts {
    /// Locked while the disk is busy, so the window must stay away from it.
    files: Arc<Mutex<Files>>,
    permits: Permits,
    /// For names of files, which don't have to wait for the disk.
    profile: Profile,
    patience: Duration,
}

struct Files {
    profile: Profile,
    /// The newest text or removal of each file.
    newest: BTreeMap<PathBuf, Turn>,
}

impl Drafts {
    pub(crate) fn new(profile: &Profile) -> Self {
        Self {
            files: Arc::new(Mutex::new(Files {
                profile: profile.clone(),
                newest: BTreeMap::new(),
            })),
            permits: Permits::default(),
            profile: profile.clone(),
            patience: PATIENCE,
        }
    }

    /// Does `job`, or gives up on a disk that takes too long. The job can't be stopped, so `undo`
    /// gets what came of it if it ends after that.
    pub(crate) fn in_time<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Self) -> T + Send + 'static,
        undo: impl FnOnce(&Self, T) + Send + 'static,
    ) -> Option<T> {
        // Without room for an answer, one that nobody takes is an error.
        let (tell, told) = mpsc::sync_channel(0);
        let drafts = self.clone();
        thread::spawn(move || {
            let done = job(&drafts);
            if let Err(mpsc::SendError(done)) = tell.send(done) {
                undo(&drafts, done);
            }
        });
        told.recv_timeout(self.patience).ok()
    }

    /// Why a draft may still be there after its removal took too long.
    pub(crate) fn left(&self, permit: &Permit, issue: &Issue, kind: Kind) -> &'static str {
        intern_name(&format!(
            "The draft may still be on this computer, because the disk takes too long to answer. If so, delete the file {}.",
            path(&self.profile, &permit.account, issue, kind).display()
        ))
    }

    fn files(&self) -> MutexGuard<'_, Files> {
        self.files.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Session-only accounts get none. This never waits for the disk.
    pub(crate) fn permit(&self, account: &Account) -> Option<Permit> {
        self.permits.give(account)
    }

    /// The draft of one kind, or why the saved one can't be used. It is left alone then.
    pub(crate) fn get(&self, permit: &Permit, issue: &Issue, kind: Kind) -> Check<Option<Draft>> {
        let files = self.files();
        if !self.permits.allows(permit) {
            return Ok(None);
        }
        files.load(&permit.account, issue, kind)
    }

    /// Saves what was typed by `turn`, unless something newer came first. `base` is the text that a
    /// description started from, and a comment has none.
    pub(crate) fn put(
        &self,
        permit: &Permit,
        issue: &Issue,
        text: &str,
        base: Option<&str>,
        turn: Turn,
    ) -> Check<()> {
        let text = text.to_owned();
        let draft = match base {
            Some(base) => Draft::Description {
                text,
                base: base.into(),
            },
            None => Draft::Comment { text, sent: None },
        };
        let mut files = self.files();
        let path = files.path(&permit.account, issue, draft.kind());
        if !self.permits.allows(permit) || !files.is_newest(&path, turn) {
            return Ok(());
        }
        if files.is_sent(&permit.account, issue, draft.kind())? {
            return Err(SENT);
        }
        files.newest.insert(path, turn);
        files.save(&permit.account, issue, draft)
    }

    /// Notes that a comment is about to be sent, unless something newer than `turn` came first. It
    /// must not be sent if this fails.
    pub(crate) fn begin(
        &self,
        permit: &Permit,
        issue: &Issue,
        text: &str,
        mark: &Mark,
        turn: Turn,
    ) -> Check<()> {
        let mut files = self.files();
        if !self.permits.allows(permit) {
            return Err(DISCONNECTED);
        }
        if files.is_sent(&permit.account, issue, Kind::Comment)? {
            return Err(SENT);
        }
        let path = files.path(&permit.account, issue, Kind::Comment);
        if !files.is_newest(&path, turn) {
            return Err(NOT_SAVED);
        }
        files.newest.insert(path.clone(), turn);
        let draft = Draft::Comment {
            text: text.into(),
            sent: Some(mark.clone()),
        };
        files.save(&permit.account, issue, draft)?;
        // Otherwise the note could be gone after a power failure, and the comment not.
        path.ancestors()
            .skip(1)
            .take(3)
            .try_for_each(|folder| File::open(folder)?.sync_all())
            .map_err(|_| NOT_SAVED)
    }

    /// Makes a comment an ordinary draft again, once it is certain that it wasn't added. This
    /// changes nothing that is newer than `turn`.
    pub(crate) fn not_sent(&self, permit: &Permit, issue: &Issue, turn: Turn) -> Check<()> {
        let mut files = self.files();
        let path = files.path(&permit.account, issue, Kind::Comment);
        if !self.permits.allows(permit) || !files.is_newest(&path, turn) {
            return Ok(());
        }
        let Some(Draft::Comment { text, .. }) =
            files.load(&permit.account, issue, Kind::Comment)?
        else {
            return Ok(());
        };
        files.newest.insert(path, turn);
        files.save(&permit.account, issue, Draft::Comment { text, sent: None })
    }

    /// Deletes a draft, even one that can't be read. What was typed before `turn` won't bring it
    /// back.
    pub(crate) fn remove(
        &self,
        permit: &Permit,
        issue: &Issue,
        kind: Kind,
        turn: Turn,
    ) -> Check<()> {
        let mut files = self.files();
        let path = files.path(&permit.account, issue, kind);
        if !self.permits.allows(permit) || !files.is_newest(&path, turn) {
            return Ok(());
        }
        files.newest.insert(path.clone(), turn);
        // A crash during a save can leave the text in the second file.
        for file in [path.clone(), staged(&path)] {
            match fs::remove_file(&file) {
                Err(e) if e.kind() != ErrorKind::NotFound => {
                    return Err(intern_name(&format!(
                        "The draft was not removed from this computer. Delete the file {}.",
                        file.display()
                    )));
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub(crate) fn list(&self, permit: &Permit) -> Listed {
        let files = self.files();
        if !self.permits.allows(permit) {
            return Listed::default();
        }
        files.list(&permit.account)
    }

    /// Whether disconnecting the account would delete any draft.
    pub(crate) fn has_any(&self, account: &Account) -> bool {
        !self.files().list(&account.name()).0.is_empty()
    }

    /// Deletes the account's drafts. Saves that are still under way won't bring them back.
    pub(crate) fn disconnect(&self, account: &Account) -> Check<()> {
        let name = account.name();
        // A save that already has the files ends before they are deleted. A later one sees this.
        self.permits.end(&name);
        let files = self.files();
        let folder = files.folder(&name);
        match fs::remove_dir_all(&folder) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(intern_name(&format!(
                "Its drafts were not removed. Delete the folder {}.",
                folder.display()
            ))),
            _ => Ok(()),
        }
    }
}

fn path(profile: &Profile, account: &str, issue: &Issue, kind: Kind) -> PathBuf {
    profile.drafts().join(folder(account)).join(file_name(issue, kind))
}

impl Files {
    fn folder(&self, account: &str) -> PathBuf {
        self.profile.drafts().join(folder(account))
    }

    fn list(&self, account: &str) -> Listed {
        let entries = fs::read_dir(self.folder(account)).into_iter().flatten().flatten();
        let drafts = entries.filter(|file| file.path().extension().is_some_and(|e| e == "json"));
        Listed(drafts.map(|file| file.file_name()).collect())
    }

    fn path(&self, account: &str, issue: &Issue, kind: Kind) -> PathBuf {
        path(&self.profile, account, issue, kind)
    }

    fn is_newest(&self, path: &Path, turn: Turn) -> bool {
        self.newest.get(path).is_none_or(|newest| turn >= *newest)
    }

    fn is_sent(&self, account: &str, issue: &Issue, kind: Kind) -> Check<bool> {
        let saved = self.load(account, issue, kind)?;
        Ok(matches!(saved, Some(Draft::Comment { sent: Some(_), .. })))
    }

    fn load(&self, account: &str, issue: &Issue, kind: Kind) -> Check<Option<Draft>> {
        let path = self.path(account, issue, kind);
        let unusable = || {
            intern_name(&format!(
                "Canopy can't read the draft saved for this issue, and left it alone. It is in the file {}.",
                path.display()
            ))
        };
        let mut bytes = vec![];
        match File::open(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            file => file
                .and_then(|file| file.take(LARGEST + 1).read_to_end(&mut bytes))
                .map_err(|_| unusable())?,
        };
        if bytes.len() as u64 > LARGEST {
            return Err(unusable());
        }
        let saved: Value = serde_json::from_slice(&bytes).map_err(|_| unusable())?;
        if saved["version"].as_u64().is_some_and(|version| version > VERSION) {
            return Err(NEWER);
        }
        serde_json::from_value::<SavedDraft>(saved)
            .ok()
            .filter(|saved| {
                saved.version == VERSION
                    && saved.account == account
                    && saved.issue == issue.identity.native_id
                    && saved.draft.kind() == kind
            })
            .map(|saved| Some(saved.draft))
            .ok_or_else(unusable)
    }

    /// Replaces a draft that can be read, or none.
    fn save(&self, account: &str, issue: &Issue, draft: Draft) -> Check<()> {
        let path = self.path(account, issue, draft.kind());
        let bytes = serde_json::to_vec(&SavedDraft {
            version: VERSION,
            account: account.into(),
            issue: issue.identity.native_id.clone(),
            key: issue.key.clone(),
            draft,
        })
        .map_err(|_| NOT_SAVED)?;
        if bytes.len() as u64 > LARGEST {
            return Err(TOO_LARGE);
        }
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(self.folder(account))
            .and_then(|_| self.profile.replace(&path, &bytes))
            .map_err(|_| NOT_SAVED)
    }
}

#[cfg(test)]
impl Drafts {
    /// The same files for someone with less patience.
    pub(crate) fn hurried(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    /// Keeps everyone else away from the files for a while, as a stuck disk would.
    pub(crate) fn hold(&self, time: Duration) -> thread::JoinHandle<()> {
        let (tell, told) = mpsc::channel();
        let drafts = self.clone();
        let holder = thread::spawn(move || {
            let _files = drafts.files();
            tell.send(()).unwrap();
            thread::sleep(time);
        });
        told.recv().unwrap();
        holder
    }
}

#[cfg(test)]
#[path = "drafts_tests.rs"]
mod tests;
