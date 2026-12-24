//! A window over synthetic accounts and trees, for tests.

use super::{
    Account, Accounts, Book, Credentials, Edits, Event, Placement, Provider, Services, Session,
    workspace::{Store, Workspace},
};
use crate::{
    accounts::text::Arrival,
    desk::{
        edit::Problem,
        position::{Goal, Position},
    },
    drafts::{self, Drafts, Mark},
    fields::{Change, Choices, Current, FieldProblem},
    handoff,
    instance::Request,
    live::Check,
    model::{Facet, Issue, Page},
    palette,
    profile::{Profile, tests::Home},
    saved_trees::{Permit, Turn},
    settings::{self, Kept},
    texts::{Kind, TextProblem},
};
use gpui_kit::{
    AppContext, Context, Entity, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext,
    WeakEntity, Window, WindowAppearance, base::Root, px, size,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    io::Read,
    os::unix::net::UnixStream,
    time::{Duration, Instant, SystemTime},
};

pub type Answer = Box<dyn Fn(&Account, &str, &mut Vec<serde_json::Value>) -> Check<()>>;

pub type List = Box<dyn Fn(&Issue, Facet, &str, u32) -> Check<Choices>>;
pub type Saved = Box<dyn Fn(&Change) -> Result<Current, FieldProblem>>;
pub type Described = Box<dyn Fn(&str, &str, bool) -> Result<String, TextProblem>>;
/// Gets the text, and `None` when it is only looked for.
pub type Commented = Box<dyn Fn(Option<&str>) -> Result<Arrival, TextProblem>>;

thread_local! {
    pub static OPENED: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
    pub static WRITTEN: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
    pub static ONLINE: Cell<bool> = const { Cell::new(true) };
    /// Changes what the provider answers when a root is read, or refuses to.
    pub static ANSWER: RefCell<Answer> = RefCell::new(Box::new(|_, _, _| Ok(())));
    /// What was asked of the lists of choices: the field, the search and where to start.
    pub static ASKED: RefCell<Vec<(Facet, String, u32)>> = const { RefCell::new(vec![]) };
    /// The changes to fields that were sent, and whether each was only a check.
    pub static SENT: RefCell<Vec<(Change, bool)>> = const { RefCell::new(vec![]) };
    /// What the provider offers for a field.
    pub static LIST: RefCell<List> =
        RefCell::new(Box::new(|_, field, _, _| panic!("unexpected list for {field:?}")));
    /// How saving a field goes.
    pub static SAVED: RefCell<Saved> =
        RefCell::new(Box::new(|change| panic!("unexpected {change:?}")));
    /// What the provider says when a description is read to be edited.
    pub static DESCRIPTION: RefCell<fn() -> Check<Option<String>>> =
        const { RefCell::new(|| Ok(Some("As it was".into()))) };
    /// How saving a description goes: the text it had, the new one, and whether to only check.
    pub static DESCRIBED: RefCell<Described> =
        RefCell::new(Box::new(|_, text, _| panic!("unexpected description {text:?}")));
    /// How adding a comment goes, or looking for it.
    pub static COMMENTED: RefCell<Commented> =
        RefCell::new(Box::new(|text| panic!("unexpected comment {text:?}")));
    /// The texts that were sent, and whether each was only a check.
    pub static TEXTS: RefCell<Vec<(String, bool)>> = const { RefCell::new(vec![]) };
    static STARTED: Cell<Option<Instant>> = const { Cell::new(None) };
    static CLOCK: Cell<SystemTime> = const { Cell::new(SystemTime::UNIX_EPOCH) };
    /// The reader of Canopy Electron's workspaces, for files that already say what it answers.
    pub static WORKSPACE: RefCell<fn(&Value) -> Check<Value>> = const { RefCell::new(read_workspace) };
    pub static REPLY: RefCell<fn() -> Result<(), Problem>> = const { RefCell::new(|| Ok(())) };
}

pub fn account(name: &str) -> Account {
    Account {
        id: format!("id-{name}"),
        label: format!("Offline {name}"),
        temporary: false,
        limit: Default::default(),
        credentials: Credentials {
            provider: "jira".into(),
            site: format!("{name}.atlassian.net"),
            email: "someone@example.invalid".into(),
            token: "offline-placeholder".into(),
            ..Default::default()
        },
    }
}

pub fn read_workspace(message: &Value) -> Check<Value> {
    let answer = message["contents"].as_str().and_then(|text| serde_json::from_str(text).ok());
    Ok(answer.map_or(json!({"ok": false, "error": "damaged"}), |data: Value| {
        json!({"ok": true, "data": data})
    }))
}

/// A clock that moves only when the test moves it.
fn now(cx: &gpui_kit::App) -> SystemTime {
    let now = cx.background_executor().now();
    let started = STARTED.get().unwrap_or(now);
    STARTED.set(Some(started));
    CLOCK.set(SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000) + (now - started));
    CLOCK.get()
}
/// What the app last saw on that clock, for answers that happen in the background.
pub fn clock() -> SystemTime {
    CLOCK.get()
}

/// `KEY-10` is a tree of `KEY-10`, its child `KEY-11` and that issue's child `KEY-12`. `KEY-90` is
/// offline.
fn read(account: &Account, root: &str) -> Check<Page> {
    OPENED.with_borrow_mut(|opened| opened.push(root.into()));
    let (project, number) = root.split_once('-').unwrap();
    let number: usize = number.parse().unwrap();
    if number == 90 {
        return Err("Provider unavailable.");
    }
    let titles = ["Harbor", "Lantern", "Meadow"];
    let rows = (0..3).map(|n| {
        serde_json::json!({
            "id": format!("{}", number + n),
            "key": format!("{project}-{}", number + n),
            "parent": (n > 0).then(|| format!("{project}-{}", number + n - 1)),
            "title": titles[n],
            "status": "Active", "done": false, "who": "Sam", "priority": null, "body": null,
        })
    });
    let mut rows = rows.collect();
    ANSWER.with_borrow(|answer| answer(account, root, &mut rows))?;
    let rows = serde_json::from_value(serde_json::Value::Array(rows)).unwrap();
    crate::live::jira_for(account.connection().account, rows)
}
fn connect(account: &Account, root: &str) -> Check<(Session, Provider)> {
    let (account, root) = (account.clone(), root.to_owned());
    let session = Session::routed(move |issue| {
        read(&account, issue.map_or(root.as_str(), |issue| &issue.key))
    });
    Ok((session, Provider::Jira))
}
pub fn open(account: &Account, root: &str) -> Check<super::Tree> {
    let (session, provider) = connect(account, root)?;
    let page = session.read()?;
    Ok((session, provider, page))
}

/// Adds a comment as `Account::send_comment` does, with the provider's part from `COMMENTED`.
fn add_comment(
    _: &Account,
    drafts: &Drafts,
    permit: &Permit,
    issue: &Issue,
    text: &str,
) -> Result<(), TextProblem> {
    let mark = Mark { time: 1, seen: vec![] };
    drafts.begin(permit, issue, text, &mark).map_err(|reason| match reason {
        drafts::SENT => TextProblem::Unknown,
        reason => TextProblem::Held(reason),
    })?;
    TEXTS.with_borrow_mut(|sent| sent.push((text.into(), false)));
    match COMMENTED.with_borrow(|add| add(Some(text))) {
        Ok(_) => {
            drafts.remove(permit, issue, Kind::Comment, Turn::next()).unwrap();
            Ok(())
        }
        Err(TextProblem::Unknown) => Err(TextProblem::Unknown),
        Err(problem) => {
            drafts.not_sent(permit, issue).unwrap();
            Err(problem)
        }
    }
}

pub fn services() -> Services {
    Services {
        tree: || open(&account("alpha"), "TEAM-10"),
        load: |_| {
            let mut book = Book::default();
            book.entries = vec![account("alpha"), account("beta")];
            Ok(book)
        },
        save: |book, _| Ok(book),
        verify: |_| panic!("tests never verify credentials"),
        open,
        connect,
        online: || ONLINE.get(),
        now,
        edits: Edits {
            title: |_, _, _, title, _| {
                WRITTEN.with_borrow_mut(|written| written.push(title.into()));
                REPLY.with_borrow(|reply| reply())
            },
            list: |_, issue, field, query, start| {
                ASKED.with_borrow_mut(|asked| asked.push((field, query.into(), start)));
                LIST.with_borrow(|list| list(issue, field, query, start))
            },
            field: |_, _, change, check_only| {
                SENT.with_borrow_mut(|sent| sent.push((change.clone(), check_only)));
                SAVED.with_borrow(|saved| saved(change))
            },
            description: |_, _| DESCRIPTION.with_borrow(|read| read()),
            save_description: |_, _, base, text, check_only| {
                TEXTS.with_borrow_mut(|sent| sent.push((text.into(), check_only)));
                DESCRIBED.with_borrow(|save| save(base, text, check_only))
            },
            comment: add_comment,
            check_comment: |_, drafts, permit, issue| {
                TEXTS.with_borrow_mut(|sent| sent.push((String::new(), true)));
                let found = COMMENTED.with_borrow(|add| add(None));
                match &found {
                    Ok(Arrival::Added) => {
                        drafts.remove(permit, issue, Kind::Comment, Turn::next()).unwrap()
                    }
                    Ok(Arrival::NotAdded) => drafts.not_sent(permit, issue).unwrap(),
                    Err(_) => {}
                }
                found.map_err(|problem| match problem {
                    TextProblem::Unchecked(reason) => reason,
                    other => panic!("a check can't end with {other:?}"),
                })
            },
        },
        workspace: |message| WORKSPACE.with_borrow(|read| read(message)),
    }
}

/// Alpha has tabs `TEAM-10` and `TEAM-20` and views of `TEAM-10` and `TEAM-30`. Beta has a tab
/// `OPS-10`.
pub fn seed(profile: &Profile) {
    let mut store = Store::new(profile);
    store.refresh().unwrap();
    let tab = |root: &str, query: &str| Position::filtered(root.into(), query.into());
    let alpha = Workspace::sample(
        vec![tab("TEAM-10", "lantern"), tab("TEAM-20", "")],
        &[
            ("meadow", "TEAM-10", "meadow"),
            ("later", "TEAM-30", "harbor"),
            ("offline", "TEAM-90", ""),
            ("both", "TEAM-10", ""),
            ("top", "TEAM-10", "harbor"),
        ],
    );
    let beta = Workspace::sample(vec![tab("OPS-10", "")], &[("both", "OPS-10", "")]);
    store.put(&account("alpha"), Some(alpha)).unwrap();
    store.put(&account("beta"), Some(beta)).unwrap();
}

pub fn issue(name: &str, root: &str, key: &str) -> String {
    let id = handoff::connection(&account(name)).replace(':', "%3A");
    format!(
        "canopy://handoff/issue?connection={id}&provider=jira&host={name}.atlassian.net&root={root}&key={key}"
    )
}

pub fn view(name: &str) -> String {
    format!("canopy://handoff/view?view={name}")
}

/// Opens alpha's saved tabs, selects `key`, and types or sends a title if `state` says so. Returns
/// false until that is done.
pub fn arrange(
    s: &mut Accounts,
    state: &str,
    key: &str,
    w: &mut Window,
    cx: &mut Context<Accounts>,
) -> bool {
    if s.pending {
        return false;
    }
    let Some(tree) = s.tree.clone() else {
        if state != "command" {
            s.act(super::Action::Resume, w, cx);
        }
        return false;
    };
    tree.update(cx, |desk, cx| {
        if state == "command" {
            return true;
        }
        // The other tabs appear when their first read ends.
        if desk.tree("TEAM-20").is_none() {
            return false;
        }
        assert!(desk.show("TEAM-20", &Goal::Issue(key.into()), None, w, cx));
        if ["draft", "save", "slow save"].contains(&state) {
            desk.allow_live_edits(account("alpha"), s.services.edits, s.drafts.clone(), cx);
            desk.type_title("Half typed", w, cx);
        }
        if state.ends_with("save") {
            desk.save_draft(w, cx);
        }
        true
    })
}

pub struct App {
    pub home: Home,
    pub profile: Profile,
    pub view: Entity<Accounts>,
    pub v: VisualTestContext,
    events: async_channel::Sender<Event>,
}

impl Accounts {
    /// As if the window were waiting for a provider.
    pub fn wait_for_test(&mut self, pending: bool) {
        self.pending = pending;
    }
    pub fn resume_for_test(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.act(super::Action::Resume, w, cx);
        assert!(self.tree.is_none());
    }
    pub fn unpin_for_test(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.act(super::Action::Unpin(ix), w, cx);
    }
    pub fn last_only_this_session(&mut self) {
        self.book.entries[0].temporary = true;
    }
}

impl App {
    /// Starts the app without letting it load anything yet.
    pub fn starting(cx: &mut TestAppContext, arguments: &[&str]) -> Self {
        let home = Home::new();
        seed(&home.default());
        Self::at(home, cx, arguments)
    }
    /// The app closed and started again.
    pub fn started_again(self, cx: &mut TestAppContext) -> Self {
        let Self { home, mut v, .. } = self;
        v.update(|w, _| w.remove_window());
        v.run_until_parked();
        let app = Self::at(home, cx, &[]);
        app.v.run_until_parked();
        app
    }
    /// Starts the app with the profile in `home`.
    fn at(home: Home, cx: &mut TestAppContext, arguments: &[&str]) -> Self {
        STARTED.set(None);
        ONLINE.set(true);
        ANSWER.set(Box::new(|_, _, _| Ok(())));
        WORKSPACE.set(read_workspace);
        OPENED.take();
        let profile = home.default();
        cx.update(gpui_kit::init);
        cx.update(super::offer_quit);
        cx.update(|cx| {
            settings::offer(cx);
            palette::offer(cx);
            settings::start(Kept::load(&profile), WindowAppearance::Light, cx);
        });
        let (events, received) = async_channel::unbounded();
        let arguments = arguments.iter().map(|text| text.to_string()).collect();
        let mut view = None;
        let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let accounts = cx.new(|cx| {
                let placement = Placement::load(&profile);
                let mut s = Accounts::workspace(profile.clone(), placement, services(), w, cx);
                s.listen(arguments, received, w, cx);
                s
            });
            settings::follow(w);
            view = Some(accounts.clone());
            Root::new(accounts, w, cx)
        });
        let mut v = VisualTestContext::from_window(window.into(), cx);
        v.simulate_accessibility_activation();
        v.update(|w, _| w.activate_window());
        Self {
            home,
            profile,
            view: view.unwrap(),
            v,
            events,
        }
    }
    pub fn new(cx: &mut TestAppContext) -> Self {
        let app = Self::starting(cx, &[]);
        app.v.run_until_parked();
        app
    }
    /// Opens alpha's saved tabs, with editing allowed on every system.
    pub fn with_tree(cx: &mut TestAppContext) -> Self {
        Self::answered(cx, Box::new(|_, _, _| Ok(())))
    }
    /// The same, with trees that `answer` changes.
    pub fn answered(cx: &mut TestAppContext, answer: Answer) -> Self {
        let mut app = Self::new(cx);
        ANSWER.set(answer);
        app.open_tabs();
        app.allow_edits();
        OPENED.take();
        app
    }
    pub fn act_unpin(&mut self, ix: usize) {
        self.update(|s, w, cx| s.unpin_for_test(ix, w, cx));
    }
    pub fn open_tabs(&mut self) {
        self.act(super::Action::Resume);
        self.shown();
    }
    pub fn allow_edits(&mut self) {
        let drafts = self.update(|s, _, _| s.drafts.clone());
        self.desk(|desk, _, cx| {
            desk.allow_live_edits(account("alpha"), services().edits, drafts, cx);
        });
    }
    pub fn update<R>(
        &mut self,
        act: impl FnOnce(&mut Accounts, &mut Window, &mut Context<Accounts>) -> R,
    ) -> R {
        let view = self.view.clone();
        self.v
            .update(|w, cx| view.update(cx, |s, cx| act(s, w, cx)))
    }
    pub fn desk<R>(
        &mut self,
        act: impl FnOnce(&mut crate::desk::Desk, &mut Window, &mut Context<crate::desk::Desk>) -> R,
    ) -> R {
        self.update(|s, w, cx| {
            let tree = s.tree.clone().expect("no tree is open");
            tree.update(cx, |desk, cx| act(desk, w, cx))
        })
    }
    pub(super) fn act(&mut self, action: super::Action) {
        self.update(|s, w, cx| s.act(action, w, cx));
    }
    /// Leaves the tree for the list of accounts and comes back.
    pub fn back_and_resume(&mut self) {
        for action in [super::Action::Cancel, super::Action::Resume] {
            self.act(action);
            self.shown();
        }
    }
    /// Lets everything that can finish do so, and returns what the window says.
    pub fn shown(&mut self) -> String {
        self.v.run_until_parked();
        self.drawn()
    }
    /// What the window says right now.
    pub fn drawn(&mut self) -> String {
        self.v.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            w.debug_a11y_tree_json().unwrap()
        })
    }
    /// Presses and releases each key, and lets the window answer before the next one.
    pub fn press(&mut self, keys: &str) -> Screen {
        for key in keys.split(' ') {
            self.v.simulate_keystrokes(key);
            let keystroke = Keystroke {
                key: key.into(),
                ..Default::default()
            };
            self.v.simulate_event(KeyUpEvent { keystroke });
            self.screen();
        }
        self.screen()
    }
    pub fn screen(&mut self) -> Screen {
        // A menu takes the focus once it is drawn, and its first control after that.
        self.shown();
        self.shown();
        Screen(serde_json::from_str(&self.shown()).unwrap())
    }
    pub fn small(&mut self) {
        self.v.simulate_resize(size(px(640.), px(380.)));
        self.v.run_until_parked();
    }
    /// Another launch of this profile, which has not been answered yet.
    pub fn launch(&mut self, arguments: &[&str]) -> UnixStream {
        let (request, launch) = Request::pair(arguments);
        assert!(self.events.try_send(Event::Launch(request)).is_ok());
        launch
    }
    pub fn command(&mut self, payload: &str) -> String {
        let launch = self.launch(&[handoff::SWITCH, payload]);
        self.v.run_until_parked();
        said(launch)
    }
    pub fn terminate(&mut self) {
        assert!(self.events.try_send(Event::Stop).is_ok());
    }
    /// The root and selected issue of the tree on screen.
    pub fn place(&mut self) -> Option<(String, String)> {
        self.update(|s, _, cx| Some(s.tree.as_ref()?.read(cx).place()))
    }
    pub fn roots(&mut self) -> Vec<String> {
        self.desk(|desk, _, _| desk.capture().0.into_iter().map(|tab| tab.root).collect())
    }
    pub fn problem(&mut self) -> &'static str {
        self.update(|s, _, _| s.problem.unwrap_or_default())
    }
    pub fn placement(&mut self) -> Placement {
        self.update(|s, _, _| s.placement.clone().unwrap())
    }
    pub fn close_tree(&mut self) -> WeakEntity<crate::desk::Desk> {
        self.update(|s, _, cx| {
            cx.notify();
            s.tree.take().unwrap().downgrade()
        })
    }
    /// One of alpha's trees as this computer would show it offline.
    pub fn tree_on_disk(&mut self, root: &str) -> Page {
        let trees = self.update(|s, _, _| s.trees.clone());
        trees.get(&account("alpha"), root).unwrap().0
    }
    pub fn saved(&self) -> String {
        std::fs::read_to_string(self.profile.workspaces()).unwrap()
    }
}

/// What assistive technology is told.
pub struct Screen(pub serde_json::Value);

impl Screen {
    pub fn nodes(&self) -> impl Iterator<Item = &serde_json::Value> {
        self.0["nodes"].as_object().unwrap().values().map(|node| &node["aria"])
    }
    pub fn named(&self, role: &str, label: &str) -> Option<&serde_json::Value> {
        self.nodes().find(|node| node["role"] == role && node["label"] == label)
    }
    pub fn get(&self, role: &str, label: &str) -> &serde_json::Value {
        self.named(role, label)
            .unwrap_or_else(|| panic!("no {role} named {label:?} in {:?}", self.labels()))
    }
    pub fn labels(&self) -> Vec<&str> {
        self.nodes().filter_map(|node| node["label"].as_str()).collect()
    }
    pub fn with_role(&self, role: &str) -> Vec<&str> {
        let nodes = self.nodes().filter(|node| node["role"] == role);
        nodes.filter_map(|node| node["label"].as_str()).collect()
    }
    pub fn focused(&self) -> &str {
        let id = self.0["active_descendant_focus"]
            .as_str()
            .or(self.0["gpui_focus"].as_str())
            .expect("nothing is focused");
        self.0["nodes"][id]["aria"]["label"].as_str().unwrap()
    }
}

/// What a launch was told, or nothing if it is still waiting.
pub fn said(mut launch: UnixStream) -> String {
    launch.set_nonblocking(true).unwrap();
    let mut answer = [0; 64];
    match launch.read(&mut answer) {
        Ok(count) => String::from_utf8_lossy(&answer[..count]).trim().into(),
        Err(_) => "waiting".into(),
    }
}
