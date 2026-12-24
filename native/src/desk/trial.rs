use super::*;
use crate::github::Replay;

struct Local {
    current: Snapshot,
    history: Vec<Snapshot>,
    forward: Vec<Snapshot>,
    saved: HashMap<Id, Snapshot>,
    tabs: Vec<Id>,
    notice: Option<&'static str>,
}

#[derive(Default)]
enum Vault {
    #[default]
    Empty,
    Authorized,
    #[cfg(test)]
    Denied,
    #[cfg(test)]
    Unavailable,
}

impl Vault {
    fn authorize(&mut self) -> Result<(), &'static str> {
        match self {
            Self::Empty => {
                *self = Self::Authorized;
                Ok(())
            }
            Self::Authorized => Err("Disconnect before connecting another account."),
            #[cfg(test)]
            Self::Denied => Err("Keychain access denied. Unlock it and retry."),
            #[cfg(test)]
            Self::Unavailable => Err("Secure storage unavailable. Start a Secret Service keyring."),
        }
    }
}

#[derive(Default)]
pub(super) struct Trial {
    local: Option<Local>,
    #[cfg(feature = "pilot")]
    session: Option<crate::pilot::Session>,
    pub(super) review: bool,
    confirming: bool,
    jira: bool,
    pub(super) stale: Option<&'static str>,
    vault: Vault,
    pub(super) edits: edit::Store,
    generation: u64,
    pub(super) pending: Option<u64>,
    following: bool,
    root_warnings: HashMap<Id, &'static str>,
    #[cfg(feature = "pilot")]
    pub(super) refreshed_by_window: bool,
    /// Kept by the window, by root.
    #[cfg(feature = "pilot")]
    pub(super) freshness: HashMap<Id, freshness::Freshness>,
    /// The notice about a refresh the person asked for.
    #[cfg(feature = "pilot")]
    pub(super) announced: Option<&'static str>,
}

impl Trial {
    #[cfg(feature = "pilot")]
    pub(super) fn pilot(session: crate::pilot::Session, provider: Provider) -> Self {
        Self {
            session: Some(session),
            review: true,
            jira: provider == Provider::Jira,
            ..Self::default()
        }
    }
    pub(super) fn is_live(&self) -> bool {
        #[cfg(feature = "pilot")]
        {
            self.session.is_some()
        }
        #[cfg(not(feature = "pilot"))]
        {
            false
        }
    }
    /// Whether the tree may no longer match the provider.
    pub(super) fn is_old(&self, root: Id) -> bool {
        #[cfg(feature = "pilot")]
        if self.freshness.get(&root).is_some_and(|f| f.old) {
            return true;
        }
        let _ = root;
        self.stale.is_some()
    }
    pub(super) fn connected(&self) -> bool {
        self.review || self.local.is_some()
    }
    #[cfg(feature = "review")]
    pub(super) fn review() -> (Self, Page) {
        let trial = Self {
            review: true,
            vault: Vault::Authorized,
            ..Self::default()
        };
        let page = if option_env!("CANOPY_LARGE_TREE").is_some() {
            large_review_page().0
        } else {
            trial.fixture().expect("invalid GitHub review fixture")
        };
        (trial, page)
    }
    pub(super) fn confirming(&self) -> bool {
        self.confirming
    }
    pub(super) fn provider(&self) -> Provider {
        if self.jira {
            Provider::Jira
        } else {
            Provider::Github
        }
    }
    pub(super) fn can_edit(&self) -> bool {
        !self.review
            && self.connected()
            && matches!(self.vault, Vault::Authorized)
            && self.pending.is_none()
            && self.stale.is_none()
    }
    fn load(&self) -> Result<Page, Failure> {
        #[cfg(feature = "review")]
        if self.review && option_env!("CANOPY_LARGE_TREE").is_some() {
            let (mut page, fixture) = large_review_page();
            let refresh = &fixture["refresh"];
            let target = page.issue(page.rows()[2].id);
            assert_eq!(refresh["key"], target.key);
            page.apply_titles(
                &[(
                    target.identity,
                    refresh["title"].as_str().unwrap().to_owned(),
                )]
                .into(),
            );
            return Ok(page);
        }
        let mut page = self.fixture()?;
        page.apply_titles(&self.edits.titles);
        Ok(self.edits.apply_texts(self.edits.apply_fields(page)))
    }
    fn fixture(&self) -> Result<Page, Failure> {
        if self.jira {
            return crate::jira::load();
        }
        let replay = Replay::new();
        replay.verify()?;
        replay.load()
    }
    pub(super) fn switch_root(&mut self, old: Id, new: Id) {
        if !self.is_live() || old == new {
            return;
        }
        self.pending = None;
        if let Some(warning) = self.stale {
            self.root_warnings.insert(old, warning);
        }
        self.stale = self.root_warnings.remove(&new);
    }

    fn begin(&mut self) -> u64 {
        self.generation += 1;
        self.pending = Some(self.generation);
        self.generation
    }
    fn accept(&mut self, request: u64) -> bool {
        if self.pending != Some(request) {
            return false;
        }
        self.pending = None;
        self.following = false;
        true
    }
}

impl Desk {
    pub(super) fn cancel_follow(&mut self) {
        if self.trial.following {
            self.trial.pending = None;
            self.trial.following = false;
            self.notice = None;
        }
    }
    fn install(&mut self, snapshot: Snapshot, w: &mut Window, cx: &mut Context<Self>) {
        if !self.trial.is_live() {
            self.trial.stale = None;
        }
        self.page = snapshot.page;
        self.graph = snapshot.graph;
        self.pan.set_offset(snapshot.pan);
        self.scroll_body(snapshot.body);
        self.reveal_node = false;
        self.refresh(Some(snapshot.top));
        self.input.update(cx, |input, cx| {
            input.set_value(self.page.query.clone(), w, cx)
        });
        self.focus.focus(w, cx);
        cx.notify();
    }

    #[cfg(feature = "pilot")]
    pub(super) fn follow_live(
        &mut self,
        id: Id,
        target: Issue,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.live_destination(&target.identity) {
            self.open_link(id, view, w, cx);
            return;
        }
        let session = self.trial.session.clone().unwrap();
        let request = self.trial.begin();
        self.trial.following = true;
        self.notice = Some("Opening linked issue…");
        cx.notify();
        let turn = crate::saved_trees::Turn::next();
        let read = cx.background_spawn(async move { session.read_target(&target) });
        cx.spawn_in(w, async move |this, cx| {
            let result = read.await;
            let _ = this.update_in(cx, |s, w, cx| {
                if !s.trial.accept(request) {
                    return;
                }
                match result {
                    Ok(page) if !s.tabs.contains(&page.root) => {
                        cx.emit(freshness::Followed {
                            page: page.clone(),
                            turn,
                        });
                        let view = Snapshot {
                            page,
                            top: ListOffset::default(),
                            pan: Point::default(),
                            body: Point::default(),
                            graph: s.graph,
                        };
                        s.open_link(id, view, w, cx);
                    }
                    Ok(_) => s.notice = Some("Linked issue identity conflicts with an open tree."),
                    Err(message) => s.notice = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(feature = "pilot")]
    pub(super) fn open_link(
        &mut self,
        id: Id,
        view: Snapshot,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.notice = None;
        self.record_navigation(DeskAction::Jump(id), self.snapshot(), &view.page);
        self.install(view, w, cx);
        self.reveal_node = self.graph;
        if !self.graph {
            self.reveal_selection();
        }
    }

    pub(super) fn trial_action(
        &mut self,
        action: DeskAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use DeskAction::*;
        match action {
            TrialSetup | JiraSetup if !self.trial.connected() => {
                self.trial.pending = None;
                self.trial.jira = matches!(action, JiraSetup);
                self.trial.confirming = true;
                self.focus.focus(w, cx);
            }
            CancelTrial => {
                self.trial.pending = None;
                self.trial.confirming = false;
            }
            Disconnect => {
                let Some(local) = self.trial.local.take() else {
                    return;
                };
                self.trial.pending = None;
                self.trial.vault = Vault::Empty;
                self.trial.edits = edit::Store::default();
                self.tabs = local.tabs;
                self.saved = local.saved;
                self.history = local.history;
                self.forward = local.forward;
                self.notice = local.notice;
                self.install(local.current, w, cx);
            }
            Connect if self.trial.confirming => {
                let request = self.trial.begin();
                cx.defer_in(w, move |s, w, cx| {
                    if s.trial.pending != Some(request) {
                        return;
                    }
                    let result = s.trial.load();
                    s.finish_trial(request, result, w, cx);
                });
            }
            #[cfg(feature = "pilot")]
            Refresh if self.trial.refreshed_by_window => {
                self.notice = None;
                cx.emit(freshness::RefreshAsked);
            }
            #[cfg(feature = "pilot")]
            Refresh if self.trial.is_live() => {
                if self.trial.pending.is_some() {
                    return;
                }
                let request = self.trial.begin();
                let session = self.trial.session.clone().unwrap();
                self.notice = Some("Refreshing live tree…");
                let page = self.page.clone();
                let read = cx.background_spawn(async move {
                    session.read_target(&page.issue(page.root))?.keeping_unread_links(&page)
                });
                cx.spawn_in(w, async move |this, cx| {
                    let result = read.await.map_err(|e| {
                        if e == crate::accounts::EXPIRED {
                            Failure::Expired
                        } else {
                            Failure::Offline
                        }
                    });
                    let _ = this.update_in(cx, |s, w, cx| s.finish_trial(request, result, w, cx));
                })
                .detach();
            }
            Refresh if self.trial.connected() => {
                if !matches!(self.trial.vault, Vault::Authorized) {
                    self.notice = Some(Failure::Expired.message(self.trial.provider()));
                } else {
                    let request = self.trial.begin();
                    cx.defer_in(w, move |s, w, cx| {
                        if s.trial.pending == Some(request) {
                            s.finish_trial(request, s.trial.load(), w, cx);
                        }
                    });
                }
            }
            _ => return,
        }
        cx.notify();
    }

    fn finish_trial(
        &mut self,
        request: u64,
        result: Result<Page, Failure>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.trial.accept(request) {
            return;
        }
        self.trial.confirming = false;
        cx.notify();
        let page = match result {
            Err(reason) if self.trial.is_live() => {
                self.notice = Some(if reason == Failure::Expired {
                    "Access expired. Choose Reconnect."
                } else {
                    "Refresh failed. Showing the previous tree."
                });
                self.trial.stale = self.notice;
                return;
            }
            Err(error) => {
                if error == Failure::Expired {
                    self.trial.vault = Vault::Empty;
                }
                self.notice = Some(error.message(self.trial.provider()));
                if self.trial.connected() {
                    self.trial.stale = self.notice;
                }
                return;
            }
            Ok(page) => page,
        };
        if self.trial.connected() {
            if self.page.roots() != page.roots() {
                self.notice = Some(if self.trial.jira {
                    "Incomplete Jira data. Showing the previous tree."
                } else {
                    "Incomplete GitHub data. Showing the previous tree."
                });
                self.trial.stale = self.notice;
                return;
            }
            self.trial.stale = None;
            self.apply_trial_page(&page);
            // The bottom of the window then says what is missing.
            if self.page.lost().is_some() || page.completeness() != Completeness::Complete {
                self.notice = None;
                return;
            }
            self.notice = Some(if self.trial.is_live() {
                "Live tree refreshed"
            } else if self.trial.jira {
                "Jira sample refreshed"
            } else {
                "GitHub sample refreshed"
            });
            return;
        }
        if let Err(message) = self.trial.vault.authorize() {
            self.notice = Some(message);
            return;
        }
        self.trial.local = Some(Local {
            current: self.snapshot(),
            history: std::mem::take(&mut self.history),
            forward: std::mem::take(&mut self.forward),
            saved: std::mem::take(&mut self.saved),
            tabs: std::mem::replace(&mut self.tabs, page.roots().to_vec()),
            notice: self.notice.take(),
        });
        self.install(
            Snapshot {
                page,
                top: ListOffset::default(),
                pan: Point::default(),
                body: Point::default(),
                graph: false,
            },
            w,
            cx,
        );
    }

    pub(super) fn apply_trial_page(&mut self, page: &Page) {
        let top = self.list.logical_scroll_top();
        if let Some(tasks) = &mut self.tasks {
            tasks.reload(&self.page, page);
        }
        self.page.refresh_from(page);
        for tab in self
            .history
            .iter_mut()
            .chain(&mut self.forward)
            .chain(self.saved.values_mut())
        {
            if !self.trial.is_live() || tab.page.root == page.root {
                tab.page.refresh_from(page);
            }
        }
        self.refresh(Some(top));
    }

    pub(super) fn refresh_label(&self) -> &'static str {
        #[cfg(feature = "pilot")]
        if let Some(freshness) = self.trial.freshness.get(&self.page.root)
            && freshness.failed
        {
            return "Retry";
        }
        Command::Refresh.name()
    }

    pub(super) fn trial_footer(
        &self,
        compact: bool,
        hint: &str,
        notice: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let l = look(cx);
        use DeskAction::*;
        let bar = bar().flex_none().min_h(u(33.)).py(u(3.)).px(u(14.)).bg(rgb(l.panel));
        if self.trial.confirming {
            let prompt = if self.trial.jira {
                "Connect to Relay and Storage? Simulated Jira reads only."
            } else if compact {
                "Simulated GitHub account · read only"
            } else {
                "Connect sample-user to team/relay and team/storage? Simulated reads only."
            };
            return bar
                .child(
                    text(prompt, l.ink, 12.)
                        .id("confirm")
                        .role(Role::Status)
                        .aria_label(prompt)
                        .flex_1()
                        .min_w_0(),
                )
                .child(self.btn("cancel", Command::CancelTrial.name(), CancelTrial, l.soft, cx))
                .child(self.btn("connect", Command::ConnectTrial.name(), Connect, l.accent, cx));
        }
        let waits = self.live_edit_account() && self.trial.is_old(self.page.root);
        let message = notice.unwrap_or(if self.trial.is_live() && waits {
            "Editing is off until this tree updates"
        } else if self.trial.is_live() {
            if self.trial.jira {
                if self.live_edit_account() {
                    "Live Jira · E Edit   O Follow or reveal   / Find"
                } else {
                    "Live Jira · Read only   O Follow or reveal   / Find"
                }
            } else {
                if self.live_edit_account() {
                    "Live GitHub · E Edit   O Follow or reveal   / Find"
                } else {
                    "Live GitHub · Read only   O Follow or reveal   / Find"
                }
            }
        } else if self.trial.review {
            "Offline review · Read only"
        } else if self.trial.connected() {
            if self.trial.jira {
                "Jira sample · Offline"
            } else if compact {
                "GitHub sample · Offline"
            } else {
                "GitHub sample · Offline      ↵ Details    O Follow    / Find    G View"
            }
        } else {
            hint
        });
        let warns = notice.is_some();
        #[cfg(feature = "pilot")]
        let warns = warns && !freshness::is_news(message);
        let bar = bar
            .child(
                text(
                    message.to_owned(),
                    if warns { l.warning } else { l.soft },
                    12.,
                )
                .id("notice")
                .role(Role::Status)
                .aria_label(message.to_owned())
                .flex_1()
                .min_w_0(),
            );
        #[cfg(feature = "pilot")]
        let bar = bar.children(self.freshness_age());
        if self.trial.connected() {
            bar.when(self.editable(), |bar| {
                bar.child(self.btn(
                    "edit",
                    self.edit_name(),
                    Edit(edit::Action::Open),
                    l.accent,
                    cx,
                ))
            })
            .child(self.btn("refresh", self.refresh_label(), Refresh, l.accent, cx))
            .when(!self.trial.review, |bar| {
                bar.child(self.btn("disconnect", Command::EndTrial.name(), Disconnect, l.soft, cx))
            })
        } else {
            bar.child(self.btn("jira", Command::JiraTrial.name(), JiraSetup, l.accent, cx))
                .child(self.btn("github", Command::GithubTrial.name(), TrialSetup, l.accent, cx))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Desk, DeskAction, Failure, Page, Replay, Vault};
    use gpui_kit::{AppContext, TestAppContext, VisualTestContext, base, px, size};

    #[gpui_kit::test]
    fn isolated_account_and_refresh_lifecycle(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
            let desk = cx.new(|cx| Desk::new(w, cx));
            view = Some(desk.clone());
            base::Root::new(desk, w, cx)
        });
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        let view = view.unwrap();
        visual.update(|w, cx| {
            view.update(cx, |s, cx| {
                let fresh = || Replay::new().load();
                let canceled = s.trial.begin();
                assert!(!s.trial.can_edit());
                s.trial_action(DeskAction::CancelTrial, w, cx);
                s.finish_trial(canceled, fresh(), w, cx);
                assert!(!s.trial.connected());
                assert!(matches!(s.trial.vault, Vault::Empty));
                for (action, reason) in [
                    (
                        DeskAction::JiraSetup,
                        "A Jira project or issue is unavailable.",
                    ),
                    (
                        DeskAction::TrialSetup,
                        "A repository or issue is unavailable.",
                    ),
                ] {
                    s.trial_action(action, w, cx);
                    let request = s.trial.begin();
                    s.finish_trial(request, Err(Failure::Missing), w, cx);
                    assert_eq!(s.notice, Some(reason));
                    assert!(!s.trial.connected() && !s.trial.confirming);
                    assert_eq!(s.page.issue(419).key, "#419");
                }
                for (storage, reason) in [
                    (Vault::Denied, "Keychain access denied"),
                    (Vault::Unavailable, "Secure storage unavailable"),
                ] {
                    s.trial.vault = storage;
                    let request = s.trial.begin();
                    s.finish_trial(request, fresh(), w, cx);
                    assert!(s.notice.unwrap().contains(reason));
                    assert_eq!(s.page.issue(419).key, "#419");
                    assert!(!s.trial.connected());
                }
                s.trial.vault = Vault::Empty;
                let request = s.trial.begin();
                s.finish_trial(request, fresh(), w, cx);
                assert!(s.trial.connected());
                assert!(s.trial.can_edit());
                assert!(s.trial.vault.authorize().is_err());
                s.page.search("checksum".into());
                let partial = s.page.clone().with_gaps(&Default::default(), true);
                let request = s.trial.begin();
                s.finish_trial(request, Ok(partial), w, cx);
                assert!(s.trial.can_edit() && s.trial.stale.is_none());
                assert!(s.page.has_more() && s.notice.is_none());
                assert_eq!(s.page.query, "checksum");
                let mut root = crate::model::ALL[0].clone();
                (root.id, root.parent) = (7, 0);
                let complete = crate::model::Completeness::Complete;
                let elsewhere = Page::from_issues(&[root], &[], complete, 7).unwrap();
                let request = s.trial.begin();
                assert!(!s.trial.can_edit());
                s.finish_trial(request, Ok(elsewhere), w, cx);
                assert!(!s.trial.can_edit());
                assert_eq!(
                    s.notice,
                    Some("Incomplete GitHub data. Showing the previous tree.")
                );
                assert_eq!(s.page.issue(419).key, "team/relay#419");
                assert_eq!(s.trial.stale, s.notice);
                let stale = s.trial.begin();
                let latest = s.trial.begin();
                s.finish_trial(stale, Err(Failure::Expired), w, cx);
                assert!(matches!(s.trial.vault, Vault::Authorized));
                s.finish_trial(latest, fresh(), w, cx);
                assert_eq!(s.page.query, "checksum");
                assert_eq!(s.notice, Some("GitHub sample refreshed"));
                assert!(s.trial.stale.is_none());
                for reason in [
                    Failure::RateLimited,
                    Failure::Offline,
                    Failure::Missing,
                    Failure::Expired,
                ] {
                    let request = s.trial.begin();
                    s.finish_trial(request, Err(reason), w, cx);
                    assert_eq!(
                        s.notice,
                        Some(reason.message(crate::model::Provider::Github))
                    );
                    assert_eq!(s.page.issue(419).key, "team/relay#419");
                    assert_eq!(s.page.selected, 423);
                }
                assert!(matches!(s.trial.vault, Vault::Empty));
                s.trial.stale = None;
                assert!(!s.trial.can_edit());
                s.trial_action(DeskAction::Refresh, w, cx);
                assert!(s.trial.pending.is_none());
                let late = s.trial.begin();
                s.trial_action(DeskAction::Disconnect, w, cx);
                s.finish_trial(late, fresh(), w, cx);
                assert_eq!(s.page.issue(419).key, "#419");
                assert!(!s.trial.connected());
                assert!(matches!(s.trial.vault, Vault::Empty));
                s.trial_action(DeskAction::TrialSetup, w, cx);
                let abandoned = s.trial.begin();
                s.trial_action(DeskAction::JiraSetup, w, cx);
                s.finish_trial(abandoned, fresh(), w, cx);
                assert!(s.trial.confirming());
                let request = s.trial.begin();
                s.finish_trial(late, Err(Failure::Expired), w, cx);
                assert_eq!(s.trial.pending, Some(request));
                s.finish_trial(request, crate::jira::load(), w, cx);
                let stale = s.trial.begin();
                let latest = s.trial.begin();
                s.finish_trial(stale, fresh(), w, cx);
                assert_eq!(s.page.issue(419).key, "REL-419");
                s.do_it(DeskAction::Tasks, w, cx);
                let ids = s.tasks.as_ref().unwrap().ids.clone();
                s.finish_trial(latest, Err(Failure::RateLimited), w, cx);
                assert_eq!(s.trial.stale, s.notice);
                assert_eq!(s.tasks.as_ref().unwrap().ids, ids);
                s.do_it(DeskAction::Tasks, w, cx);
                assert_eq!(s.notice, Some("Jira rate limit reached. Retry later."));
                assert_eq!(s.page.issue(419).key, "REL-419");
                let late = s.trial.begin();
                s.trial_action(DeskAction::Disconnect, w, cx);
                s.finish_trial(late, crate::jira::load(), w, cx);
                assert!(s.trial.stale.is_none());
                assert!(matches!(s.trial.vault, Vault::Empty));
                assert_eq!(s.page.issue(419).key, "#419");
            })
        });
    }
}

#[cfg(feature = "review")]
pub(super) fn large_review_page() -> (Page, serde_json::Value) {
    let file = if cfg!(test) {
        std::path::PathBuf::from(option_env!("CANOPY_LARGE_TREE").unwrap())
    } else {
        std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join("../Resources/large-tree.json")
    };
    let fixture: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let source = fixture["issues"].as_array().unwrap();
    let ids: std::collections::BTreeMap<_, _> = source
        .iter()
        .enumerate()
        .map(|(i, issue)| (issue["key"].as_str().unwrap(), i + 1))
        .collect();
    let project = crate::model::Project {
        connection: crate::model::Connection {
            provider: Provider::Github,
            account: "sample",
        },
        name: "sample/project-0",
    };
    let issues = source
        .iter()
        .enumerate()
        .map(|(i, issue)| crate::model::Issue {
            id: i + 1,
            parent: issue["parentKey"].as_str().map(|key| ids[key]).unwrap_or(0),
            identity: crate::model::Identity {
                project,
                native_id: issue["id"].as_str().unwrap().into(),
            },
            key: issue["key"].as_str().unwrap().into(),
            title: issue["summary"].as_str().unwrap().into(),
            status: issue["status"]["name"].as_str().unwrap().into(),
            done: Some(issue["status"]["category"] == "done"),
            priority: issue["priority"]["name"].as_str().map(str::to_owned),
            children_unknown: false,
            who: issue["assignee"]["name"].as_str().unwrap_or("").into(),
            body: crate::model::Description::Text(String::new()),
            labels: issue["labels"]
                .as_array()
                .map(|labels| {
                    labels
                        .iter()
                        .map(|label| label["name"].as_str().unwrap().into())
                        .collect()
                })
                .unwrap_or_default(),
            comments: vec![],
            facts: Default::default(),
        })
        .collect::<Vec<_>>();
    let root = ids[fixture["rootKey"].as_str().unwrap()];
    let mut page =
        Page::from_issues(&issues, &[], crate::model::Completeness::Complete, root).unwrap();
    page.opened = None;
    page.show_links(false);
    (page, fixture)
}
