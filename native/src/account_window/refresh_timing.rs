//! Times a refresh and a resume of the 1,000-issue sample. Run it by name, on its own.

use super::{
    Account, Accounts, Action, Book, Check, Placement, Provider, Services, Session, Tree,
    harness::account,
    workspace::{Store, Workspace},
};
use crate::{desk::position::Position, model::Page, profile::tests::Home};
use gpui_kit::{AppContext, TestAppContext, VisualTestContext, base::Root, px, size};
use std::{
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::{Duration, Instant},
};

/// How long the simulated provider takes to answer.
static ANSWERS_IN: AtomicU64 = AtomicU64::new(0);
/// A different number renames one issue.
static TITLE: AtomicU64 = AtomicU64::new(0);
/// How long the description of each root is.
static DESCRIBED: AtomicU64 = AtomicU64::new(0);

fn page(project: &str, account: &Account) -> Page {
    let first = match project.strip_prefix('P') {
        Some(tab) => 10_000 * (tab.parse::<usize>().unwrap() + 2),
        None if project == "TEAM" => 0,
        None => 10_000,
    };
    let body = "A long line of text. ".repeat(DESCRIBED.load(Relaxed) as usize / 21);
    let rows = (1..=1000).map(|n| {
        let version = if n == 500 { TITLE.load(Relaxed) } else { 0 };
        serde_json::json!({
            "id": format!("{}", first + n),
            "key": format!("{project}-{n}"),
            "parent": (n > 1).then(|| format!("{project}-{}", (n - 2) / 10 + 1)),
            "title": format!("Investigate queue saturation in region {n} {version}"),
            "status": "Active", "done": false, "who": "Sam", "priority": "High",
            "body": (n == 1).then_some(&body),
        })
    });
    let rows = serde_json::from_value(rows.collect()).unwrap();
    let name = crate::live::intern_name(&format!("{}:{}", account.credentials.site, account.id));
    crate::live::jira_for(name, rows).unwrap()
}

fn connect(account: &Account, root: &str) -> Check<(Session, Provider)> {
    let project = root.split_once('-').unwrap().0.to_owned();
    let account = account.clone();
    let mut last = (TITLE.load(Relaxed), page(&project, &account));
    let session = Session::routed(move |_| {
        std::thread::sleep(Duration::from_millis(ANSWERS_IN.load(Relaxed)));
        if last.0 != TITLE.load(Relaxed) {
            last = (TITLE.load(Relaxed), page(&project, &account));
        }
        Ok(last.1.clone())
    });
    Ok((session, Provider::Jira))
}

fn open(account: &Account, root: &str) -> Check<Tree> {
    let (session, provider) = connect(account, root)?;
    let first = session.read()?;
    Ok((session, provider, first))
}

fn report(name: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    println!(
        "{name:<34} {:>7.2} ms  ({:.2}–{:.2}, {} runs)",
        times[times.len() / 2],
        times[0],
        times[times.len() - 1],
        times.len()
    );
}

fn milliseconds(act: impl FnOnce()) -> f64 {
    let start = Instant::now();
    act();
    start.elapsed().as_secs_f64() * 1000.
}

fn draw(v: &mut VisualTestContext) {
    v.run_until_parked();
    v.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
}

/// What the window does every second while nothing is due.
#[gpui_kit::test]
#[ignore = "Takes real time. Run it alone"]
fn tick_timing(cx: &mut TestAppContext) {
    use super::harness::App;
    DESCRIBED.store(30_000, Relaxed);
    let mut app = App::new(cx);
    let roots: Vec<_> = (0..20).map(|tab| format!("P{tab}-1")).collect();
    let tabs = roots.iter().map(|root| Position::filtered(root.clone(), String::new()));
    let saved = Workspace::sample(tabs.collect(), &[]);
    app.update(|s, w, cx| {
        s.services = Services { open, connect, ..s.services };
        s.store.put(&account("alpha"), Some(saved)).unwrap();
        s.act(Action::Resume, w, cx);
    });
    app.v.run_until_parked();
    assert_eq!(app.roots(), roots);
    let times = (0..200).map(|_| milliseconds(|| app.update(|s, w, cx| s.tick(w, cx))));
    report("a second in which nothing is due", times.collect());
}

#[gpui_kit::test]
#[ignore = "Takes real time. Run it alone"]
fn refresh_timing(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let home = Home::new();
    let profile = home.default();
    let mut store = Store::new(&profile);
    store.refresh().unwrap();
    let tab = |root: &str| Position::filtered(root.into(), String::new());
    let saved = Workspace::sample(vec![tab("TEAM-1"), tab("OPS-1")], &[]);
    store.put(&account("alpha"), Some(saved)).unwrap();
    let services = Services {
        load: |_| {
            let mut book = Book::default();
            book.entries = vec![account("alpha")];
            Ok(book)
        },
        open,
        connect,
        ..super::harness::services()
    };
    let start = |cx: &mut TestAppContext| {
        let mut view = None;
        let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let accounts = cx.new(|cx| {
                let placement = Placement::load(&profile);
                Accounts::workspace(profile.clone(), placement, services, w, cx)
            });
            view = Some(accounts.clone());
            Root::new(accounts, w, cx)
        });
        let v = VisualTestContext::from_window(window.into(), cx);
        v.run_until_parked();
        (view.unwrap(), v)
    };
    let resume = |cx: &mut TestAppContext| {
        let (view, mut v) = start(cx);
        v.update(|w, cx| view.update(cx, |s, cx| s.act(Action::Resume, w, cx)));
        while v.update(|_, cx| view.read(cx).tree.is_none()) {
            assert!(v.executor().tick());
        }
        v.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        (view, v)
    };
    drop(resume(cx));
    cx.run_until_parked();
    for wait in [0, 400] {
        ANSWERS_IN.store(wait, Relaxed);
        let mut times = vec![];
        for _ in 0..7 {
            let mut opened = None;
            times.push(milliseconds(|| opened = Some(resume(cx))));
            cx.run_until_parked();
        }
        report(&format!("open to first tree, {wait} ms reads"), times);
    }
    ANSWERS_IN.store(0, Relaxed);
    let (view, mut v) = resume(cx);
    draw(&mut v);
    v.simulate_keystrokes("end");
    draw(&mut v);
    let session = open(&account("alpha"), "TEAM-1").unwrap().0;
    let root = session.read().unwrap();
    let root = root.issue(root.root);
    let median = |mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        times[times.len() / 2]
    };
    let read = |changed: bool| {
        let times = (0..50).map(|_| {
            if changed {
                TITLE.fetch_add(1, Relaxed);
            }
            milliseconds(|| drop(session.read_target(&root)))
        });
        median(times.collect())
    };
    let reads = [read(false), read(true)];
    println!("background read alone              {reads:.1?} ms");
    report(
        "draw alone",
        (0..50).map(|_| milliseconds(|| draw(&mut v))).collect(),
    );
    assert!(v.update(|w, _| w.debug_a11y_tree_json().is_none_or(|t| t.contains("TEAM-"))));
    for (changed, read) in [false, true].into_iter().zip(reads) {
        let mut times = vec![];
        for _ in 0..50 {
            if changed {
                TITLE.fetch_add(1, Relaxed);
            }
            times.push(milliseconds(|| {
                v.simulate_keystrokes("secondary-r");
                draw(&mut v);
            }) - read);
        }
        report(
            if changed {
                "refresh, one issue renamed"
            } else {
                "refresh, nothing changed"
            },
            times,
        );
    }
    // What the window itself does with a changed tree. Reading, comparing and saving happen on
    // another thread.
    let tree = v.update(|_, cx| view.read(cx).tree.clone().unwrap());
    for steps in [0, 100] {
        for _ in 0..steps {
            v.simulate_keystrokes("secondary-2 secondary-1");
        }
        let times = (0..20).map(|_| {
            TITLE.fetch_add(1, Relaxed);
            let fresh = session.read().unwrap();
            milliseconds(|| v.update(|_, cx| tree.update(cx, |t, cx| t.receive(&fresh, cx))))
        });
        report(
            &format!("window's part, {} steps of history", steps),
            times.collect(),
        );
    }
}
