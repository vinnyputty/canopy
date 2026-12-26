use super::{Desk, Menu};
use crate::{
    account_window::harness::{ANSWER, App, Screen, issue},
    model::{
        Arrangement, Choice, Completeness, Connection, Facet, Identity, Issue, Link, Page, Project,
        Provider, SortBy,
    },
    painted,
    settings::{self, TextSize},
};
use gpui_kit::{
    AppContext, Bounds, Pixels, TestAppContext, VisualTestContext, base, point,
    px, size,
};
use serde_json::{Value, json};

/// ```text
/// 10 Harbor release     In Progress  alpha  High
///   11 Berth plan       In Progress  Sam    High     backend
///     12 Reserve        Blocked      alpha  Highest  tides
///     13 Import         Done         Jo     Low      backend
///   14 Lantern          Done
///     15 Replace lamp   To Do        Jo     Medium
///   16 Crew notes       To Do               Low
/// ```
fn harbor() -> Vec<Value> {
    let row = |n: u64, parent: u64, title: &str, status: &str, who: &str, rank: Option<u64>| {
        let names = ["Highest", "High", "Medium", "Low"];
        json!({
            "id": n.to_string(), "key": format!("TEAM-{n}"),
            "parent": (parent > 0).then(|| format!("TEAM-{parent}")),
            "title": title, "body": null,
            "status": status, "statusId": status, "done": status == "Done",
            "who": if who.is_empty() { "Unassigned" } else { who },
            "whoId": (!who.is_empty()).then(|| format!("id-{who}")),
            "priority": rank.map(|rank| names[rank as usize]),
            "priorityId": rank, "priorityRank": rank,
            "labels": match n { 11 | 13 => vec!["backend"], 12 => vec!["tides"], _ => vec![] },
        })
    };
    let mut rows = vec![
        row(10, 0, "Harbor release", "In Progress", "alpha", Some(1)),
        row(11, 10, "Berth plan", "In Progress", "Sam", Some(1)),
        row(12, 11, "Reserve", "Blocked", "alpha", Some(0)),
        row(13, 11, "Import", "Done", "Jo", Some(3)),
        row(14, 10, "Lantern", "Done", "", None),
        row(15, 14, "Replace lamp", "To Do", "Jo", Some(2)),
        row(16, 10, "Crew notes", "To Do", "", Some(3)),
    ];
    for row in &mut rows {
        row["priorityId"] = json!(row["priorityId"].as_u64().map(|id| id.to_string()));
    }
    rows
}

fn answer(change: impl Fn(&mut Vec<Value>) + 'static) {
    ANSWER.set(Box::new(move |_, root, rows| {
        if root == "TEAM-10" {
            *rows = harbor();
            change(rows);
        }
        Ok(())
    }));
}

/// A tab with the tree above, nothing narrowed.
fn harbor_app(cx: &mut TestAppContext) -> App {
    let mut app = App::answered(
        cx,
        Box::new(|_, root, rows| {
            if root == "TEAM-10" {
                *rows = harbor();
            }
            Ok(())
        }),
    );
    app.press("r home");
    assert_eq!(app.keys(), [10, 11, 12, 13, 14, 15, 16]);
    app
}

impl App {
    fn keys(&mut self) -> Vec<u32> {
        self.desk(|desk, _, _| {
            let rows = desk.rows.iter().map(|row| desk.page.issue(row.id).key);
            rows.map(|key| key[5..].parse().unwrap()).collect()
        })
    }
    fn keys_shown(&mut self) -> usize {
        self.desk(|desk, _, _| desk.rows.iter().filter(|row| row.relation.is_none()).count())
    }
    fn matches(&mut self) -> usize {
        self.desk(|desk, _, _| desk.rows.iter().filter(|row| row.matched).count())
    }
    fn chosen(&mut self) -> Arrangement {
        self.desk(|desk, _, _| desk.page.arrangement.clone())
    }
    fn toggle(&mut self, facet: Facet, choice: Choice) {
        self.desk(|desk, _, cx| desk.toggle_filter(facet, choice, cx));
    }
    fn refresh_tree(&mut self) {
        self.v.simulate_keystrokes("secondary-r");
        self.v.run_until_parked();
    }
}

fn named(name: &str) -> Choice {
    Choice::Name(name.into())
}

const TREE: &str = "TEAM-10 ";

#[gpui_kit::test]
fn the_filter_menu_works_by_keyboard_and_gives_the_focus_back(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    let start = app.screen();
    let before = start.focused().to_owned();
    assert!(before.contains(TREE), "{before}");
    assert_eq!(start.get("Button", "Filters, none active")["expanded"], false);

    let open = app.press("f");
    assert_eq!(open.focused(), "Find a filter");
    assert_eq!(open.get("Button", "Filters, none active")["expanded"], true);
    assert_eq!(
        open.with_role("CheckBox"),
        [
            "Assigned to me",
            "Assignee: Unassigned",
            "Assignee: alpha",
            "Assignee: Jo",
            "Assignee: Sam",
            "Status: Blocked",
            "Status: Done",
            "Status: In Progress",
            "Status: To Do",
            "Priority: Highest",
            "Priority: High",
            "Priority: Medium",
            "Priority: Low",
            "Priority: No priority",
            "Label: backend",
            "Label: tides",
        ]
    );
    assert_eq!(app.press("down").focused(), "Assigned to me");
    let on = app.press("space");
    assert_eq!(on.focused(), "Assigned to me");
    assert_eq!(on.get("CheckBox", "Assigned to me")["toggled"], "True");
    assert_eq!(app.keys(), [10, 11, 12]);
    assert_eq!(app.press("up").focused(), "Find a filter");
    // Tab goes round inside the menu.
    assert_eq!(app.press("shift-tab").focused(), "Label: tides");
    assert_eq!(app.press("tab").focused(), "Find a filter");

    let closed = app.press("escape");
    assert!(closed.named("TextInput", "Find a filter").is_none());
    assert!(closed.focused().contains(TREE), "{}", closed.focused());
    assert_eq!(closed.get("Button", "Filters, 1 active")["expanded"], false);
}

#[gpui_kit::test]
fn letters_find_a_filter_instead_of_acting_on_the_tree(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    app.press("f");
    app.v.simulate_input("Done");
    let found = app.screen();
    assert_eq!(found.with_role("CheckBox"), ["Status: Done"]);
    assert_eq!(app.chosen(), Arrangement::default());
    app.v.simulate_input("x");
    let none = app.screen();
    assert_eq!(none.with_role("CheckBox"), [""; 0]);
    none.get("Status", "No filter has that name.");
    app.press("escape");
    // What was typed is gone the next time.
    assert_eq!(app.press("f").with_role("CheckBox").len(), 16);
}

#[gpui_kit::test]
fn every_tool_opens_and_closes_once_from_its_button(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    let mut reach = |label: &str| {
        for _ in 0..40 {
            app.press("tab");
            if app.screen().focused() == label {
                return;
            }
        }
        panic!("Tab never reached {label}");
    };
    reach("Filters, none active");
    for key in ["enter", "space"] {
        assert_eq!(app.press(key).focused(), "Find a filter");
        assert_eq!(app.press("escape").focused(), "Filters, none active");
    }
    app.press("tab");
    assert_eq!(app.screen().focused(), "Hide done");
    let hidden = app.press("space");
    assert_eq!(hidden.focused(), "Hide done");
    assert_eq!(hidden.get("Button", "Hide done")["toggled"], "True");
    assert_eq!(app.keys(), [10, 11, 12, 14, 15, 16]);
    assert_eq!(app.press("enter").get("Button", "Hide done")["toggled"], "False");
    assert_eq!(app.press("tab").focused(), "Sort: Jira rank");
    assert_eq!(app.press("enter").focused(), "Jira rank");
    assert_eq!(app.press("escape").focused(), "Sort: Jira rank");
}

#[gpui_kit::test]
fn the_sort_menu_starts_at_the_choice_in_use(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    assert_eq!(app.press("t").focused(), "Jira rank");
    // The provider's order has no direction to choose.
    assert_eq!(app.press("tab").focused(), "Jira rank");
    app.press("down down down");
    let sorted = app.screen();
    assert_eq!(sorted.focused(), "Priority");
    sorted.get("Button", "Sort: Priority, Highest first");
    assert_eq!(app.keys(), [10, 11, 12, 13, 16, 14, 15]);
    app.press("tab");
    let turned = app.press("down");
    assert_eq!(turned.focused(), "Lowest first");
    turned.get("Button", "Sort: Priority, Lowest first");
    // No priority stays last either way.
    assert_eq!(app.keys(), [10, 16, 11, 13, 12, 14, 15]);
    assert!(app.press("escape").focused().contains(TREE));
    assert_eq!(app.press("t").focused(), "Priority");
    app.press("up up up escape");
    // Nothing is narrowed by a sort, so there is nothing to reset.
    assert!(app.screen().named("Button", "Reset filters").is_none());
}

#[gpui_kit::test]
fn priorities_without_an_order_say_so(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    answer(|rows| rows.iter_mut().for_each(|row| row["priorityRank"] = Value::Null));
    app.refresh_tree();
    app.press("t down down down");
    let screen = app.screen();
    assert!(
        screen.with_role("Status").contains(&super::PRIORITY_PROBLEM),
        "{:?}",
        screen.with_role("Status")
    );
    assert_eq!(app.keys(), [10, 11, 12, 13, 14, 15, 16]);
    let screen = app.press("escape");
    let off = format!("Sort: Priority, not in use. {}", super::PRIORITY_PROBLEM);
    screen.get("Button", &off);
    assert_eq!(app.desk(|desk, _, _| desk.sort_label()), "Sort: Priority (off)");
    answer(|_| ());
    app.refresh_tree();
    app.screen().get("Button", "Sort: Priority, Highest first");
    assert_eq!(app.desk(|desk, _, _| desk.sort_label()), "Sort: Priority");
}

#[gpui_kit::test]
fn what_is_active_stays_in_view_and_each_part_can_be_removed(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    assert!(app.screen().named("Group", "Active filters").is_none());
    app.toggle(Facet::Assignee, Choice::Me);
    app.toggle(Facet::Status, named("Blocked"));
    app.toggle(Facet::Priority, Choice::Missing);
    app.toggle(Facet::Priority, named("Highest"));
    app.press("d");
    let screen = app.screen();
    screen.get("Group", "Active filters");
    screen.get("Label", "1 match in 7 issues");
    let chips = |screen: &Screen| -> Vec<String> {
        let buttons = screen.with_role("Button").into_iter();
        buttons
            .filter_map(|name| name.strip_prefix("Remove filter ").map(str::to_owned))
            .collect()
    };
    assert_eq!(
        chips(&screen),
        [
            "Assigned to me",
            "Status: Blocked",
            "No priority",
            "Priority: Highest",
            "Hide done",
        ]
    );
    // The count is there to be read, and nothing announces it while someone types.
    assert!(!screen.with_role("Status").iter().any(|text| text.contains("match")));

    let mut remove = |label: &str| {
        let wanted = format!("Remove filter {label}");
        for _ in 0..60 {
            app.press("tab");
            if app.screen().focused() == wanted {
                let after = app.press("enter");
                assert!(after.focused().contains("TEAM-"), "{}", after.focused());
                return chips(&after);
            }
        }
        panic!("Tab never reached {wanted}");
    };
    assert_eq!(remove("Hide done").len(), 4);
    assert_eq!(remove("Status: Blocked"), ["Assigned to me", "No priority", "Priority: Highest"]);
    app.press("/");
    app.v.simulate_input("reserve");
    app.press("escape");
    app.press("t down escape r");
    let sort = app.chosen().sort;
    assert_eq!(app.chosen(), Arrangement { sort, ..Default::default() });
    assert_eq!(sort.by, SortBy::Key);
    assert_eq!(app.desk(|desk, _, _| desk.page.query.clone()), "");
    assert_eq!(app.keys().len(), 7);
}

#[gpui_kit::test]
fn an_empty_tree_says_why_and_offers_the_way_back(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    let said = |screen: &Screen| {
        let status = screen.with_role("Status").into_iter();
        status.filter(|text| text.contains("issue")).map(str::to_owned).collect::<Vec<_>>()
    };
    app.toggle(Facet::Label, named("tides"));
    app.toggle(Facet::Status, named("Done"));
    assert_eq!(said(&app.screen()), ["No issue matches the filters."]);
    app.press("/");
    app.v.simulate_input("berth");
    app.press("escape");
    assert_eq!(
        said(&app.screen()),
        ["No issue matches both the search and the filters."]
    );
    app.toggle(Facet::Label, named("tides"));
    app.toggle(Facet::Status, named("Done"));
    app.press("/");
    app.v.simulate_input("x");
    app.press("escape");
    assert_eq!(said(&app.screen()), ["No issue matches the search."]);
    app.press("r");
    app.toggle(Facet::Status, named("Done"));
    app.press("d");
    assert_eq!(
        said(&app.screen()),
        ["Only done issues match, and done issues are hidden."]
    );
    for _ in 0..60 {
        app.press("tab");
        if app.screen().focused() == "Reset filters and show the tree" {
            break;
        }
    }
    let back = app.press("enter");
    assert_eq!(app.keys().len(), 7);
    assert!(back.focused().contains(TREE), "{}", back.focused());

    answer(|rows| rows.iter_mut().for_each(|row| row["done"] = json!(true)));
    app.refresh_tree();
    app.press("d");
    assert_eq!(
        said(&app.screen()),
        ["Every issue in this tree is done, and done issues are hidden."]
    );
}

#[gpui_kit::test]
fn assigned_to_me_says_when_it_cannot_answer(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    let forget = |rows: &mut Vec<Value>| {
        for row in rows {
            row.as_object_mut().unwrap().remove("whoId");
        }
    };
    answer(forget);
    app.refresh_tree();
    let open = app.press("f");
    let me = open.with_role("CheckBox")[0].to_owned();
    assert_eq!(
        me,
        "Assigned to me, unavailable. This copy of the tree doesn't identify the assignees. Refresh it."
    );
    // It can't be turned on, and the arrows pass it by.
    assert_eq!(app.press("down").focused(), "Assignee: Unassigned");
    app.press("escape");
    app.toggle(Facet::Assignee, Choice::Me);
    let screen = app.screen();
    assert!(screen.with_role("Status").contains(&"No issue matches the filters."));
    // One that is on can still be turned off.
    app.press("f down");
    assert_eq!(app.screen().focused(), me);
    app.press("space");
    assert_eq!(app.chosen(), Arrangement::default());
}

#[gpui_kit::test]
fn assigned_to_me_says_which_issues_it_cannot_check(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    answer(|rows| {
        rows[1].as_object_mut().unwrap().remove("whoId");
    });
    app.refresh_tree();
    app.toggle(Facet::Assignee, Choice::Me);
    let one = "“Assigned to me” can't be checked for 1 issue. This copy of the tree doesn't identify its assignee. Refresh it.";
    app.screen().get("Label", one);
    assert_eq!(app.keys(), [10, 11, 12]);
    answer(|rows| {
        for row in rows {
            row.as_object_mut().unwrap().remove("whoId");
        }
    });
    app.refresh_tree();
    let all = "“Assigned to me” can't be checked for 5 issues. This copy of the tree doesn't identify their assignees. Refresh it.";
    app.screen().get("Label", all);
    // Unassigned issues fill the list, and what is missing is still said.
    app.toggle(Facet::Assignee, Choice::Missing);
    assert_eq!(app.keys(), [10, 14, 16]);
    app.screen().get("Label", all);
    // Without that filter nothing is missing.
    app.toggle(Facet::Assignee, Choice::Me);
    assert!(!app.shown().contains("can't be checked"));
}

#[gpui_kit::test]
fn the_count_is_of_issues_whatever_is_folded_or_linked(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    answer(|rows| {
        rows[1]["links"] = json!([{"id": "900", "key": "FAR-1", "title": "Berth far away",
            "label": "blocks", "direction": "outward", "done": false}]);
        rows[2]["links"] = rows[1]["links"].clone();
    });
    app.refresh_tree();
    app.press("d");
    app.screen().get("Label", "6 of 7 issues shown");
    app.press("home down left");
    assert_eq!(app.keys_shown(), 5);
    app.screen().get("Label", "6 of 7 issues shown");
    app.press("right d /");
    app.v.simulate_input("berth");
    // Berth plan and its linked issue, and Reserve because of its linked issue.
    app.screen().get("Label", "2 matches in 7 issues");
}

#[gpui_kit::test]
fn a_folded_row_says_how_many_issues_under_it_are_open(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    let row = |app: &mut App, key: &str| {
        let screen = app.screen();
        let rows = screen.with_role("TreeItem");
        rows.into_iter().find(|row| row.starts_with(key)).unwrap().to_owned()
    };
    let parts = |app: &mut App, id| app.desk(|desk, _, _| desk.columns.borrow()[&id].clone());
    const LANTERN: &str = "TEAM-14 Lantern Done";
    assert_eq!(row(&mut app, "TEAM-14"), LANTERN);
    let unfolded = parts(&mut app, 14);

    app.press("end up up left");
    assert_eq!(row(&mut app, "TEAM-14"), format!("{LANTERN}, 1 open under it"));
    let folded = parts(&mut app, 14);
    assert_eq!(folded.len(), unfolded.len() + 1);
    let [title, count, status] = &folded[folded.len() - 3..] else { panic!() };
    assert!(count.size.width > px(0.));
    assert!(title.right() <= count.left() && count.right() <= status.left());
    assert_eq!(status, unfolded.last().unwrap());

    // Hide done leaves the count alone. A search shows everything under the row.
    app.press("d");
    assert_eq!(row(&mut app, "TEAM-14"), format!("{LANTERN}, 1 open under it"));
    app.press("d /");
    app.v.simulate_input("lamp");
    assert_eq!(row(&mut app, "TEAM-14"), LANTERN);
    app.press("secondary-a backspace escape");

    answer(|rows| rows[5]["done"] = json!(true));
    app.refresh_tree();
    assert_eq!(row(&mut app, "TEAM-14"), format!("{LANTERN}, 0 open under it"));
    // Now Hide done leaves nothing to show under the row.
    answer(|rows| (rows[4]["done"], rows[5]["done"]) = (json!(false), json!(true)));
    app.refresh_tree();
    app.press("d");
    assert_eq!(row(&mut app, "TEAM-14"), format!("{LANTERN}, 0 open under it"));
    app.press("d");
    answer(|rows| {
        rows[5]["done"] = json!(true);
        rows[5]["childrenIncomplete"] = json!(true);
    });
    app.refresh_tree();
    assert_eq!(row(&mut app, "TEAM-14"), format!("{LANTERN}, unknown how many are open under it"));
    app.press("home left");
    assert_eq!(
        row(&mut app, "TEAM-10"),
        "TEAM-10 Harbor release In Progress, at least 3 open under it"
    );

    // A linked issue isn't under the row.
    let link = |rows: &mut Vec<Value>| {
        rows[6]["links"] = json!([{"id": "900", "key": "FAR-1", "title": "Berth far away",
            "label": "blocks", "direction": "outward", "done": false}]);
    };
    answer(link);
    app.refresh_tree();
    app.press("right end up left");
    assert_eq!(row(&mut app, "TEAM-16"), "TEAM-16 Crew notes To Do");
    answer(move |rows| {
        link(rows);
        rows[6]["childrenIncomplete"] = json!(true);
    });
    app.refresh_tree();
    let said = row(&mut app, "TEAM-16");
    assert!(said.ends_with(", unknown how many are open under it"), "{said}");
}

/// A deep row in a narrow window has no room for both.
#[test]
fn an_open_count_is_drawn_whole_or_gives_way_to_the_title() {
    painted::run(|cx| {
        let mut app = harbor_app(cx);
        answer(|rows| {
            for n in 20..30 {
                let mut row = rows[6].clone();
                (row["id"], row["key"]) = (json!(n.to_string()), json!(format!("TEAM-{n}")));
                row["parent"] = json!(format!("TEAM-{}", if n == 20 { 16 } else { n - 1 }));
                row["title"] = json!("Collect the rosters of every crew and pin them up");
                rows.push(row);
            }
        });
        app.refresh_tree();
        app.v.update(|_, cx| settings::change(cx, |c| c.text = TextSize::Large));
        app.press("end up");
        // The width of the title, and how many marks the number is drawn with. Fonts differ in that:
        // a Mac also records the space.
        let drawn = |app: &mut App, width: f32| {
            app.v.simulate_resize(size(px(width), px(1200.)));
            app.screen();
            let parts = app.desk(|desk, _, _| desk.columns.borrow()[&28].clone());
            let (title, number, status) = match parts[..] {
                [_, _, title, status] => (title, None, status),
                [_, _, title, number, status] => (title, Some(number), status),
                _ => panic!("{parts:?} at {width}"),
            };
            let window = app.v.update(|w, _| w.window_handle());
            let frame = painted::frame(window, &mut app.v, None);
            let slack = px(2.);
            let between = |mark: &&painted::Mark| {
                let line = status.top()..status.bottom();
                line.contains(&mark.seen.center().y)
                    && mark.seen.right() > title.right() + slack
                    && mark.seen.left() < status.left() - slack
            };
            let marks: Vec<_> = frame.visible().filter(between).collect();
            let seen = marks.iter().map(|mark| format!("\n  {:?}, seen {:?}", mark.whole, mark.seen));
            let seen = format!(
                "at {width}\n  title {title:?}\n  number {number:?}\n  status {status:?}\nmarks between them:{}",
                seen.collect::<String>()
            );
            let place = number.unwrap_or_default();
            if number.is_some() {
                assert!(title.right() <= place.left() && place.right() <= status.left(), "overlap {seen}");
            }
            for mark in &marks {
                assert!(mark.whole == mark.seen, "cut {seen}");
                let inside = place.left() - slack <= mark.seen.left() && mark.seen.right() <= place.right() + slack;
                assert!(inside, "outside the number {seen}");
            }
            (title.size.width, marks.len(), seen)
        };
        let (alone, ..) = drawn(&mut app, 640.);
        app.press("left");
        let (title, marks, seen) = drawn(&mut app, 640.);
        assert_eq!((title, marks), (alone, 0), "{seen}");
        let (_, all, seen) = drawn(&mut app, 1000.);
        assert!(all >= "1open".len(), "{all} marks {seen}");
        let mut before = 0;
        for width in (640..=1000).step_by(9) {
            let (title, marks, seen) = drawn(&mut app, width as f32);
            assert!(marks == before || (before, marks) == (0, all), "{marks} marks after {before}, {all} in all, {seen}");
            assert!(marks == 0 || title >= px(120.), "too little title {seen}");
            before = marks;
        }
    });
}

#[test]
fn an_open_count_never_looks_complete_when_it_is_not() {
    let shown = |open, whole| super::super::open_note((open, whole)).0;
    assert_eq!([(3, true), (0, true)].map(|(n, whole)| shown(n, whole)), ["3 open", "0 open"]);
    assert_eq!([(3, false), (0, false)].map(|(n, whole)| shown(n, whole)), ["3+ open", "? open"]);
}

#[gpui_kit::test]
fn a_linked_row_that_got_hidden_comes_back_after_a_visit_to_accounts(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    let link = |title: &'static str| {
        answer(move |rows| {
            rows[1]["links"] = json!([{"id": "900", "key": "FAR-1", "title": title,
                "label": "blocks", "direction": "outward", "done": false}]);
        });
    };
    link("Elsewhere");
    app.refresh_tree();
    app.press("/");
    app.v.simulate_input("elsewhere");
    app.press("escape end");
    assert_eq!(app.place().unwrap().1, "FAR-1");
    link("Renamed");
    app.refresh_tree();
    let hidden = "FAR-1 is now hidden. Choose another issue.";
    assert!(app.shown().contains(hidden));
    app.back_and_resume();
    assert!(app.shown().contains(hidden));
    let shown = app.press("r").0.to_string();
    assert!(!shown.contains("Choose another issue."));
    assert_eq!(app.place().unwrap().1, "FAR-1");

    // The link is gone for now. When it returns, so does the selection.
    answer(|_| ());
    app.refresh_tree();
    let gone = "FAR-1 is no longer in this tree. Choose another issue.";
    assert!(app.shown().contains(gone));
    app.back_and_resume();
    assert!(app.shown().contains(gone));
    answer(|rows| {
        let link = |id: &str, key: &str| json!({"id": id, "key": key, "title": "Elsewhere",
            "label": "blocks", "direction": "outward", "done": false});
        rows[1]["links"] = json!([link("901", "FAR-2"), link("900", "FAR-1")]);
    });
    app.refresh_tree();
    assert_eq!(app.place().unwrap().1, "FAR-1");
    assert!(!app.shown().contains("Choose another issue."));
}

#[gpui_kit::test]
fn refreshed_trees_keep_the_filters_and_the_reader_close_by(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    app.toggle(Facet::Assignee, named("Jo"));
    app.press("t down escape");
    app.press("home down down");
    assert_eq!(app.place().unwrap().1, "TEAM-13");
    let before = app.chosen();
    answer(|rows| {
        rows[3]["who"] = json!("Sam");
        rows[3]["whoId"] = json!("id-Sam");
    });
    app.refresh_tree();
    assert_eq!(app.keys(), [10, 14, 15]);
    assert_eq!(app.place().unwrap().1, "TEAM-14");
    assert_eq!(app.chosen(), before);
    // Nobody chose TEAM-14, so it can't be edited, however the tree is sorted.
    let lost = "TEAM-13 is now hidden. Choose another issue.";
    let shown = app.shown();
    assert!(shown.contains(lost) && !shown.contains("Enable edits"));
    app.desk(|desk, w, cx| desk.do_it(super::DeskAction::SortDescending(true), w, cx));
    assert!(app.shown().contains(lost));

    // Jo has nothing left here. The filter stays, says so and can be removed.
    answer(|rows| {
        for ix in [3, 5] {
            rows[ix]["who"] = json!("Sam");
            rows[ix]["whoId"] = json!("id-Sam");
        }
    });
    app.refresh_tree();
    assert_eq!(app.matches(), 0);
    let screen = app.screen();
    screen.get("Button", "Remove filter Assignee: Jo");
    let gone = app.press("f");
    assert_eq!(gone.get("CheckBox", "Assignee: Jo (not in this tree)")["toggled"], "True");
    app.press("escape");
    assert!(app.shown().contains(lost));
    app.toggle(Facet::Assignee, named("Jo"));
    let shown = app.shown();
    assert!(!shown.contains("Choose another issue.") && shown.contains("Enable edits"));
    assert!(app.press("f").named("CheckBox", "Assignee: Jo (not in this tree)").is_none());
}

#[gpui_kit::test]
fn a_filter_keeps_the_selected_issue_when_it_still_matches(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    app.press("home down down");
    assert_eq!(app.place().unwrap().1, "TEAM-12");
    app.press("s");
    assert_eq!(app.keys(), [10, 11, 12]);
    assert_eq!(app.place().unwrap().1, "TEAM-12");
    app.press("s");
    assert_eq!(app.keys().len(), 7);
    assert_eq!(app.place().unwrap().1, "TEAM-12");
}

#[gpui_kit::test]
fn nothing_narrows_the_tree_while_a_title_is_edited(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
    app.toggle(Facet::Status, named("Done"));
    app.desk(|desk, w, cx| desk.do_it(super::DeskAction::HideDone, w, cx));
    assert_eq!(app.chosen(), Arrangement::default());
    assert_eq!(app.keys().len(), 7);
}

#[gpui_kit::test]
fn a_status_that_is_missing_is_not_a_filter(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    answer(|rows| rows[0]["status"] = json!(""));
    app.refresh_tree();
    app.press("home s");
    assert_eq!(app.chosen(), Arrangement::default());
}

#[gpui_kit::test]
fn a_menu_closes_when_the_tree_changes_under_it(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    app.press("f");
    app.desk(|desk, w, cx| desk.switch_to("TEAM-20", w, cx));
    assert!(app.screen().named("TextInput", "Find a filter").is_none());
    assert_eq!(app.place().unwrap().0, "TEAM-20");
}

#[gpui_kit::test]
fn letters_typed_in_the_search_box_only_search(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    app.press("/");
    for key in ["p", "b", "f", "d"] {
        app.press(key);
    }
    assert_eq!(app.desk(|desk, _, _| desk.page.query.clone()), "pbfd");
    assert_eq!(app.problem(), "");
    assert_eq!(app.chosen(), Arrangement::default());
    assert!(app.screen().named("Group", "Roots").is_none());
}

#[gpui_kit::test]
fn a_click_opens_a_menu_once(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    let button = point(px(250.), px(121.));
    app.v.simulate_click(button, Default::default());
    app.screen().get("TextInput", "Find a filter");
    app.v.simulate_click(button, Default::default());
    assert!(app.screen().named("TextInput", "Find a filter").is_none());
}

#[gpui_kit::test]
fn narrowing_keeps_what_the_reader_was_looking_at(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    answer(|rows| {
        for n in 100..200 {
            let mut row = rows[5].clone();
            row["id"] = json!(n.to_string());
            row["key"] = json!(format!("TEAM-{n}"));
            row["body"] = json!("A long description. ".repeat(400));
            if n % 2 == 0 {
                row["status"] = json!("Done");
                row["done"] = json!(true);
            }
            rows.push(row);
        }
    });
    app.refresh_tree();
    let top = |app: &mut App| {
        app.screen();
        app.desk(|desk, _, _| {
            let top = desk.list.logical_scroll_top();
            (desk.page.issue(desk.rows[top.item_ix].id).key, top.offset_in_item)
        })
    };
    app.desk(|desk, _, _| {
        let at = desk.rows.iter().position(|row| desk.page.issue(row.id).key == "TEAM-151");
        desk.page.choose(desk.rows[at.unwrap() + 2].id);
        desk.list.scroll_to(super::ListOffset { item_ix: at.unwrap(), offset_in_item: px(9.) });
    });
    assert_eq!(top(&mut app), ("TEAM-151".into(), px(9.)));
    app.desk(|desk, w, cx| desk.do_it(super::DeskAction::HideDone, w, cx));
    assert_eq!(top(&mut app), ("TEAM-151".into(), px(9.)));

    // An open description that goes away doesn't leave its scroll position to the next one.
    app.press("enter pagedown");
    let scrolled = |app: &mut App| app.desk(|desk, _, _| desk.body_scroll.offset().y);
    assert!(scrolled(&mut app) < px(0.));
    app.toggle(Facet::Assignee, named("Jo"));
    app.screen();
    assert!(scrolled(&mut app) < px(0.));
    app.toggle(Facet::Assignee, named("Jo"));
    app.toggle(Facet::Assignee, named("Sam"));
    assert_eq!(scrolled(&mut app), px(0.));
}

#[gpui_kit::test]
fn github_trees_offer_what_github_has(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut desk = None;
    let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
        let view = cx.new(|cx| Desk::new(w, cx));
        desk = Some(view.clone());
        base::Root::new(view, w, cx)
    });
    let mut v = VisualTestContext::from_window(window.into(), cx);
    v.simulate_accessibility_activation();
    let desk = desk.unwrap();
    let mut screen = |menu: Option<Menu>| {
        v.update(|w, cx| desk.update(cx, |desk, cx| desk.toggle_menu(menu, w, cx)));
        v.run_until_parked();
        v.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            Screen(serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap())
        })
    };
    let sorts = screen(Some(Menu::Sort));
    sorts.get("Button", "Hide closed");
    assert_eq!(
        sorts.with_role("RadioButton"),
        ["GitHub order", "Issue key", "Title", "Assignee", "Status", "Ascending", "Descending"]
    );
}

fn inside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    inner.top() >= outer.top() - px(0.5) && inner.bottom() <= outer.bottom() + px(0.5)
}

#[gpui_kit::test]
fn a_long_filter_list_follows_the_focus_in_the_smallest_window(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    answer(|rows| {
        rows[1]["labels"] = json!((0..40).map(|n| format!("label {n}")).collect::<Vec<_>>());
    });
    app.refresh_tree();
    app.small();
    let count = app.press("f").with_role("CheckBox").len();
    assert!(count > 50);
    let window = app.v.update(|w, _| Bounds::new(Default::default(), w.viewport_size()));
    let mut check = |keys: &str| {
        app.press(keys);
        let label = app.screen().focused().to_owned();
        app.desk(|desk, _, _| {
            let (list, item, _) = desk.options.measure();
            assert!(inside(list, window), "{list:?}");
            assert_eq!(item.is_none(), label == "Find a filter", "{label} {item:?} {list:?}");
            assert!(item.is_none_or(|item| inside(item, list)), "{label} is out of view");
        });
        label
    };
    for _ in 0..count {
        assert_ne!(check("down"), "Find a filter");
    }
    assert_eq!(check("down"), "Find a filter");
    assert_eq!(check("up"), "Label: tides");
}

#[gpui_kit::test]
fn everything_fits_in_the_smallest_window(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    app.small();
    for choice in [Choice::Me, Choice::Missing, named("Sam"), named("Jo")] {
        app.toggle(Facet::Assignee, choice);
    }
    for name in ["Blocked", "Done", "In Progress", "To Do"] {
        app.toggle(Facet::Status, named(name));
    }
    for menu in [Menu::Filters, Menu::Sort] {
        app.desk(|desk, w, cx| desk.toggle_menu(Some(menu), w, cx));
        app.screen();
        app.desk(|desk, w, _| {
            let list = if menu == Menu::Sort { &desk.orders } else { &desk.options };
            let (bounds, _, more) = list.measure();
            let window = w.viewport_size();
            assert!(bounds.size.height > px(100.), "{bounds:?}");
            assert!(bounds.bottom() < window.height && bounds.right() < window.width);
            // Every sort choice is there without scrolling.
            if menu == Menu::Sort {
                assert_eq!(more, px(0.));
            }
        });
        app.press("escape");
    }
    let rows = app.desk(|desk: &mut Desk, _, _| desk.list.viewport_bounds());
    assert!(rows.size.height > px(100.), "{rows:?}");
}

/// Real fonts decide what fits, so this one draws with them.
#[cfg(feature = "capture")]
#[test]
fn the_tools_fit_in_the_smallest_window() {
    // macOS only makes the whole platform on the main thread.
    #[cfg(target_os = "macos")]
    let fonts = std::sync::Arc::new(gpui_apple::AppleTextSystem::new());
    #[cfg(not(target_os = "macos"))]
    let fonts = gpui_kit::platform::current_platform(true).text_system();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        fonts,
        std::sync::Arc::new(gpui_kit::assets::Assets),
        || Ok(None),
    );
    cx.update(gpui_kit::init);
    let mut tools = |provider, width: f32, arrangement: &Arrangement| {
        let page = crowded(provider);
        let mut desk = None;
        let window = cx
            .open_window(size(px(width), px(380.)), |w, cx| {
                let view = cx.new(|cx| {
                    let session = crate::pilot::Session::new(|| Err("offline"));
                    let mut desk = Desk::pilot(w, cx, (session, provider, page));
                    desk.arrange(|a| a.clone_from(arrangement), cx);
                    desk
                });
                desk = Some(view.clone());
                cx.new(|cx| base::Root::new(view, w, cx))
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx)).unwrap();
        cx.update(|cx| {
            let desk = desk.unwrap().read(cx);
            let bounds = desk.columns.borrow()[&super::TOOLS].clone();
            (bounds, desk.sort_label())
        })
    };
    for (provider, by, label) in [
        (Provider::Jira, SortBy::Priority, "Sort: Priority (off)"),
        (Provider::Jira, SortBy::Assignee, "Sort: Assignee"),
        (Provider::Github, SortBy::Assignee, "Sort: Assignee"),
    ] {
        let mut arrangement = Arrangement::default();
        arrangement.sort.by = by;
        let plain = arrangement.clone();
        arrangement.hide_done = true;
        for n in 0..100 {
            arrangement.filters.toggle(Facet::Label, named(&format!("label {n}")));
        }
        // The count is in this row while nothing is hidden.
        for (arrangement, parts) in [(plain, 8), (arrangement, 7)] {
            let (narrow, sort) = tools(provider, 640., &arrangement);
            let (wide, _) = tools(provider, 1400., &arrangement);
            assert_eq!((sort.as_str(), narrow.len(), wide.len()), (label, parts, parts));
            // The seventh part is the space between the buttons and the count.
            for ix in (0..parts).filter(|ix| *ix != 6) {
                let (is, wants) = (narrow[ix].size, wide[ix].size);
                assert!((is.width - wants.width).abs() < px(0.5), "{label} {ix}: {is:?} {wants:?}");
                assert_eq!(is.height, wants.height, "{label} {ix}");
            }
            for pair in narrow.windows(2) {
                assert!(pair[1].left() >= pair[0].right() - px(0.5), "{pair:?}");
            }
            let end = narrow.iter().map(|part| part.right()).max().unwrap();
            println!("{label}, {parts} parts: {:?} to spare", narrow[6].size.width);
            assert!(end <= px(626.5), "{label}: {end:?}");
        }
    }
}

/// 1,000 issues, 999 of them linked from the root.
#[cfg(feature = "capture")]
fn crowded(provider: Provider) -> Page {
    let connection = Connection { provider, account: "site:me" };
    let project = Project { connection, name: "TEAM" };
    let issues: Vec<_> = (1..=1000)
        .map(|id| Issue {
            id,
            parent: u64::from(id > 1) as _,
            identity: Identity { project, native_id: id.to_string() },
            priority: (provider == Provider::Jira).then(|| "High".into()),
            ..super::ALL[0].clone()
        })
        .collect();
    let link = |issue: &Issue| Link { from: 1, target: Ok(issue.identity.clone()), label: "Blocks" };
    let links: Vec<_> = issues[1..].iter().map(link).collect();
    Page::from_issues(&issues, &links, Completeness::Complete, 1).unwrap()
}

#[gpui_kit::test]
fn an_issue_shown_from_elsewhere_comes_back_even_after_accounts(cx: &mut TestAppContext) {
    let mut app = harbor_app(cx);
    app.toggle(Facet::Assignee, named("Sam"));
    assert_eq!(app.command(&issue("alpha", "TEAM-10", "TEAM-15")), "shown");
    app.screen();
    assert_eq!(app.keys(), [10, 11, 14, 15]);
    answer(|rows| rows.retain(|row| row["key"] != "TEAM-15"));
    app.refresh_tree();
    assert_eq!(app.keys(), [10, 11]);
    app.back_and_resume();
    assert_eq!(app.keys(), [10, 11]);
    answer(|_| {});
    app.refresh_tree();
    assert_eq!(app.keys(), [10, 11, 14, 15]);
    assert_eq!(app.place().unwrap().1, "TEAM-15");
}
