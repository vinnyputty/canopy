use super::*;
use crate::{desk::position::Position, live::intern_name, profile::Lock};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, TryLockError},
    io::ErrorKind,
    path::Path,
};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Workspace {
    tabs: Vec<Position>,
    active: usize,
    views: BTreeMap<String, (String, String)>,
}

pub(super) struct Store {
    profile: Profile,
    previous: Option<Vec<u8>>,
    data: BTreeMap<String, Workspace>,
}

const FAILED: &str = "Cannot save workspace. Check available space and file permissions.";
const BUSY: &str = "Workspace is busy. Try again.";
pub(super) const MISSING: &str = "Some roots are unavailable. Resume workspace to retry.";
const CHANGED: &str = "Another pilot changed the workspace. Reopen Accounts before saving.";
const COPIED: &str = "Your saved workspaces were just copied from an earlier pilot, so this change was not saved. Reopen Accounts and try again.";

/// Whether saving the same tabs again could work. The other failures last until Accounts reopens.
pub(super) fn can_retry(problem: &str) -> bool {
    ![CHANGED, COPIED].contains(&problem)
}

fn identity(a: &Account) -> String {
    format!(
        "{}:{}:{}",
        a.credentials.provider,
        a.credentials.scope().to_ascii_lowercase(),
        a.id
    )
}

fn decode(bytes: &[u8]) -> Option<BTreeMap<String, Workspace>> {
    let data: BTreeMap<String, Workspace> = serde_json::from_slice(bytes).ok()?;
    data.values()
        .all(|w| {
            (w.tabs.is_empty() || w.active < w.tabs.len())
                && w.tabs.iter().all(|p| !p.root.is_empty())
                && w.views.keys().all(|name| !name.trim().is_empty())
        })
        .then_some(data)
}

fn read(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Store {
    pub(super) fn new(profile: &Profile) -> Self {
        Self {
            profile: profile.clone(),
            previous: None,
            data: BTreeMap::new(),
        }
    }
    pub(super) fn view(&self, a: &Account, name: &str) -> Option<&(String, String)> {
        self.get(a)?.views.get(name)
    }
    /// The roots the person has already opened with this account.
    pub(super) fn roots(&self, a: &Account) -> impl Iterator<Item = &String> {
        self.get(a).into_iter().flat_map(|ws| {
            let views = ws.views.values().map(|(root, _)| root);
            ws.tabs.iter().map(|tab| &tab.root).chain(views)
        })
    }
    pub(super) fn refresh(&mut self) -> Check<()> {
        self.carry_over()?;
        (self.previous, self.data) = self.current()?;
        Ok(())
    }
    fn current(&self) -> Check<(Option<Vec<u8>>, BTreeMap<String, Workspace>)> {
        let path = self.profile.workspaces();
        let Some(bytes) = read(&path).map_err(|_| self.blocked())? else {
            return Ok(Default::default());
        };
        let data = decode(&bytes).ok_or_else(|| {
            intern_name(&format!(
                "Your saved workspaces cannot be read because {} is damaged. The file was left unchanged. New tabs and views will not be saved until you repair the file or move it to another folder. The app checks again each time it opens.",
                path.display()
            ))
        })?;
        Ok((Some(bytes), data))
    }
    fn blocked(&self) -> &'static str {
        intern_name(&format!(
            "Your saved workspaces cannot be opened at {}. Nothing there was changed. New tabs and views will not be saved until the app can open it. Check the folder's permissions. The app checks again each time it opens.",
            self.profile.workspaces().display()
        ))
    }
    fn not_copied(&self, busy: bool) -> &'static str {
        let path = self.profile.workspaces();
        intern_name(&format!(
            "Your saved workspaces could not be copied to {}{}. The originals were left unchanged. New tabs and views will not be saved until the copy works. {} The app tries again each time it opens.",
            path.parent().unwrap_or(&path).display(),
            if busy {
                " because another copy of the app is using that folder"
            } else {
                ""
            },
            if busy {
                "Close the other copy."
            } else {
                "Check available space and folder permissions."
            }
        ))
    }
    /// The pilot's workspaces, while this profile has no file of its own.
    fn waiting(&self) -> Check<Option<Vec<u8>>> {
        let Some(pilot) = self.profile.pilot_workspaces() else {
            return Ok(None);
        };
        let missing = |path: &Path| match fs::symlink_metadata(path) {
            Ok(_) => Ok(false),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
            Err(e) => Err(e),
        };
        match missing(&self.profile.workspaces()) {
            Ok(true) => {}
            Ok(false) => return Ok(None),
            Err(_) if missing(&pilot).is_ok_and(|missing| missing) => return Err(self.blocked()),
            Err(_) => return Err(self.not_copied(false)),
        }
        let unreadable = || {
            intern_name(&format!(
                "Your saved workspaces were not brought over because {} is damaged or cannot be read. The file was left unchanged. New tabs and views will not be saved until you repair the file or move it to another folder. The app checks again each time it opens.",
                pilot.display()
            ))
        };
        match read(&pilot).map_err(|_| unreadable())? {
            Some(bytes) if decode(&bytes).is_none() => Err(unreadable()),
            bytes => Ok(bytes),
        }
    }
    /// Returns whether it copied anything.
    fn carry_over(&self) -> Check<bool> {
        if self.waiting()?.is_none() {
            return Ok(false);
        }
        let _lock = self.lock().map_err(|e| self.not_copied(e == BUSY))?;
        let Some(bytes) = self.waiting()? else {
            return Ok(false);
        };
        self.write(&bytes).map_err(|_| self.not_copied(false))?;
        Ok(true)
    }
    fn lock(&self) -> Check<Lock> {
        let path = self.profile.workspaces().with_extension("lock");
        self.profile.lock(&path).map_err(|error| match error {
            TryLockError::WouldBlock => BUSY,
            TryLockError::Error(_) => FAILED,
        })
    }
    /// Replaces the workspace file in one step. The caller holds the lock.
    fn write(&self, bytes: &[u8]) -> Check<()> {
        self.profile
            .replace(&self.profile.workspaces(), bytes)
            .map_err(|_| FAILED)
    }
    pub(super) fn get(&self, a: &Account) -> Option<&Workspace> {
        if a.temporary {
            return None;
        }
        self.data.get(&identity(a))
    }
    pub(super) fn put(&mut self, a: &Account, workspace: Option<Workspace>) -> Check<()> {
        if a.temporary {
            return Ok(());
        }
        if self.carry_over()? {
            return Err(COPIED);
        }
        let _lock = self.lock().or_else(|e| self.current().and(Err(e)))?;
        if self.current()?.0 != self.previous {
            return Err(CHANGED);
        }
        let mut next = self.data.clone();
        if let Some(w) = workspace {
            next.insert(identity(a), w);
        } else if next.remove(&identity(a)).is_none() {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&next).map_err(|_| FAILED)?;
        if Some(&bytes) == self.previous.as_ref() {
            return Ok(());
        }
        self.write(&bytes)?;
        self.data = next;
        self.previous = Some(bytes);
        Ok(())
    }
}

pub(super) struct Task {
    account: usize,
    root: String,
    key: String,
    label: String,
}
type OpenTree = fn(&Account, &str) -> Check<Tree>;

fn tasks(roots: Vec<(usize, Account, Vec<String>)>, open: OpenTree) -> (Vec<Task>, usize) {
    let mut result = vec![];
    let mut missing = 0;
    for (account, a, keys) in roots {
        for root in keys {
            let Ok((_, _, page)) = open(&a, &root) else {
                missing += 1;
                continue;
            };
            if page.completeness() != crate::model::Completeness::Complete {
                missing += 1
            }
            for id in page.tasks() {
                let issue = page.issue(id);
                let parents = page
                    .ancestors(id)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|n| page.issue(n).key)
                    .collect::<Vec<_>>()
                    .join(" › ");
                let label = format!(
                    "{}   {}   {}  {}   ·   {}   ·   {}",
                    account_label(&a),
                    parents,
                    issue.key,
                    issue.title,
                    issue.status,
                    issue.who
                );
                result.push(Task {
                    account,
                    root: root.clone(),
                    key: issue.key,
                    label,
                });
            }
        }
    }
    (result, missing)
}

pub(super) struct Loaded {
    tree: Tree,
    pub(super) tabs: Vec<(Page, Option<Position>)>,
    active: usize,
    missing: Vec<Position>,
}

pub(super) fn load(
    a: Account,
    workspace: Workspace,
    requested: Option<(String, Option<Position>)>,
    open: OpenTree,
) -> Check<Loaded> {
    let mut tabs = vec![];
    let mut missing = vec![];
    let mut active = 0;
    let mut selected = None;
    let mut roots = BTreeSet::new();
    if let Some((key, pos)) = requested {
        let tree = open(&a, &key)?;
        roots.insert(tree.2.root);
        tabs.push((tree.2.clone(), pos));
        selected = Some(tree);
    }
    let explicit = selected.is_some();
    let mut error = "No saved roots are available.";
    for (i, pos) in workspace.tabs.into_iter().enumerate() {
        if explicit
            && tabs[0]
                .0
                .issue(tabs[0].0.root)
                .key
                .eq_ignore_ascii_case(&pos.root)
        {
            continue;
        }
        match open(&a, &pos.root) {
            Ok(tree) if roots.insert(tree.2.root) => {
                tabs.push((tree.2.clone(), Some(pos)));
                if selected.is_none() || (!explicit && i == workspace.active) {
                    active = tabs.len() - 1;
                    selected = Some(tree);
                }
            }
            Ok(_) => {}
            Err(e) => {
                error = e;
                missing.push(pos)
            }
        }
    }
    Ok(Loaded {
        tree: selected.ok_or(error)?,
        tabs,
        active,
        missing,
    })
}

impl Workspace {
    #[cfg(test)]
    pub(super) fn sample(tabs: Vec<Position>, views: &[(&str, &str, &str)]) -> Self {
        let views = views
            .iter()
            .map(|(name, root, query)| (name.to_string(), (root.to_string(), query.to_string())));
        Self {
            tabs,
            active: 0,
            views: views.collect(),
        }
    }
    #[cfg(test)]
    pub(super) fn add_tab(&mut self, root: &str) {
        self.tabs
            .push(Position::filtered(root.into(), String::new()));
    }
    pub(super) fn tab(&self, root: &str) -> Option<&Position> {
        self.tabs
            .iter()
            .find(|tab| tab.root.eq_ignore_ascii_case(root))
    }
}

impl Accounts {
    pub(super) fn checkpoint(&mut self, cx: &App) -> Check<()> {
        let (Some(i), Some(tree)) = (self.selected, self.tree.as_ref()) else {
            return Ok(());
        };
        let a = &self.book.entries[i];
        if a.temporary {
            return Ok(());
        }
        let (mut tabs, active) = tree.read(cx).capture();
        for pos in &self.missing {
            if !tabs.iter().any(|t| t.root == pos.root) {
                tabs.push(pos.clone())
            }
        }
        let mut ws = self.store.get(a).cloned().unwrap_or_default();
        ws.tabs = tabs;
        ws.active = active;
        self.store.put(a, Some(ws))
    }

    pub(super) fn open_workspace(
        &mut self,
        i: usize,
        request: Option<(String, Option<Position>)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let a = self.book.entries[i].clone();
        let ws = self.store.get(&a).cloned().unwrap_or_default();
        let open = self.services.open;
        self.run(
            w,
            cx,
            move || load(a, ws, request, open),
            move |s, result, w, cx| match result {
                Err(e) => s.problem = Some(e),
                Ok(loaded) => s.show_workspace(i, loaded, w, cx),
            },
        );
    }

    pub(super) fn show_workspace(
        &mut self,
        i: usize,
        loaded: Loaded,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = Some(i);
        self.screen = Screen::List;
        self.tasks.clear();
        self.missing = loaded.missing;
        if !self.missing.is_empty() {
            self.problem = also(self.problem, MISSING)
        }
        let account = self.book.entries[i].clone();
        let edit = self.services.edit;
        let tree = cx.new(|cx| {
            let mut desk = Desk::pilot(w, cx, loaded.tree);
            if !account.temporary {
                if cfg!(target_os = "macos") {
                    desk.allow_live_edits(account, edit);
                }
                if loaded.tabs.len() > 1 || loaded.tabs[0].1.is_some() {
                    desk.restore(loaded.tabs, loaded.active, w, cx);
                }
            }
            desk
        });
        cx.observe_in(&tree, w, |s, _, w, cx| s.settle(w, cx))
            .detach();
        self.tree = Some(tree);
        if let Err(e) = self.checkpoint(cx) {
            self.problem = also(self.problem, e)
        }
    }

    pub(super) fn saved_controls(&self, a: &Account, cx: &mut Context<Self>) -> Div {
        let mut out = div().flex().flex_col().gap(px(6.));
        if let Some(ws) = self.store.get(a) {
            if !ws.tabs.is_empty() {
                out = out.child(
                    row()
                        .child(button("resume", "Resume workspace", Action::Resume, cx))
                        .child(label(format!("{} tabs", ws.tabs.len()))),
                );
            }
            for (i, (name, (root, query))) in ws.views.iter().enumerate() {
                out = out.child(
                    row()
                        .child(button(("view", i), name.clone(), Action::View(i), cx))
                        .child(label(format!("{root}   {query}")))
                        .child(button(("forget", i), "Remove view", Action::Forget(i), cx)),
                );
            }
        }
        out
    }
    pub(super) fn view_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        use super::Action::*;
        let Some(i) = self.selected else { return };
        let a = &self.book.entries[i];
        if a.temporary {
            return;
        }
        let mut ws = self.store.get(a).cloned().unwrap_or_default();
        match action {
            NameView => {
                self.view_name = input("View name", String::new(), false, w, cx);
                self.naming = true;
                self.view_name.update(cx, |s, cx| s.focus(w, cx));
            }
            CancelView => self.naming = false,
            SaveView => {
                let name = self.view_name.read(cx).value().trim().to_owned();
                if name.is_empty()
                    || name.len() > 100
                    || name.contains(char::is_control)
                    || ws.views.contains_key(&name)
                {
                    self.problem = Some("Choose a unique, nonempty view name up to 100 bytes.");
                    return;
                }
                let Some(view) = &self.tree else { return };
                let (positions, active) = view.read(cx).capture();
                let position = &positions[active];
                ws.views
                    .insert(name, (position.root.clone(), position.query.clone()));
                match self.store.put(a, Some(ws)) {
                    Ok(()) => {
                        self.naming = false;
                        self.problem = Some("View saved.")
                    }
                    Err(e) => self.problem = Some(e),
                }
            }
            Forget(index) => {
                if let Some(name) = ws.views.keys().nth(index).cloned() {
                    ws.views.remove(&name);
                    self.problem = self.store.put(a, Some(ws)).err();
                }
            }
            View(index) => {
                if let Some((root, query)) = ws.views.values().nth(index) {
                    self.open_workspace(
                        i,
                        Some((
                            root.clone(),
                            Some(Position::filtered(root.clone(), query.clone())),
                        )),
                        w,
                        cx,
                    )
                }
            }
            _ => unreachable!(),
        }
    }

    pub(super) fn next_tasks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut roots = vec![];
        for (i, a) in self.book.entries.iter().enumerate() {
            if let Some(ws) = self.store.get(a) {
                let mut seen = BTreeSet::new();
                let keys = ws
                    .tabs
                    .iter()
                    .map(|p| &p.root)
                    .chain(ws.views.values().map(|(root, _)| root))
                    .filter(|key| seen.insert(key.to_lowercase()))
                    .cloned()
                    .collect();
                roots.push((i, a.clone(), keys))
            }
        }
        let open = self.services.open;
        self.screen = Screen::Tasks;
        self.focus.focus(w, cx);
        self.run(w, cx, move || Ok(tasks(roots, open)), |s, result, _, _| {
            if let Ok((list, missing)) = result {
                s.task_selected = s.tasks.get(s.task_selected)
                    .and_then(|old| list.iter().position(|t| t.account == old.account && t.root == old.root && t.key == old.key))
                    .unwrap_or(0);
                s.tasks = list;
                s.task_scroll.scroll_to_item(s.task_selected);
                if missing > 0 {
                    s.problem = Some("Some saved roots are unavailable or incomplete. Showing available tasks.");
                }
            }
        });
    }
    pub(super) fn task_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div()
            .id("task-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.task_scroll)
            .flex()
            .flex_col()
            .gap(px(8.));
        if self.tasks.is_empty() {
            let message = "No unfinished issues";
            list = list.child(
                label(message)
                    .id("no-tasks")
                    .role(Role::Status)
                    .aria_label(message),
            );
        }
        for (index, t) in self.tasks.iter().enumerate() {
            let selected = index == self.task_selected;
            list = list.child(
                button(
                    ("task", index),
                    if selected {
                        format!("▸ {}", t.label)
                    } else {
                        t.label.clone()
                    },
                    Action::Task(index),
                    cx,
                )
                .aria_label(t.label.clone())
                .aria_selected(selected)
                .when(selected, |d| d.aria_active_descendant())
                .w_full()
                .flex_none(),
            );
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .child(
                row()
                    .flex_none()
                    .child(button("done", "‹ Accounts", Action::Cancel, cx))
                    .child(button("reload-tasks", "Refresh", Action::Tasks, cx)),
            )
            .child(list)
    }
    pub(super) fn task_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if key == "escape" {
            self.act(Action::Cancel, w, cx);
            return true;
        }
        if self.pending {
            return false;
        }
        let last = self.tasks.len().saturating_sub(1);
        let page = self
            .task_scroll
            .bottom_item()
            .saturating_sub(self.task_scroll.top_item())
            .max(1);
        match key {
            "up" => self.task_selected = self.task_selected.saturating_sub(1),
            "down" => self.task_selected = (self.task_selected + 1).min(last),
            "home" => self.task_selected = 0,
            "end" => self.task_selected = last,
            "pageup" => self.task_selected = self.task_selected.saturating_sub(page),
            "pagedown" => self.task_selected = (self.task_selected + page).min(last),
            "enter" => {
                self.open_task(self.task_selected, w, cx);
                return true;
            }
            _ => return false,
        }
        self.task_scroll.scroll_to_item(self.task_selected);
        cx.notify();
        true
    }
    pub(super) fn open_task(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.tasks.get(index) else {
            return;
        };
        self.task_selected = index;
        self.open_workspace(
            t.account,
            Some((
                t.root.clone(),
                Some(Position::task(t.root.clone(), t.key.clone())),
            )),
            w,
            cx,
        );
    }
}

#[cfg(test)]
mod tests;
