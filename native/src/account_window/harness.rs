//! A window over synthetic accounts and trees, for tests.

use super::{
    Account, Accounts, Book, Credentials, Event, Placement, Provider, Services, Session,
    workspace::{Store, Workspace},
};
use crate::{
    desk::{
        edit::Problem,
        position::{Goal, Position},
    },
    handoff,
    instance::Request,
    live::Check,
    model::Page,
    profile::{Profile, tests::Home},
};
use gpui_kit::{
    AppContext, Context, Entity, TestAppContext, VisualTestContext, Window, base::Root, px, size,
};
use std::{
    cell::{Cell, RefCell},
    io::Read,
    os::unix::net::UnixStream,
    time::{Duration, Instant, SystemTime},
};

pub type Answer = Box<dyn Fn(&Account, &str, &mut Vec<serde_json::Value>) -> Check<()>>;

thread_local! {
    pub static OPENED: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
    pub static WRITTEN: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
    pub static ONLINE: Cell<bool> = const { Cell::new(true) };
    /// Changes what the provider answers when a root is read, or refuses to.
    pub static ANSWER: RefCell<Answer> = RefCell::new(Box::new(|_, _, _| Ok(())));
    static STARTED: Cell<Option<Instant>> = const { Cell::new(None) };
    static CLOCK: Cell<SystemTime> = const { Cell::new(SystemTime::UNIX_EPOCH) };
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

pub fn services() -> Services {
    Services {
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
        edit: |_, _, _, title, _| {
            WRITTEN.with_borrow_mut(|written| written.push(title.into()));
            REPLY.with_borrow(|reply| reply())
        },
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
            desk.allow_live_edits(account("alpha"), s.services.edit);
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

impl App {
    /// Starts the app without letting it load anything yet.
    pub fn starting(cx: &mut TestAppContext, arguments: &[&str]) -> Self {
        STARTED.set(None);
        ONLINE.set(true);
        ANSWER.set(Box::new(|_, _, _| Ok(())));
        OPENED.take();
        let home = Home::new();
        let profile = home.default();
        seed(&profile);
        cx.update(gpui_kit::init);
        cx.update(super::offer_quit);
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
        app.act(super::Action::Resume);
        app.shown();
        app.allow_edits();
        OPENED.take();
        app
    }
    pub fn allow_edits(&mut self) {
        self.desk(|desk, _, _| {
            desk.allow_live_edits(account("alpha"), services().edit);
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
    pub fn saved(&self) -> String {
        std::fs::read_to_string(self.profile.workspaces()).unwrap()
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
