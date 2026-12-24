//! Times the list of commands over a tree of 5,000 issues. Run it by name, on its own.

use crate::{
    account_window::harness::App,
    palette::{self, is_open},
};
use gpui_kit::TestAppContext;
use serde_json::json;
use std::time::Instant;

fn report(name: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let (first, last) = (times[0], times[times.len() - 1]);
    println!(
        "{name:<44} {:>6.2} ms  ({first:.2}–{last:.2}, {} runs)",
        times[times.len() / 2],
        times.len()
    );
}

fn milliseconds(act: impl FnOnce()) -> f64 {
    let start = Instant::now();
    act();
    start.elapsed().as_secs_f64() * 1000.
}

/// One frame, without the time it takes to describe it to a test.
fn draw(app: &mut App) {
    app.v.run_until_parked();
    app.v.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
}

#[gpui_kit::test]
#[ignore = "Takes real time. Run it alone"]
fn palette_timing(cx: &mut TestAppContext) {
    let mut app = App::answered(cx, Box::new(|_, root, rows| {
        if root != "TEAM-10" {
            return Ok(());
        }
        rows.extend((100..5100).map(|n| {
            json!({
                "id": n.to_string(), "key": format!("TEAM-{n}"),
                "parent": if n < 110 { "TEAM-10".into() } else { format!("TEAM-{}", n / 10 + 89) },
                "title": format!("Investigate queue saturation in region {}", n * 7919 % 5000),
                "status": (["Open", "Active", "Blocked", "Done"][n % 4]), "done": n % 4 == 3,
                "who": format!("Person {}", n % 40), "whoId": format!("id-{}", n % 40),
                "priority": (["High", "Medium", "Low"][n % 3]), "priorityRank": n % 3,
                "labels": [format!("area-{}", n % 60)], "body": null,
            })
        }));
        Ok(())
    }));
    app.press("r");
    let toggle = |app: &mut App| app.v.update(|w, cx| palette::toggle(w, cx));
    let mut opens = vec![];
    let mut firsts = vec![];
    let mut frames = vec![];
    for _ in 0..30 {
        opens.push(milliseconds(|| toggle(&mut app)));
        frames.push(milliseconds(|| draw(&mut app)));
        assert!(app.v.update(|_, cx| is_open(cx)));
        firsts.push(milliseconds(|| app.v.simulate_input("t")));
        draw(&mut app);
        toggle(&mut app);
        draw(&mut app);
    }
    report("open", opens);
    report("open, its frame", frames);
    report("first keystroke", firsts);
    toggle(&mut app);
    draw(&mut app);
    for (name, text) in [
        ("key", "team-31"),
        ("words", "sat reg 42"),
        ("common letters", "eaion"),
        ("no match", "zzzz"),
    ] {
        let mut keys = vec![];
        let mut frames = vec![];
        for _ in 0..8 {
            for letter in text.split("") {
                if letter.is_empty() {
                    continue;
                }
                keys.push(milliseconds(|| app.v.simulate_input(letter)));
                frames.push(milliseconds(|| draw(&mut app)));
            }
            app.v.simulate_keystrokes("secondary-a backspace");
            draw(&mut app);
        }
        report(&format!("keystroke, {name}"), keys);
        report(&format!("keystroke, {name}, its frame"), frames);
    }
    let moves = (0..30).map(|_| {
        milliseconds(|| {
            app.v.simulate_keystrokes("down");
            draw(&mut app);
        })
    });
    report("next result and its frame", moves.collect());
    toggle(&mut app);
    draw(&mut app);
    // What a change to the tree adds for the save that follows it.
    let marks = (0..50).map(|_| milliseconds(|| drop(app.desk(|desk, _, _| desk.mark()))));
    report("notice a changed tab", marks.collect());
    let sights = (0..50).map(|_| milliseconds(|| drop(app.desk(|desk, _, _| desk.sights()))));
    report("hand the tabs to the save", sights.collect());
}
