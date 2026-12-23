//! Times narrowing the 1,000-issue sample. Run it by name, on its own.

use super::{Choice, Desk, Facet, Page, Provider, SortBy};
use crate::{
    pilot::Session,
    settings::{self, TextSize, Theme},
};
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, WindowAppearance, base::Root, px, size};
use std::time::Instant;

fn page() -> Page {
    let rows = (1..=1000).map(|n| {
        let person = n % 7;
        serde_json::json!({
            "id": format!("{n}"),
            "key": format!("TEAM-{n}"),
            "parent": (n > 1).then(|| format!("TEAM-{}", (n - 2) / 10 + 1)),
            "title": format!("Investigate queue saturation in region {}", n * 7919 % 1000),
            "status": (["Open", "Active", "Blocked", "Done"][n % 4]),
            "statusId": format!("{}", n % 4),
            "done": n % 4 == 3,
            "who": (if person == 0 { "Unassigned".into() } else { format!("Person {person}") }),
            "whoId": (person > 0).then(|| format!("id-{person}")),
            "priority": (["High", "Medium", "Low"][n % 3]),
            "priorityId": format!("{}", n % 3),
            "priorityRank": n % 3,
            "labels": [format!("area-{}", n % 5)],
            "body": null,
        })
    });
    let rows = serde_json::from_value(rows.collect()).unwrap();
    crate::live::jira_for("example.atlassian.net:me", rows).unwrap()
}

fn report(name: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    println!(
        "{name:<34} {:>6.2} ms  ({:.2}–{:.2}, {} runs)",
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

fn open(cx: &mut TestAppContext) -> (Entity<Desk>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| settings::start(Default::default(), WindowAppearance::Light, cx));
    let mut desk = None;
    let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
        let view = cx.new(|cx| {
            let session = Session::new(|| Err("offline"));
            Desk::pilot(w, cx, (session, Provider::Jira, page()))
        });
        desk = Some(view.clone());
        Root::new(view, w, cx)
    });
    let mut v = VisualTestContext::from_window(window.into(), cx);
    draw(&mut v);
    (desk.unwrap(), v)
}

#[gpui_kit::test]
#[ignore = "Takes real time. Run it alone"]
fn filter_timing(cx: &mut TestAppContext) {
    let (desk, mut v) = open(cx);
    report(
        "draw alone",
        (0..50).map(|_| milliseconds(|| draw(&mut v))).collect(),
    );
    let themes = [Theme::Dark, Theme::Light];
    let times = themes.iter().cycle().take(50).map(|theme| {
        milliseconds(|| {
            v.update(|_, cx| settings::change(cx, |c| c.theme = *theme));
            draw(&mut v)
        })
    });
    report("theme change and its frame", times.collect());
    let sizes = [TextSize::Large, TextSize::Small, TextSize::Medium];
    let times = sizes.iter().cycle().take(51).map(|size| {
        milliseconds(|| {
            v.update(|_, cx| settings::change(cx, |c| c.text = *size));
            draw(&mut v)
        })
    });
    report("text size change and its frame", times.collect());
    v.simulate_keystrokes("/");
    let keys = ["r", "e", "g", "i", "o", "n"];
    let mut rows = vec![];
    let mut frames = vec![];
    for _ in 0..10 {
        for key in keys {
            rows.push(milliseconds(|| v.simulate_keystrokes(key)));
            frames.push(milliseconds(|| draw(&mut v)));
        }
        assert_eq!(v.update(|_, cx| desk.read(cx).rows.len()), 1000);
        v.simulate_keystrokes("secondary-a backspace");
        draw(&mut v);
    }
    report("search keystroke to rows", rows);
    report("search keystroke, its frame", frames);
    let blocked = Choice::Name("Blocked".into());
    let person = Choice::Name("Person 3".into());
    let mut rows = vec![];
    let mut frames = vec![];
    let both = [(Facet::Status, blocked), (Facet::Assignee, person)];
    for (facet, choice) in both.iter().cycle().take(40).cloned() {
        rows.push(milliseconds(|| {
            desk.update(&mut v, |desk, cx| desk.toggle_filter(facet, choice, cx));
        }));
        frames.push(milliseconds(|| draw(&mut v)));
    }
    assert_eq!(v.update(|_, cx| desk.read(cx).rows.len()), 1000);
    report("filter change to rows", rows);
    report("filter change, its frame", frames);
    v.simulate_keystrokes("escape");
    let mut rows = vec![];
    let mut frames = vec![];
    for by in [SortBy::Title, SortBy::Assignee, SortBy::Priority, SortBy::Provider].repeat(10) {
        rows.push(milliseconds(|| {
            desk.update(&mut v, |desk, cx| desk.arrange(|a| a.sort.by = by, cx));
        }));
        frames.push(milliseconds(|| draw(&mut v)));
    }
    report("sort change to rows", rows);
    report("sort change, its frame", frames);
    v.simulate_keystrokes("f");
    draw(&mut v);
    report(
        "draw, filter menu open",
        (0..50).map(|_| milliseconds(|| draw(&mut v))).collect(),
    );
    v.simulate_keystrokes("escape");
    let mut page = page();
    page.search("region".into());
    report(
        "rows, searching",
        (0..200).map(|_| milliseconds(|| drop(page.rows()))).collect(),
    );
    page.clear_search();
    report(
        "rows, whole tree",
        (0..200).map(|_| milliseconds(|| drop(page.rows()))).collect(),
    );
}
