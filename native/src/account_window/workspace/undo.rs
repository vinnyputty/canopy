//! Saves an import in one step, and takes it back.

use super::{
    import::{Line, Plan, Section, line, listed, quoted},
    *,
};
use std::time::Duration;

const RECORD: u32 = 1;
const NOTHING_IMPORTED: &str = "Nothing was imported.";
const NOTHING_UNDONE: &str = "Nothing was undone.";

/// One account before and after an import.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    pub(super) before: Option<Workspace>,
    pub(super) after: Workspace,
}

/// The text of the settings file before and after an import.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct LookChange {
    pub(super) before: Option<String>,
    pub(super) after: String,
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
}

impl Record {
    /// Whether nothing of the import is left.
    fn is_undone(&self, data: &BTreeMap<String, Workspace>, settings: Option<&str>) -> bool {
        untouched(&self.accounts, data)
            && self.look.as_ref().is_none_or(|look| look.before.as_deref() == settings)
    }
}

/// Whether every account is as it was before the import.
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
    let (before, after) = (change.before.as_ref().unwrap_or(&none), &change.after);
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

    fn put_settings_back(&mut self, look: &LookChange) -> std::io::Result<()> {
        let path = self.profile.settings();
        self.restyled = true;
        match &look.before {
            Some(text) => self.profile.replace(&path, text.as_bytes()),
            None => remove(&path),
        }
    }

    fn record(&self, path: &Path) -> Result<Option<Record>, Unreadable> {
        let Some(bytes) = read(path).map_err(|_| Unreadable::Damaged)? else {
            return Ok(None);
        };
        let record: Record = serde_json::from_slice(&bytes).map_err(|_| Unreadable::Damaged)?;
        (record.version == RECORD).then_some(Some(record)).ok_or(Unreadable::Newer)
    }

    /// Finishes or takes back an import that the app didn't live to finish. If that can't be done
    /// now, the next start tries again.
    pub(super) fn recover_import(&mut self) {
        let unfinished = |path: &Path| path.symlink_metadata().is_ok();
        if unfinished(&self.profile.next_import()) || unfinished(&self.profile.import()) {
            let Ok(_lock) = self.lock() else { return };
            let _ = self.settle_import();
        }
    }

    /// The caller holds the lock.
    fn settle_import(&mut self) -> Check<()> {
        let (next, last) = (self.profile.next_import(), self.profile.import());
        let (_, data) = self.current()?;
        match self.record(&next) {
            Ok(None) => {}
            Ok(Some(record)) => {
                let settings = self.settings().map_err(|_| FAILED)?;
                let landed = if record.accounts.is_empty() {
                    !record.is_undone(&data, settings.as_deref())
                } else {
                    !untouched(&record.accounts, &data)
                };
                if landed {
                    fs::rename(&next, &last).map_err(|_| FAILED)?;
                } else {
                    if let Some(look) = &record.look
                        && settings.as_ref() == Some(&look.after)
                    {
                        self.put_settings_back(look).map_err(|_| FAILED)?;
                    }
                    remove(&next).map_err(|_| FAILED)?;
                }
            }
            // It is complete before anything else changes, so nothing else did.
            Err(_) => remove(&next).map_err(|_| FAILED)?,
        }
        if let Ok(Some(record)) = self.record(&last)
            && record.is_undone(&data, self.settings().map_err(|_| FAILED)?.as_deref())
        {
            remove(&last).map_err(|_| FAILED)?;
        }
        Ok(())
    }

    /// Takes the lock and checks that the file is still the one this copy of the app knows.
    fn hold(&mut self) -> Check<Lock> {
        if self.carry_over()? {
            return Err(COPIED);
        }
        let lock = self.lock().or_else(|e| self.current().and(Err(e)))?;
        self.settle_import()?;
        if self.current()?.0 != self.previous {
            return Err(CHANGED);
        }
        Ok(lock)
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
        mut at: impl FnMut(Step),
    ) -> Check<()> {
        let _lock = self.hold()?;
        if !untouched(&plan.accounts, &self.data) {
            return Err(CHANGED);
        }
        if let Some(look) = &plan.look
            && look.before != self.settings().map_err(|_| FAILED)?
        {
            return Err(CHANGED);
        }
        let record = Record {
            version: RECORD,
            source: source.display().to_string(),
            at: now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs(),
            accounts: plan.accounts.clone(),
            look: plan.look.clone(),
        };
        let mut data = self.data.clone();
        for (name, change) in &plan.accounts {
            data.insert(name.clone(), change.after.clone());
        }
        let look = plan.look.as_ref().map(|look| Some(look.after.clone()));
        let next = self.profile.next_import();
        let bytes = serde_json::to_vec(&record).map_err(|_| FAILED)?;
        self.profile.replace(&next, &bytes).map_err(|_| FAILED)?;
        at(Step::Recorded);
        if let Err(problem) = self.change(data, look, &mut at) {
            // What is left is settled when the workspace is read again.
            let _ = self.settle_import();
            return Err(problem);
        }
        let _ = fs::rename(&next, self.profile.import());
        Ok(())
    }

    /// Replaces the settings and then the workspace. Everything that needs space comes first.
    fn change(
        &mut self,
        data: BTreeMap<String, Workspace>,
        look: Option<Option<String>>,
        at: &mut impl FnMut(Step),
    ) -> Check<()> {
        let path = self.profile.settings();
        let bytes = encode(&data)?;
        let staged = (data != self.data)
            .then(|| self.profile.stage(&self.profile.workspaces(), &bytes))
            .transpose()
            .map_err(|_| FAILED)?;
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

    /// The import that Undo takes back, if there is one.
    pub(in crate::account_window) fn last_import(
        &self,
        accounts: &[Account],
    ) -> Check<Option<LastImport>> {
        let unreadable = |path: &Path| {
            intern_name(&format!(
                "Canopy can't undo the last import, because {} can't be read. Your workspace stays as it is.",
                path.display()
            ))
        };
        let path = self.profile.import();
        let Some(record) = self.record(&path).map_err(|_| unreadable(&path))? else {
            return Ok(None);
        };
        let path = self.profile.settings();
        let settings = self.settings().map_err(|_| unreadable(&path))?;
        if record.is_undone(&self.data, settings.as_deref()) {
            return Ok(None);
        }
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
        if record.look.as_ref().is_some_and(|look| settings.as_ref() != Some(&look.after)) {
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
        mut at: impl FnMut(Step),
    ) -> Check<()> {
        let _lock = self.hold()?;
        if self.last_import(accounts)?.as_ref() != Some(agreed) {
            return Err(CHANGED);
        }
        let path = self.profile.import();
        let record = self.record(&path).ok().flatten().ok_or(CHANGED)?;
        let mut data = self.data.clone();
        for (name, change) in record.accounts {
            match change.before {
                Some(before) => data.insert(name, before),
                None => data.remove(&name),
            };
        }
        self.change(data, record.look.map(|look| look.before), &mut at)?;
        // The next start removes it otherwise, because nothing of the import is left.
        let _ = remove(&path);
        Ok(())
    }

    /// Removes a disconnected account from what Undo would put back. The caller holds the lock.
    pub(super) fn forget_import(&self, name: &str) -> Check<()> {
        for path in [self.profile.import(), self.profile.next_import()] {
            let left = match self.record(&path) {
                Ok(None) => continue,
                Ok(Some(mut record)) => {
                    if record.accounts.remove(name).is_none() {
                        continue;
                    }
                    let any = !record.accounts.is_empty() || record.look.is_some();
                    any.then(|| serde_json::to_vec(&record).ok()).flatten()
                }
                Err(_) => None,
            };
            if left.is_none_or(|bytes| self.profile.replace(&path, &bytes).is_err()) {
                remove(&path).map_err(|_| FAILED)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "undo_tests.rs"]
mod tests;
