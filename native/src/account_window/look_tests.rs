//! Looks at every screen in every theme, at both ends of the window and text sizes.

use super::{
    Action, Screen,
    harness::{ANSWER, App, COMMENTED, DESCRIBED, DESCRIPTION, LIST, ONLINE, SAVED},
    importing,
    leaving::Leaving,
};
use crate::{
    accounts::OFFLINE,
    fields::{Choices, Current, FieldProblem, Status, Transition},
    live::Check,
    model::{Facet, Person},
    painted::{self, Frame, SMALLEST, USUAL, contrast, frame, over},
    settings::{self, Palette, TextSize, Theme},
    texts::TextProblem,
};
use gpui_kit::{
    AppContext, Bounds, ClipboardItem, Modifiers, Pixels, ScrollDelta, ScrollEvent, Size, VisualTestContext, WindowAppearance, base::Root, point, px,
};
use serde_json::{Value, json};

const LONG: &str = "Hafenliegeplatzverwaltungsvereinbarkeitsprüfung für die Wiederinbetriebnahme der Containerumschlaganlagen nach dem Hochwasserschutzausbau";
const MESSAGE: &str = "Der gespeicherte Arbeitsbereich konnte nicht aktualisiert werden, weil ein anderes Fenster ihn gerade verändert hat. Bitte öffnen Sie die Kontenübersicht erneut, bevor Sie speichern.";

fn rows() -> Vec<Value> {
    let row = |n: u64, parent: u64, title: &str, status: &str, rank: Option<u64>| {
        json!({
            "id": n.to_string(), "key": key(n), "parent": (parent > 0).then(|| key(parent)),
            "title": title, "body": format!("{LONG}. {LONG}. {LONG}. {LONG}. {LONG}."),
            "status": status, "done": status == "Done", "who": "Aleksandra Wiśniewska-Kowalczyk-Brzęczyszczykiewicz",
            "whoId": (n < 30).then_some("id-alpha"),
            "priority": rank.map(|_| "Außerordentlich hoch"), "priorityRank": rank,
            "labels": ["backend", LONG],
        })
    };
    let mut rows = vec![
        row(10, 0, "Harbor release", "Active", Some(1)),
        row(11, 10, LONG, "Active", Some(1)),
        row(12, 11, "Reserve", "Blocked", Some(0)),
        row(13, 11, "Import", "Done", None),
        row(14, 10, "Lantern", "Zur Überprüfung freigegeben", None),
    ];
    for n in 15..40 {
        rows.push(row(n, 14, "Crew notes", "To Do", Some(2)));
    }
    rows[1]["links"] = json!([{"id": "900", "key": "FAR-1", "title": LONG, "status": "Active",
        "direction": "outward", "label": "wird blockiert durch"}]);
    rows
}
fn key(n: u64) -> String {
    match n {
        11 => "INTERNATIONALIZATIONPLATFORM-1048576".into(),
        n => format!("TEAM-{n}"),
    }
}

fn answer(change: impl Fn(&mut Vec<Value>) -> Check<()> + 'static) {
    ANSWER.set(Box::new(move |_, root, answer| {
        if root != "TEAM-10" {
            return Ok(());
        }
        *answer = rows();
        change(answer)
    }));
}

/// Shows every screen of the app to `see`, by name.
fn tour(see: impl Fn(&mut App, &str)) {
    painted::run(|cx| {
        cx.update(|cx| cx.set_reduce_motion(true));
        let mut app = App::new(cx);
        answer(|_| Ok(()));
        see(&mut app, "accounts");
        app.press("secondary-k");
        see(&mut app, "commands-accounts");
        app.press("escape");
        for (jira, name) in [(false, "github-form"), (true, "jira-form")] {
            app.act(Action::Add(jira));
            see(&mut app, name);
            app.update(|s, _, _| s.problem = Some(MESSAGE));
            see(&mut app, &format!("{name}-problem"));
            app.act(Action::Cancel);
        }
        app.act(Action::Remove(0));
        see(&mut app, "disconnect");
        app.act(Action::Cancel);
        app.update(|s, _, _| s.screen = Screen::SaveFailed);
        see(&mut app, "account-not-saved");
        app.update(|s, _, _| s.screen = Screen::List);
        app.act(Action::Tasks);
        app.press("down");
        see(&mut app, "all-tasks");
        app.act(Action::Cancel);
        app.act(Action::Resume);
        app.shown();
        app.allow_edits();
        app.press("r home down");
        see(&mut app, "tree");
        app.v
            .simulate_mouse_move(point(px(300.), px(250.)), None, Modifiers::default());
        see(&mut app, "tree-pointer");
        app.press("secondary-k");
        see(&mut app, "commands");
        app.press("down down down enter");
        assert!(app.shown().contains("Back isn’t available now."));
        see(&mut app, "commands-blocked");
        app.press("secondary-a backspace");
        app.v.simulate_input("container");
        app.press("down down");
        see(&mut app, "commands-found");
        app.press("up up secondary-a backspace r");
        see(&mut app, "commands-many");
        app.press("z z z");
        see(&mut app, "commands-no-match");
        app.press("escape enter");
        see(&mut app, "tree-details");
        app.press("f");
        see(&mut app, "filters");
        app.press("down space down space down space down");
        assert!(app.shown().contains("can't be checked for"));
        see(&mut app, "filters-chosen");
        app.press("secondary-,");
        see(&mut app, "settings-and-menu");
        app.press("escape");
        assert!(app.screen().named("Dialog", "Settings").is_none());
        app.press("escape");
        see(&mut app, "tree-filtered");
        app.press("r t");
        see(&mut app, "sort-usual");
        app.press("down down down space");
        see(&mut app, "sort");
        // Without ranks nobody can tell which priority is higher.
        answer(|rows| {
            rows.iter_mut()
                .for_each(|row| row["priorityRank"] = Value::Null);
            Ok(())
        });
        app.press("escape secondary-r t");
        assert!(app.shown().contains("not in use"));
        see(&mut app, "sort-off");
        answer(|_| Err(OFFLINE));
        app.press("escape secondary-r");
        assert!(app.shown().contains("Canopy can't reach Jira."));
        see(&mut app, "tree-offline");
        answer(|_| Ok(()));
        app.press("secondary-r / z z z");
        see(&mut app, "no-match");
        app.press("escape r");
        see(&mut app, "tree-again");
        app.press("home g down enter");
        see(&mut app, "graph");
        app.press("pagedown pagedown pagedown pagedown");
        see(&mut app, "graph-end");
        app.press("g h");
        see(&mut app, "help");
        app.press("h n down");
        see(&mut app, "tasks");
        app.press("n");
        app.press("b");
        see(&mut app, "roots");
        app.press("escape");
        app.act(Action::NameView);
        app.update(|s, _, _| s.problem = Some(MESSAGE));
        see(&mut app, "naming");
        app.act(Action::CancelView);
        app.update(|s, _, _| s.problem = None);
        app.v
            .simulate_click(point(px(300.), px(250.)), Modifiers::default());
        app.press("home down e");
        see(&mut app, "edit-permission");
        app.press("enter e");
        see(&mut app, "edit");
        app.press("secondary-k down");
        see(&mut app, "commands-edit");
        app.press("escape");
        app.press("x");
        app.press("escape");
        see(&mut app, "edit-discard");
        app.press("escape");
        app.update(|s, _, _| s.leaving = Some(Leaving::Asking));
        see(&mut app, "leaving");
        for (leaving, name) in [
            (Leaving::SaveFailed(MESSAGE), "leaving-problem"),
            (Leaving::Waiting, "leaving-waiting"),
            (Leaving::SavingTrees, "leaving-trees"),
            (Leaving::Approved, "leaving-last"),
        ] {
            app.update(|s, _, _| s.leaving = Some(leaving));
            see(&mut app, name);
        }
        app.update(|s, _, _| s.leaving = None);
        app.press("secondary-,");
        see(&mut app, "settings");
        // A folder in the way of the file makes saving fail.
        let _ = std::fs::remove_file(app.profile.settings());
        std::fs::create_dir(app.profile.settings()).unwrap();
        app.v
            .update(|_, cx| settings::change(cx, |c| c.palette = Palette::Ocean));
        app.press("shift-tab shift-tab");
        see(&mut app, "settings-problem");
    });
}

/// Shows every screen of an import to `see`, by name.
fn import_tour(see: impl Fn(&mut App, &str)) {
    painted::run(|cx| {
        cx.update(|cx| cx.set_reduce_motion(true));
        importing::tests::tour(&mut App::new(cx), &see);
    });
}

/// What the provider offers for the issue with the long names, 30 at a time.
/// A GitHub tree that could only be read in part.
fn partial_tour(see: impl Fn(&mut App, &str)) {
    painted::run(|cx| {
        cx.update(|cx| cx.set_reduce_motion(true));
        let mut app = App::new(cx);
        app.act(Action::Resume);
        app.shown();
        let [some, many] = crate::live::marked();
        for (page, name) in [(some, "partial"), (many, "partial-many")] {
            app.desk(|desk, _, cx| desk.show_page(page, cx));
            app.press("home");
            see(&mut app, name);
            app.press("n");
            see(&mut app, &format!("{name}-tasks"));
            app.press("escape");
        }
        app.press("home down left");
        see(&mut app, "partial-folded");
        app.press("right");
        app.press("home down down down down down enter");
        see(&mut app, "partial-details");
        app.press("g");
        see(&mut app, "graph-partial");
    });
}

fn choices(field: Facet, query: &str) -> Choices {
    let choice = |id: String, name: &str| crate::fields::Choice {
        id,
        name: name.into(),
        done: None,
        transition: None,
    };
    let step = |name: &str, step: &str, needs_fields| crate::fields::Choice {
        done: Some(false),
        transition: Some(Transition { id: step.into(), name: step.into(), needs_fields }),
        ..choice(name.into(), name)
    };
    let people = ["Aleksandra Nowak", "Noor Haddad", LONG, "Sam Okafor", "Yusuf Aydın"];
    let labels = ["design", "docs", "frontend", "infrastructure", LONG];
    let (current, mut choices) = match field {
        Facet::Status => (
            Current::Status(Status { id: "Active".into(), name: "Active".into(), done: false }),
            vec![
                step("Zur Überprüfung freigegeben", "Freigeben", false),
                step("Done", "Finish", false),
                step("Done", "Skip the review", false),
                step("Duplicate", "Mark as duplicate", true),
                step(LONG, "Weiterleiten", false),
            ],
        ),
        Facet::Priority => (Current::Priority(None), vec![choice("1".into(), "High")]),
        Facet::Assignee => {
            let sam = Person { id: "Sam Okafor".into(), name: "Sam Okafor".into() };
            let people = people.map(|name| choice(name.into(), name));
            (Current::Assignees(vec![sam]), people.into())
        }
        Facet::Label => (
            Current::Labels(vec!["backend".into(), LONG.into()]),
            labels.map(|name| choice(name.into(), name)).into(),
        ),
    };
    let query = query.to_lowercase();
    choices.retain(|choice| choice.name.to_lowercase().contains(&query));
    let more = matches!(field, Facet::Assignee | Facet::Label) && query.is_empty();
    Choices { current, choices, next: more.then_some(30) }
}

fn choose(app: &mut App, command: &str) {
    app.press("secondary-k");
    app.v.simulate_input(command);
    app.press("enter");
}

/// Shows the cards that change one field to `see`, by name.
fn field_tour(see: impl Fn(&mut App, &str)) {
    painted::run(|cx| {
        cx.update(|cx| cx.set_reduce_motion(true));
        let mut app = App::new(cx);
        answer(|rows| {
            rows[1]["whoId"] = rows[1]["who"].clone();
            Ok(())
        });
        LIST.set(Box::new(|_, field, query, _| Ok(choices(field, query))));
        app.act(Action::Resume);
        app.shown();
        app.allow_edits();
        app.press("r home down enter");
        if !app.shown().contains("Change status") {
            app.press("enter");
        }
        see(&mut app, "field-buttons");
        choose(&mut app, "assign to me");
        assert!(app.shown().contains("Enable and assign"));
        see(&mut app, "field-permission-assign");
        app.press("escape");
        choose(&mut app, "change status");
        see(&mut app, "field-permission");
        app.press("enter");
        see(&mut app, "field-status");
        app.press("down down down down down enter");
        assert!(app.shown().contains("Duplicate isn’t available here."));
        see(&mut app, "field-status-blocked");
        app.press("shift-tab");
        app.press("z z z");
        see(&mut app, "field-no-match");
        app.press("escape");
        choose(&mut app, "change assignee");
        see(&mut app, "field-people");
        app.v.simulate_input("no");
        app.v.executor().advance_clock(std::time::Duration::from_secs(1));
        app.press("down down");
        see(&mut app, "field-people-found");
        for (problem, name) in [
            (FieldProblem::Retry, "field-retry"),
            (FieldProblem::Unknown, "field-unconfirmed"),
            (FieldProblem::Refused, "field-refused"),
            (
                FieldProblem::OldAssigneeLeft {
                    old: Person { id: "Sam Okafor".into(), name: "Sam Okafor".into() },
                    new: Person { id: LONG.into(), name: LONG.into() },
                },
                "field-half-done",
            ),
            (FieldProblem::SeveralAssignees(vec![]), "field-several"),
        ] {
            let closes = ["field-half-done", "field-several"].contains(&name);
            let problem = std::cell::RefCell::new(Some(problem));
            SAVED.set(Box::new(move |_| {
                let person = |name: &str| Person { id: name.into(), name: name.into() };
                Err(match problem.take().unwrap() {
                    FieldProblem::SeveralAssignees(_) => FieldProblem::SeveralAssignees(vec![
                        person("Noor Haddad"),
                        person(LONG),
                    ]),
                    other => other,
                })
            }));
            app.press("down down enter");
            see(&mut app, name);
            app.press("escape");
            if name == "field-unconfirmed" {
                see(&mut app, "field-discard");
            }
            if !closes {
                app.press("enter");
                app.press("escape enter");
            }
            if name != "field-several" {
                choose(&mut app, "change assignee");
            }
        }
        choose(&mut app, "change labels");
        see(&mut app, "field-labels");
        app.press("down space down down space");
        see(&mut app, "field-labels-chosen");
        app.press("escape");
        see(&mut app, "field-labels-discard");
        app.press("enter");
        LIST.set(Box::new(|_, _, _, _| Err(OFFLINE)));
        choose(&mut app, "change priority");
        see(&mut app, "field-error");
    });
}

const NOTE: &str = "The lanterns arrived this morning.\n\nTwo are cracked, so I asked the supplier to replace them before Friday. The rest are on pier 4.";

/// Shows the cards for comments and descriptions to `see`, by name.
fn writing_tour(see: impl Fn(&mut App, &str)) {
    painted::run(|cx| {
        cx.update(|cx| cx.set_reduce_motion(true));
        let mut app = App::new(cx);
        answer(|_| Ok(()));
        DESCRIPTION.set(|| Ok(Some(NOTE.into())));
        app.act(Action::Resume);
        app.shown();
        app.allow_edits();
        app.press("r home down enter");
        if !app.shown().contains("Add comment") {
            app.press("enter");
        }
        see(&mut app, "writing-buttons");
        let wait = |app: &mut App| {
            app.v.executor().advance_clock(std::time::Duration::from_secs(1));
            app.shown()
        };
        choose(&mut app, "add comment");
        see(&mut app, "writing-permission");
        app.press("enter");
        see(&mut app, "writing-empty");
        app.press("secondary-enter");
        see(&mut app, "writing-nothing");
        app.v.simulate_input(NOTE);
        assert!(wait(&mut app).contains("Draft saved on this computer."));
        see(&mut app, "writing-comment");
        app.press("escape");
        assert!(app.shown().contains("Continue comment"));
        see(&mut app, "writing-kept");
        choose(&mut app, "continue comment");
        COMMENTED.set(Box::new(|text| {
            Err(match text {
                Some(_) => TextProblem::Unknown,
                None => TextProblem::Unchecked(OFFLINE),
            })
        }));
        app.press("secondary-enter");
        assert!(app.shown().contains("may have been added already"));
        see(&mut app, "writing-unknown");
        app.press("enter");
        see(&mut app, "writing-unchecked");
        choose(&mut app, "discard draft");
        assert!(app.shown().contains("Discard this draft?"));
        see(&mut app, "writing-unknown-discard");
        app.press("enter");

        choose(&mut app, "add comment");
        let text = format!("{LONG} ").repeat(400);
        app.v.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
        app.press("secondary-v");
        assert!(wait(&mut app).contains("too long"));
        see(&mut app, "writing-long");
        app.press("escape");

        choose(&mut app, "edit description");
        assert!(app.shown().contains("The rest are on pier 4."));
        see(&mut app, "writing-description");
        app.press("secondary-a");
        app.v.simulate_input("All lanterns are here.");
        for (problem, name) in [
            ((|| TextProblem::Retry) as fn() -> _, "writing-retry"),
            (|| TextProblem::Refused, "writing-refused"),
            (|| TextProblem::Held(OFFLINE), "writing-held"),
            (|| TextProblem::Conflict(NOTE.repeat(12)), "writing-conflict"),
        ] {
            DESCRIBED.set(Box::new(move |_, _, _| Err(problem())));
            app.press("secondary-enter");
            see(&mut app, name);
        }
        app.press("escape");
        DESCRIPTION.set(|| Ok(None));
        let folder = app.profile.drafts().read_dir().unwrap().next().unwrap().unwrap().path();
        let drafts = folder.read_dir().unwrap().map(|file| file.unwrap().path());
        let drafts: Vec<_> = drafts.collect();
        for draft in &drafts {
            std::fs::write(draft, "{").unwrap();
        }
        choose(&mut app, "continue description");
        assert!(app.shown().contains("left it alone"));
        see(&mut app, "writing-damaged");
        app.press("escape");
        for draft in drafts {
            std::fs::remove_file(draft).unwrap();
        }
        choose(&mut app, "description");
        assert!(app.shown().contains("formatting that Canopy can't keep"));
        see(&mut app, "writing-formatted");
        app.press("escape");
        DESCRIPTION.set(|| Err(OFFLINE));
        choose(&mut app, "description");
        see(&mut app, "writing-unread");
        app.press("escape");
        choose(&mut app, "comment");
        use std::os::unix::fs::PermissionsExt;
        let allow = |mode| {
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap()
        };
        allow(0o500);
        app.v.simulate_input(NOTE);
        wait(&mut app);
        see(&mut app, "writing-unkept");
        app.press("escape");
        see(&mut app, "writing-unkept-discard");
        assert!(!app.v.simulate_close());
        assert!(app.shown().contains("Quit without your draft?"));
        see(&mut app, "writing-unkept-quit");
        allow(0o700);
    });
}

/// Opens the card that changes the title of the issue with the long names.
fn edit(app: &mut App) {
    app.press("home down e enter e");
}

fn resize(app: &mut App, size: Size<Pixels>, text: TextSize) {
    app.v.simulate_resize(size);
    app.v
        .update(|_, cx| settings::change(cx, |c| c.text = text));
    app.shown();
}

fn paint(app: &mut App, picture: Option<&str>) -> Frame {
    app.shown();
    let window = app.v.update(|w, _| w.window_handle());
    frame(window, &mut app.v, picture)
}

const LOOKS: [(Theme, Palette); 6] = [
    (Theme::Light, Palette::Default),
    (Theme::Dark, Palette::Default),
    (Theme::Light, Palette::Ocean),
    (Theme::Dark, Palette::Ocean),
    (Theme::Light, Palette::Forest),
    (Theme::Dark, Palette::Forest),
];

/// What is too faint in `frame`: text and icons under 4.5:1, and outlines of controls under 3:1.
fn faint(frame: &Frame) -> Vec<String> {
    let mut found = vec![];
    for mark in frame.visible() {
        let below = frame.under(mark.seen.center(), mark.order);
        let ratio = contrast(over(mark.color, below), below);
        // Controls that are off are drawn half as strong.
        let off = mark.color.a == 0.5
            && frame.boxes.iter().any(|b| {
                b.line.is_some_and(|line| line.a == 0.5)
                    && b.bounds.dilate(px(8.)).contains(&mark.seen.center())
            });
        if ratio < 4.5 && !off {
            found.push(format!("{ratio:.2} text at {:?}", mark.seen.center()));
        }
    }
    for b in &frame.boxes {
        let Some(line) = b.line else { continue };
        if line.a == 0.5 {
            continue;
        }
        // A line is drawn in pieces. Each has the control on one side and the page on the other.
        let middle = b.bounds.center();
        let ratio = [
            point(b.bounds.left() - px(1.5), middle.y),
            point(b.bounds.right() + px(1.5), middle.y),
            point(middle.x, b.bounds.top() - px(1.5)),
            point(middle.x, b.bounds.bottom() + px(1.5)),
        ]
        .map(|side| {
            let below = frame.under(side, b.order);
            contrast(over(line, below), below)
        })
        .into_iter()
        .fold(1., f32::max);
        if ratio < 3. {
            found.push(format!("{ratio:.2} outline of {:?}", b.bounds));
        }
    }
    found.dedup_by_key(|text| text[..8].to_owned());
    found
}

type See<'a> = &'a dyn Fn(&mut App, &str);

#[test]
fn everything_stands_out_in_every_theme() {
    stands_out(|see| tour(see));
}

#[test]
fn an_import_stands_out_in_every_theme() {
    stands_out(|see| import_tour(see));
}

#[test]
fn changing_a_field_stands_out_in_every_theme() {
    stands_out(|see| field_tour(see));
}

#[test]
fn a_partial_tree_stands_out_in_every_theme() {
    stands_out(|see| partial_tour(see));
}

#[test]
fn writing_stands_out_in_every_theme() {
    stands_out(|see| writing_tour(see));
}

fn stands_out(tour: fn(See)) {
    let problems = std::cell::RefCell::new(vec![]);
    let seen = std::cell::Cell::new(0);
    tour(&|app, name| {
        for (theme, palette) in LOOKS {
            app.v.update(|_, cx| {
                settings::change(cx, |c| (c.theme, c.palette) = (theme, palette));
            });
            let frame = paint(app, None);
            assert!(frame.visible().count() > 10, "{name} is empty");
            seen.set(seen.get() + frame.visible().count());
            for problem in faint(&frame) {
                problems
                    .borrow_mut()
                    .push(format!("{name} {theme:?} {palette:?}: {problem}"));
            }
        }
    });
    let problems = problems.into_inner();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(seen.get() > 10_000);
}

/// The sample that opens without an account.
#[test]
fn the_sample_stands_out_and_fits_too() {
    painted::run(|cx| {
        cx.update(|cx| {
            gpui_kit::init(cx);
            settings::start(Default::default(), WindowAppearance::Light, cx);
        });
        let window = cx.open_window(USUAL, |w, cx| {
            let desk = cx.new(|cx| crate::desk::Desk::new(w, cx));
            Root::new(desk, w, cx)
        });
        let window = window.into();
        let mut v = VisualTestContext::from_window(window, cx);
        v.update(|w, _| w.activate_window());
        for keys in ["", "f", "escape g", "g h", "h n", "n secondary-shift-g", "enter", "e", "escape secondary-shift-j", "escape secondary-k", "z z z"] {
            for key in keys.split_whitespace() {
                v.simulate_keystrokes(key);
                v.run_until_parked();
            }
            for (theme, palette) in LOOKS {
                v.update(|_, cx| {
                    settings::change(cx, |c| (c.theme, c.palette) = (theme, palette));
                });
                v.run_until_parked();
                let faint = faint(&frame(window, &mut v, None));
                assert!(faint.is_empty(), "{keys} {theme:?} {palette:?}: {faint:?}");
            }
            for (size, text) in [(SMALLEST, TextSize::Large), (USUAL, TextSize::Medium)] {
                v.simulate_resize(size);
                v.update(|_, cx| settings::change(cx, |c| c.text = text));
                v.run_until_parked();
                let broken = broken(&frame(window, &mut v, None), false, |area| {
                    keys.contains('g') && area.right() == size.width
                });
                assert!(broken.is_empty(), "{keys} {size:?}: {broken:?}");
            }
        }
    });
}

/// Letters and icons that are cut, run into other text or leave the window.
///
/// Text that ends in "…" is whole here, so this can't tell where names are shortened.
///
/// Whole pages scroll up and down, and so do lists, so their first and last lines may be cut there.
/// The graph and the text of a field scroll sideways, so `sideways` areas may be cut there.
fn broken(frame: &Frame, page: bool, sideways: impl Fn(Bounds<Pixels>) -> bool) -> Vec<String> {
    let mut found = vec![];
    let slack = px(1.5);
    let marks: Vec<_> = frame.visible().collect();
    for (ix, mark) in marks.iter().enumerate() {
        let (whole, seen) = (mark.whole, mark.seen);
        let across = whole.left() < seen.left() - slack || whole.right() > seen.right() + slack;
        let down = whole.top() < seen.top() - slack || whole.bottom() > seen.bottom() + slack;
        let window = mark.area.origin == Default::default();
        if across && !sideways(mark.area) || down && window && !page {
            found.push(format!("cut at {:?} in {:?}", whole, mark.area));
        }
        for other in &marks[ix + 1..] {
            let both = mark.seen.intersect(&other.seen);
            let tall = mark.seen.size.height.min(other.seen.size.height);
            let wide = mark.seen.size.width.min(other.seen.size.width);
            // Letters such as "Yo" reach into each other a little.
            if both.size.width > px(2.).max(wide * 0.5) && both.size.height > tall * 0.5 {
                found.push(format!("overlap at {:?}", both.origin));
            }
        }
    }
    found.truncate(3);
    found
}

#[test]
fn no_letter_is_cut_or_covered_in_any_size() {
    fits(|see| tour(see));
}

#[test]
fn no_letter_of_an_import_is_cut_or_covered_in_any_size() {
    fits(|see| import_tour(see));
}

#[test]
fn no_letter_of_a_changed_field_is_cut_or_covered_in_any_size() {
    fits(|see| field_tour(see));
}

#[test]
fn no_letter_of_a_partial_tree_is_cut_or_covered_in_any_size() {
    fits(|see| partial_tour(see));
}

#[test]
fn no_letter_of_a_text_is_cut_or_covered_in_any_size() {
    fits(|see| writing_tour(see));
}

fn fits(tour: fn(See)) {
    let problems = std::cell::RefCell::new(vec![]);
    tour(&|app, name| {
        for size in [SMALLEST, USUAL] {
            for text in [TextSize::Small, TextSize::Medium, TextSize::Large] {
                resize(app, size, text);
                let frame = paint(app, None);
                let page = app.update(|s, _, _| s.tree.is_none() || s.leaving.is_some());
                for problem in broken(&frame, page, |area| match name {
                    "edit" | "commands-edit" => area.size.height < px(24.),
                    "graph" | "graph-end" | "graph-partial" => area.right() == size.width || area.left() == px(0.),
                    _ => false,
                }) {
                    problems
                        .borrow_mut()
                        .push(format!("{name} {:?} {text:?}: {problem}", size.width));
                }
            }
        }
        resize(app, USUAL, TextSize::Medium);
    });
    let problems = problems.into_inner();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn settings_and_commands_put_an_open_menu_away() {
    painted::run(|cx| {
        let mut app = App::new(cx);
        answer(|_| Ok(()));
        app.act(Action::Resume);
        resize(&mut app, SMALLEST, TextSize::Medium);
        let tree = paint(&mut app, None);
        let mut over = |menu: &str, keys: &str| {
            app.press(menu);
            app.press(keys);
            let frame = paint(&mut app, None);
            app.press("escape");
            app.press("escape");
            let places: Vec<_> = frame.visible().map(|mark| mark.whole).collect();
            places
        };
        let alone = over("", "secondary-,");
        assert!(alone.len() > 10);
        // Beside it there would be no room for the tree.
        assert!(tree.visible().all(|mark| !alone.contains(&mark.whole)));
        for menu in ["f", "t", "b"] {
            assert_eq!(over(menu, "secondary-,"), alone, "{menu}");
        }
        // The list of commands covers less, but a menu would be in front of it.
        let alone = over("", "secondary-k");
        for menu in ["f", "t", "b"] {
            assert_eq!(over(menu, "secondary-k"), alone, "{menu}");
        }
    });
}

#[test]
fn a_card_taller_than_the_window_scrolls_to_its_top() {
    painted::run(|cx| {
        let mut app = App::new(cx);
        answer(|_| Ok(()));
        app.act(Action::Resume);
        app.shown();
        app.allow_edits();
        resize(&mut app, SMALLEST, TextSize::Large);
        edit(&mut app);
        app.update(|s, _, _| s.problem = Some(MESSAGE));
        let bar = paint(&mut app, None);
        app.v.simulate_event(ScrollEvent {
            position: point(px(300.), px(250.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(2000.))),
            ..Default::default()
        });
        let frame = paint(&mut app, None);
        assert_ne!(bar.marks.len(), 0);
        let card = frame
            .visible()
            .filter(|mark| mark.area.origin.y > px(0.) && mark.area.right() == SMALLEST.width);
        let (top, area) = card
            .map(|mark| (mark.whole.top(), mark.area.top()))
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap())
            .unwrap();
        assert!(top - area > px(18.), "{top:?} is too close to {area:?}");
    });
}

#[test]
fn only_a_real_warning_has_the_color_of_one() {
    painted::run(|cx| {
        let mut app = App::new(cx);
        answer(|_| Ok(()));
        app.act(Action::Resume);
        app.shown();
        let warning = app.v.update(|_, cx| gpui_kit::rgb(crate::look::look(cx).warning));
        let mut warns = |notice| {
            app.desk(|desk, _, cx| desk.announce("TEAM-10", notice, cx));
            assert!(app.shown().contains(notice));
            let frame = paint(&mut app, None);
            frame.visible().any(|mark| mark.color == warning.into())
        };
        assert!(warns(crate::desk::freshness::FAILED));
        assert!(!warns(crate::desk::freshness::CHANGED));
        assert!(!warns(crate::desk::freshness::UNCHANGED));
    });
}

/// The lines of dashes that are whole in `frame`, by how many dashes they have.
fn lines(frame: &Frame) -> std::collections::BTreeMap<i32, usize> {
    let mut lines = std::collections::BTreeMap::new();
    let dashes = frame.visible().filter(|mark| {
        let size = mark.whole.size;
        mark.seen.size.height == size.height && size.height < px(3.) && size.width > px(7.)
    });
    for dash in dashes {
        *lines.entry(f32::from(dash.whole.top()) as i32).or_default() += 1;
    }
    lines
}

#[test]
fn page_keys_show_every_line_of_a_description() {
    const LINES: usize = 25;
    painted::run(|cx| {
        let mut app = App::new(cx);
        answer(|rows| {
            let body = (1..=LINES).map(|n| "— ".repeat(n)).collect::<Vec<_>>();
            rows[1]["body"] = body.join("\n").into();
            rows[1]["labels"] = json!([]);
            Ok(())
        });
        app.act(Action::Resume);
        app.shown();
        for (size, text, online) in [
            (SMALLEST, TextSize::Large, true),
            (SMALLEST, TextSize::Small, true),
            (USUAL, TextSize::Large, true),
            (SMALLEST, TextSize::Large, false),
        ] {
            resize(&mut app, size, text);
            ONLINE.set(online);
            app.update(|s, w, cx| s.tick(w, cx));
            assert_eq!(app.shown().contains("You're offline."), !online);
            for graph in [false, true] {
                app.press("r home down enter");
                if graph {
                    app.press("g");
                }
                for key in ["pagedown", "pageup"] {
                    let mut seen = std::collections::BTreeSet::new();
                    let places = |frame: &Frame| -> Vec<_> {
                        frame.visible().map(|mark| mark.whole).collect()
                    };
                    let mut now = paint(&mut app, None);
                    loop {
                        seen.extend(lines(&now).into_values());
                        app.press(key);
                        let next = paint(&mut app, None);
                        if places(&next) == places(&now) {
                            break;
                        }
                        now = next;
                    }
                    let missing: Vec<_> = (1..=LINES).filter(|n| !seen.contains(n)).collect();
                    assert!(missing.is_empty(), "{key} {size:?} {text:?} {online} {graph}: {missing:?}");
                }
                if graph {
                    app.press("g");
                }
                app.press("escape");
            }
        }
    });
}

/// Saves pictures of every screen in the folder `CANOPY_PICTURES` names, or of an import, a
/// changed field, a text or a partial tree if `CANOPY_TOUR` is `import`, `fields`, `writing` or
/// `partial`.
#[test]
#[ignore = "Saves pictures for people to look at"]
fn pictures() {
    let folder = std::env::var("CANOPY_PICTURES").expect("CANOPY_PICTURES names a folder");
    let paint = |app: &mut App, name: &str, picture: String| {
        // A window of another size keeps how far the details have scrolled, not their end.
        if name == "graph-end" {
            app.press(&["pagedown"; 12].join(" "));
        }
        paint(app, Some(&format!("{folder}/{name}-{picture}.png")));
    };
    let see = |app: &mut App, name: &str| {
        for (size, width) in [(USUAL, "1000"), (SMALLEST, "640")] {
            for (theme, title) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
                app.v
                    .update(|_, cx| settings::change(cx, |c| c.theme = theme));
                resize(app, size, TextSize::Medium);
                paint(app, name, format!("{title}-{width}"));
            }
        }
        resize(app, SMALLEST, TextSize::Large);
        paint(app, name, "large-640".into());
        resize(app, USUAL, TextSize::Medium);
    };
    match std::env::var("CANOPY_TOUR").as_deref() {
        Ok("import") => import_tour(see),
        Ok("fields") => field_tour(see),
        Ok("writing") => writing_tour(see),
        Ok("partial") => partial_tour(see),
        _ => tour(see),
    }
}
