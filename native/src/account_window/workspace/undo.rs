//! Saves an import in one step, and takes it back.

use super::{
    import::{Line, Plan, Section, line, listed, quoted},
    *,
};
use std::time::Duration;

const RECORD: u32 = 1;
const NOTHING_IMPORTED: &str = "Nothing was imported.";
const NOTHING_UNDONE: &str = "Nothing was undone.";
const NEWER: &str = "A newer version of Canopy made the last import. Update Canopy to undo it or to import again.";
const UNREADABLE: &str = "Canopy stopped, because it couldn't have read your workspace again afterwards. This is a fault in Canopy, so trying again won't help.";
const STUCK: &str = "Canopy had to stop half way, because it can't write to its folder any more. Canopy may look different for now. Check that this computer has free space and that you can write to Canopy's folder, then go back to Accounts. Canopy then puts everything back.";

/// One account before and after an import or an undo.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    pub(super) before: Option<Workspace>,
    pub(super) after: Option<Workspace>,
}

/// The text of the settings file before and after an import or an undo.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct LookChange {
    pub(super) before: Option<String>,
    pub(super) after: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u32,
    source: String,
    /// Seconds since 1970.
    at: u64,
    accounts: BTreeMap<String, Change>,
    look: Option<LookChange>,
    /// Whether this takes the last import back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    undo: bool,
}

impl Record {
    fn read(bytes: &[u8]) -> Result<Self, Unreadable> {
        #[derive(Deserialize)]
        struct Numbered {
            version: u32,
        }
        match serde_json::from_slice(bytes) {
            Ok(Numbered { version: RECORD }) => {
                serde_json::from_slice(bytes).map_err(|_| Unreadable::Damaged)
            }
            Ok(Numbered { version }) if version > RECORD => Err(Unreadable::Newer),
            _ => Err(Unreadable::Damaged),
        }
    }
    /// Whether nothing of the change is left.
    fn is_undone(&self, data: &BTreeMap<String, Workspace>, settings: Option<&str>) -> bool {
        untouched(&self.accounts, data)
            && self.look.as_ref().is_none_or(|look| look.before.as_deref() == settings)
    }
}

/// Whether every account is as it was before the change.
fn untouched(changes: &BTreeMap<String, Change>, data: &BTreeMap<String, Workspace>) -> bool {
    changes.iter().all(|(name, change)| data.get(name) == change.before.as_ref())
}

/// The import that can be undone.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::account_window) struct LastImport {
    pub(in crate::account_window) source: String,
    pub(in crate::account_window) at: SystemTime,
    /// What the person did since that Undo takes back too.
    pub(in crate::account_window) since: Vec<Section>,
}

/// Where an import or an undo is. Whatever stops the app there leaves the files as they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    Recorded,
    Prepared,
    Settings,
    Workspace,
}

fn remove(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn refused(problem: &'static str, outcome: &str) -> &'static str {
    let why = match problem {
        STUCK => return STUCK,
        BUSY => "Another copy of Canopy is saving. Wait a moment, then try again.",
        CHANGED => "Your saved workspace changed in the meantime. Go back to Accounts, then try again.",
        COPIED => "Canopy just brought over your workspace from an earlier version. Go back to Accounts, then try again.",
        FAILED => "Canopy couldn't save. Check that this computer has free space and that you can write to Canopy's folder, then try again.",
        other => other,
    };
    intern_name(&format!("{why} {outcome}"))
}

/// The roots of the open and closed tabs.
fn kept(ws: &Workspace) -> Vec<String> {
    let tabs = ws.tabs.iter().chain(&ws.closed);
    tabs.map(|tab| tab.root.clone()).collect()
}

fn open(ws: &Workspace) -> Vec<String> {
    ws.tabs.iter().map(|tab| tab.root.clone()).collect()
}

/// Those of `names` that none of the others have.
fn only(names: Vec<String>, others: &[&[String]]) -> Vec<String> {
    let known = |name: &String| {
        let mut others = others.iter().flat_map(|names| names.iter());
        others.any(|other| other.eq_ignore_ascii_case(name))
    };
    names.into_iter().filter(|name| !known(name)).collect()
}

/// The names of the views that `others` don't have, or have with other contents.
fn own_views(ws: &Workspace, others: &[&Workspace]) -> Vec<String> {
    let own = ws.views.iter().filter(|(name, view)| {
        let mut others = others.iter();
        !others.any(|other| other.views.get(*name) == Some(view))
    });
    own.map(|(name, _)| quoted(name)).collect()
}

/// What Undo takes back of what the person did in one account after the import.
fn since(change: &Change, now: &Workspace) -> Vec<Line> {
    let none = Workspace::default();
    let [before, after] = [&change.before, &change.after].map(|ws| ws.as_ref().unwrap_or(&none));
    let mut lines = vec![];
    for (names, what, then) in [
        (
            only(kept(now), &[&kept(after), &kept(before)]),
            "Tabs you opened",
            "They go away.",
        ),
        (
            own_views(now, &[after, before]),
            "Views you saved",
            "They go away.",
        ),
        (
            only(now.pinned.clone(), &[&after.pinned, &before.pinned]),
            "Issues you pinned",
            "They aren't pinned any more.",
        ),
        (
            only(open(before), &[&open(now)]),
            "Tabs you closed",
            "They open again.",
        ),
        (
            own_views(before, &[now]),
            "Views you removed",
            "They come back.",
        ),
        (
            only(before.pinned.clone(), &[&now.pinned]),
            "Issues you unpinned",
            "They're pinned again.",
        ),
    ] {
        if !names.is_empty() {
            lines.push(line(format!("{what}: {}", listed(&names, 40)), then));
        }
    }
    let moved = |tab: &Position| {
        let same = |was: &&Position| was.root.eq_ignore_ascii_case(&tab.root);
        after.tabs.iter().find(same).is_some_and(|was| was != tab)
    };
    if now.tabs.iter().any(moved) || now.active != after.active || now.recent != after.recent {
        lines.push(line(
            "Your place, search, filters and sort in each tab, and your recent issues",
            "They go back to how they were before the import.",
        ));
    }
    lines
}

impl Store {
    fn settings(&self) -> std::io::Result<Option<String>> {
        let bytes = read(&self.profile.settings())?;
        Ok(bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
    }

    fn known_settings(&self) -> Check<Option<String>> {
        self.settings().map_err(|_| {
            intern_name(&format!(
                "Canopy can't save, because it can't read its settings file {}. Check that you're allowed to read that file, then try again.",
                self.profile.settings().display()
            ))
        })
    }

    /// Whether `plan` changes the settings, and they are still the ones it was made for.
    pub(in crate::account_window) fn can_restyle(&self, plan: &Plan) -> bool {
        let look = plan.look.as_ref();
        look.is_some_and(|look| self.settings().is_ok_and(|now| now == look.before))
    }

    fn record(&self, path: &Path) -> Result<Option<Record>, Unreadable> {
        let bytes = read(path).map_err(|_| Unreadable::Damaged)?;
        bytes.map(|bytes| Record::read(&bytes)).transpose()
    }

    /// Whether an import or an undo is still open. One that can't be read never ends, so it doesn't
    /// count.
    pub(super) fn is_changing(&self) -> bool {
        matches!(self.record(&self.profile.next_import()), Ok(Some(_)))
    }

    /// Finishes or takes back an import or an undo that the app didn't live to finish. If that can't
    /// be done now, the next start tries again.
    pub(super) fn recover_import(&mut self) {
        let left = |path: &Path| path.symlink_metadata().is_ok();
        if left(&self.profile.next_import()) || left(&self.profile.import()) {
            let Ok(_lock) = self.lock() else { return };
            let _ = self.settle_import();
        }
    }

    /// Leaves a record that can't be read where it is. The caller holds the lock.
    pub(super) fn settle_import(&mut self) -> Check<()> {
        let (next, last) = (self.profile.next_import(), self.profile.import());
        let (_, data) = self.current()?;
        if let Ok(Some(record)) = self.record(&next) {
            let settings = self.known_settings()?;
            // The workspace is replaced last. Without one, the settings are all there is.
            let landed = if record.accounts.is_empty() {
                !record.is_undone(&data, settings.as_deref())
            } else {
                !untouched(&record.accounts, &data)
            };
            if landed && !record.undo {
                fs::rename(&next, &last).map_err(|_| FAILED)?;
            } else {
                if landed {
                    remove(&last).map_err(|_| FAILED)?;
                } else if let Some(look) = &record.look
                    && settings == look.after
                {
                    self.restyled = true;
                    let path = self.profile.settings();
                    match &look.before {
                        Some(text) => self.profile.replace(&path, text.as_bytes()),
                        None => remove(&path),
                    }
                    .map_err(|_| FAILED)?;
                }
                remove(&next).map_err(|_| FAILED)?;
            }
        }
        if let Ok(Some(record)) = self.record(&last)
            && record.is_undone(&data, self.known_settings()?.as_deref())
        {
            remove(&last).map_err(|_| FAILED)?;
        }
        Ok(())
    }

    /// Takes the lock and checks that the file is still the one this copy of the app knows.
    fn hold(&mut self) -> Check<Lock> {
        let lock = self.own()?;
        self.settle_import()?;
        if self.is_newer() {
            return Err(NEWER);
        }
        if self.current()?.0 != self.previous {
            return Err(CHANGED);
        }
        Ok(lock)
    }

    /// Whether a newer version of the app made the last import, or began one.
    fn is_newer(&self) -> bool {
        let paths = [self.profile.import(), self.profile.next_import()];
        paths.iter().any(|path| matches!(self.record(path), Err(Unreadable::Newer)))
    }

    /// Adds everything in `plan`, or changes nothing.
    pub(in crate::account_window) fn import(
        &mut self,
        plan: &Plan,
        source: &Path,
        now: SystemTime,
    ) -> Check<()> {
        self.import_during(plan, source, now, |_| {})
            .map_err(|problem| refused(problem, NOTHING_IMPORTED))
    }

    pub(super) fn import_during(
        &mut self,
        plan: &Plan,
        source: &Path,
        now: SystemTime,
        at: impl FnMut(Step),
    ) -> Check<()> {
        let _lock = self.hold()?;
        if !untouched(&plan.accounts, &self.data) {
            return Err(CHANGED);
        }
        if let Some(look) = &plan.look
            && look.before != self.known_settings()?
        {
            return Err(CHANGED);
        }
        self.change(
            Record {
                version: RECORD,
                source: source.display().to_string(),
                at: now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs(),
                accounts: plan.accounts.clone(),
                look: plan.look.clone(),
                undo: false,
            },
            at,
        )
    }

    /// Makes the change in `record`, or none of it. The caller holds the lock.
    fn change(&mut self, record: Record, at: impl FnMut(Step)) -> Check<()> {
        let mut data = self.data.clone();
        for (name, change) in &record.accounts {
            match &change.after {
                Some(after) => data.insert(name.clone(), after.clone()),
                None => data.remove(name),
            };
        }
        let bytes = encode(&data)?;
        let plan = serde_json::to_vec(&record).map_err(|_| FAILED)?;
        if !decode(&bytes).is_ok_and(|read| read == data) {
            return Err(UNREADABLE);
        }
        self.profile.replace(&self.profile.next_import(), &plan).map_err(|_| FAILED)?;
        let changed = self.replace_both(data, bytes, record.look, at);
        // A change that is complete can also be settled later.
        match (changed, self.settle_import()) {
            (Err(_), Err(_)) => Err(STUCK),
            (changed, _) => changed,
        }
    }

    /// Replaces the settings and then the workspace. Everything that needs space comes first.
    fn replace_both(
        &mut self,
        data: BTreeMap<String, Workspace>,
        bytes: Vec<u8>,
        look: Option<LookChange>,
        mut at: impl FnMut(Step),
    ) -> Check<()> {
        at(Step::Recorded);
        let path = self.profile.settings();
        let staged = (data != self.data)
            .then(|| self.profile.stage(&self.profile.workspaces(), &bytes))
            .transpose()
            .map_err(|_| FAILED)?;
        let look = look.map(|look| look.after);
        let settings = match &look {
            Some(Some(text)) => Some(self.profile.stage(&path, text.as_bytes()).map_err(|_| FAILED)?),
            _ => None,
        };
        at(Step::Prepared);
        self.restyled |= look.is_some();
        match settings {
            Some(settings) => settings.commit().map_err(|_| FAILED)?,
            None if look.is_some() => remove(&path).map_err(|_| FAILED)?,
            None => {}
        }
        at(Step::Settings);
        if let Some(staged) = staged {
            staged.commit().map_err(|_| FAILED)?;
            self.previous = Some(bytes);
            self.data = data;
        }
        at(Step::Workspace);
        Ok(())
    }

    /// What Undo can take back of the last import for `accounts`, and the settings now.
    fn undoable(&self, accounts: &[Account]) -> Check<Option<(Record, Option<String>)>> {
        let unreadable = |path: &Path, then: &str| {
            intern_name(&format!(
                "Canopy can't undo the last import, because {} is damaged or can't be read. Your workspace stays as it is. {then}",
                path.display()
            ))
        };
        if self.is_newer() {
            return Err(NEWER);
        }
        let path = self.profile.import();
        let record = self.record(&path).map_err(|_| {
            unreadable(&path, "To stop seeing this, move that file to another folder.")
        })?;
        let Some(mut record) = record else {
            return Ok(None);
        };
        record.accounts.retain(|name, _| is_connected(accounts, name));
        let path = self.profile.settings();
        let settings = self
            .settings()
            .map_err(|_| unreadable(&path, "Check that you're allowed to read that file."))?;
        Ok((!record.is_undone(&self.data, settings.as_deref())).then_some((record, settings)))
    }

    /// The import that Undo takes back, if there is one. `accounts` are all that are connected.
    pub(in crate::account_window) fn last_import(
        &self,
        accounts: &[Account],
    ) -> Check<Option<LastImport>> {
        let Some((record, settings)) = self.undoable(accounts)? else {
            return Ok(None);
        };
        let mut sections = vec![];
        let none = Workspace::default();
        for (name, change) in &record.accounts {
            let account = accounts.iter().find(|a| !a.temporary && a.name() == *name);
            let lines = since(change, self.data.get(name).unwrap_or(&none));
            if !lines.is_empty() {
                sections.push(Section {
                    heading: account.map_or("Another account".into(), account_label),
                    about: None,
                    lines,
                });
            }
        }
        if record.look.as_ref().is_some_and(|look| settings != look.after) {
            sections.push(Section {
                heading: "Settings".into(),
                about: None,
                lines: vec![line(
                    "Changes you made in Settings",
                    "They go back to how they were before the import.",
                )],
            });
        }
        Ok(Some(LastImport {
            source: record.source,
            at: SystemTime::UNIX_EPOCH + Duration::from_secs(record.at),
            since: sections,
        }))
    }

    /// Puts back what the last import changed. `agreed` is what the person was told goes with it.
    pub(in crate::account_window) fn undo_import(
        &mut self,
        accounts: &[Account],
        agreed: &LastImport,
    ) -> Check<()> {
        self.undo_during(accounts, agreed, |_| {})
            .map_err(|problem| refused(problem, NOTHING_UNDONE))
    }

    pub(super) fn undo_during(
        &mut self,
        accounts: &[Account],
        agreed: &LastImport,
        at: impl FnMut(Step),
    ) -> Check<()> {
        let _lock = self.hold()?;
        if self.last_import(accounts)?.as_ref() != Some(agreed) {
            return Err(CHANGED);
        }
        let (mut record, settings) = self.undoable(accounts)?.ok_or(CHANGED)?;
        for (name, change) in &mut record.accounts {
            change.after = std::mem::replace(&mut change.before, self.data.get(name).cloned());
        }
        record.accounts.retain(|_, change| change.before != change.after);
        record.look = record.look.map(|look| LookChange { before: settings, after: look.before });
        record.undo = true;
        self.change(record, at)
    }

    /// Removes the accounts that aren't connected any more from what Undo would put back. If that
    /// can't be done now, the next look at the accounts tries again.
    pub(in crate::account_window) fn forget_others(&self, accounts: &[Account]) {
        let path = self.profile.import();
        let other = |name: &String| !is_connected(accounts, name);
        let found = self.record(&path).ok().flatten();
        if !found.is_some_and(|record| record.accounts.keys().any(other)) {
            return;
        }
        let Ok(_lock) = self.lock() else { return };
        if let Ok(Some(mut record)) = self.record(&path) {
            record.accounts.retain(|name, _| !other(name));
            let _ = if record.accounts.is_empty() && record.look.is_none() {
                remove(&path)
            } else {
                serde_json::to_vec(&record)
                    .map_err(Into::into)
                    .and_then(|bytes| self.profile.replace(&path, &bytes))
            };
        }
    }

    /// Removes records that may hold an account and can't be cleaned. The caller holds the lock.
    pub(super) fn drop_damaged(&self) {
        for path in [self.profile.import(), self.profile.next_import()] {
            if matches!(self.record(&path), Err(Unreadable::Damaged)) {
                let _ = remove(&path);
            }
        }
    }
}

fn is_connected(accounts: &[Account], name: &str) -> bool {
    accounts.iter().any(|a| !a.temporary && a.name() == name)
}

#[cfg(test)]
#[path = "undo_tests.rs"]
mod tests;
