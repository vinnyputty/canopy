//! A new theme, text size or row spacing leaves people where they were.

use super::{Desk, ListOffset, narrowing::Menu};
use crate::{
    account_window::harness::App,
    settings::{self, Choices, Palette, Spacing, TextSize, Theme},
};
use gpui_kit::{Modifiers, Pixels, Point, TestAppContext, point, px, size};
use serde_json::{Value, json};

fn rows() -> Vec<Value> {
    let row = |n: u32| {
        let parent = (n > 10).then(|| format!("TEAM-{}", if n < 20 { 10 } else { n / 10 + 10 }));
        let mut body = format!("Bring the crane. {n}\n").repeat(60);
        if n == 11 {
            body = "Bring the crane. ".repeat(19);
        }
        json!({
            "id": n.to_string(), "key": format!("TEAM-{n}"), "parent": parent,
            "title": format!("Berth {n}"), "body": body,
            "status": "To Do", "done": false, "who": "Sam", "priority": "High",
        })
    };
    (10..150).map(row).collect()
}

fn app(cx: &mut TestAppContext) -> App {
    let answer = |_: &_, root: &str, answer: &mut Vec<Value>| {
        if root == "TEAM-10" {
            *answer = rows();
        }
        Ok(())
    };
    let mut app = App::answered(cx, Box::new(answer));
    app.press("r home");
    app
}

fn every_choice(app: &mut App, mut check: impl FnMut(&mut App, Choices)) {
    for (theme, palette, text, spacing) in [
        (Theme::Dark, Palette::Default, TextSize::Medium, Spacing::Comfortable),
        (Theme::Dark, Palette::Ocean, TextSize::Large, Spacing::Comfortable),
        (Theme::Light, Palette::Forest, TextSize::Small, Spacing::Compact),
        (Theme::System, Palette::Default, TextSize::Medium, Spacing::Comfortable),
    ] {
        let to = Choices {
            theme,
            palette,
            text,
            spacing,
        };
        app.v.update(|_, cx| settings::change(cx, |c| *c = to));
        app.screen();
        check(app, to);
    }
}

fn top(desk: &Desk) -> String {
    let at: ListOffset = desk.list.logical_scroll_top();
    desk.page.issue(desk.rows[at.item_ix].id).key
}

#[gpui_kit::test]
fn the_tree_keeps_its_place(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.desk(|desk, _, _| {
        let id = desk.rows[42].id;
        desk.page.choose(id);
        desk.list.scroll_to(ListOffset {
            item_ix: 40,
            offset_in_item: px(0.),
        });
    });
    app.press("enter");
    app.desk(|desk, _, _| desk.body_scroll.set_offset(point(px(0.), px(-200.))));
    let place = |desk: &Desk| (desk.page.selected, desk.page.opened, top(desk));
    let before = app.desk(|desk, _, _| place(desk));
    let focused = app.screen().focused().to_owned();
    let fraction = |desk: &Desk| desk.body_scroll.offset().y / desk.body_scroll.max_offset().y;
    let read = app.desk(|desk, _, _| fraction(desk));
    assert!(read < -0.1, "{read}");
    let mut heights = vec![];
    every_choice(&mut app, |app, _| {
        assert_eq!(app.desk(|desk, _, _| place(desk)), before);
        assert_eq!(app.screen().focused(), focused);
        let now = app.desk(|desk, _, _| fraction(desk));
        assert!((now - read).abs() < 0.01, "{now} instead of {read}");
        heights.push(app.desk(|desk, _, _| desk.list.bounds_for_item(41).unwrap().size.height));
    });
    assert_eq!(heights, [px(40.), px(40.), px(30.), px(40.)]);
}

#[gpui_kit::test]
fn a_page_is_never_more_than_the_tree_shows(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.v.simulate_resize(size(px(640.), px(380.)));
    app.v.update(|_, cx| settings::change(cx, |c| c.text = TextSize::Large));
    app.desk(|desk, _, _| {
        let id = desk.rows[42].id;
        desk.page.choose(id);
    });
    app.press("enter");
    // Leaves only the top of the issue in view.
    app.desk(|desk, _, cx| {
        desk.list.scroll_to(ListOffset {
            item_ix: 38,
            offset_in_item: px(28.),
        });
        cx.notify();
    });
    app.screen();
    let row = |app: &mut App| app.desk(|desk, _, _| desk.list.bounds_for_item(42).unwrap());
    let list = app.desk(|desk, _, _| desk.list.viewport_bounds());
    let before = row(&mut app);
    assert!(before.bottom() - list.bottom() > list.size.height, "{before:?} {list:?}");
    app.press("pagedown");
    let moved = before.top() - row(&mut app).top();
    assert!(moved > px(0.) && moved < list.size.height, "{moved:?} {list:?}");
}

#[gpui_kit::test]
fn details_under_the_graph_keep_their_place(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.press("g enter pagedown pagedown");
    let fraction = |desk: &mut Desk| desk.body_scroll.offset().y / desk.body_scroll.max_offset().y;
    let read = app.desk(|desk, _, _| fraction(desk));
    assert!(read < -0.1, "{read}");
    every_choice(&mut app, |app, _| {
        let now = app.desk(|desk, _, _| fraction(desk));
        assert!((now - read).abs() < 0.01, "{now} instead of {read}");
    });
}

#[gpui_kit::test]
fn other_tabs_and_history_keep_their_place(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.desk(|desk, _, _| {
        let id = desk.rows[42].id;
        desk.page.choose(id);
        desk.list.scroll_to(ListOffset {
            item_ix: 40,
            offset_in_item: px(20.),
        });
    });
    let before = app.desk(|desk, _, _| top(desk));
    app.command(&crate::account_window::harness::issue("alpha", "TEAM-20", "TEAM-22"));
    assert_eq!(app.place().unwrap().0, "TEAM-20");
    app.v.update(|_, cx| settings::change(cx, |c| c.spacing = Spacing::Compact));
    app.press("alt-left");
    assert_eq!(app.place().unwrap().0, "TEAM-10");
    app.desk(|desk, _, _| {
        assert_eq!(top(desk), before);
        assert_eq!(desk.list.logical_scroll_top().offset_in_item, px(0.));
    });
    app.press("g");
    app.desk(|desk, _, _| desk.pan.set_offset(point(px(0.), px(-600.))));
    app.press("alt-right");
    app.v.update(|_, cx| settings::change(cx, |c| c.text = TextSize::Large));
    app.press("alt-left");
    let moved = app.desk(|desk, _, _| desk.pan.offset().y);
    assert!((moved - px(-600. * 15. / 13.)).abs() < px(1.), "{moved:?}");
}

#[gpui_kit::test]
fn another_place_in_the_details_is_kept_over_the_one_before(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.press("enter");
    app.desk(|desk, _, _| desk.body_scroll.set_offset(point(px(0.), px(-200.))));
    // Next tasks hides the details, so they can't be put back in place yet.
    app.press("n");
    app.v.update(|_, cx| settings::change(cx, |c| c.text = TextSize::Large));
    app.screen();
    app.desk(|desk, _, _| desk.scroll_body(point(px(0.), px(-10.))));
    app.press("n");
    assert_eq!(app.desk(|desk, _, _| desk.body_scroll.offset().y), px(-10.));
}

#[gpui_kit::test]
fn details_that_fit_stay_at_their_top(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.v.simulate_resize(size(px(640.), px(650.)));
    app.press("home down enter");
    assert_eq!(app.desk(|desk, _, _| desk.body_scroll.max_offset().y), px(0.));
    let mut more = vec![];
    every_choice(&mut app, |app, _| {
        assert_eq!(app.desk(|desk, _, _| desk.body_scroll.offset().y), px(0.));
        more.push(app.desk(|desk, _, _| desk.body_scroll.max_offset().y));
    });
    assert!(more[1] > px(0.), "Large text needs room: {more:?}");
}

#[gpui_kit::test]
fn details_left_behind_keep_their_place(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.press("enter");
    app.desk(|desk, _, _| desk.scroll_body(point(px(0.), px(-130.))));
    app.command(&crate::account_window::harness::issue("alpha", "TEAM-20", "TEAM-22"));
    app.desk(|desk, _, _| desk.body_waits = Some(point(px(0.), px(-13.))));
    app.v.update(|_, cx| settings::change(cx, |c| c.text = TextSize::Large));
    app.screen();
    let near = |at: Pixels, expected: f32| (at - px(expected)).abs() < px(0.1);
    assert!(app.desk(|desk, _, _| near(desk.body_waits.unwrap().y, -15.)));
    app.press("alt-left");
    assert!(app.desk(|desk, _, _| near(desk.body_scroll.offset().y, -150.)));
}

#[gpui_kit::test]
fn the_selection_stays_in_view_at_a_new_size(cx: &mut TestAppContext) {
    let mut app = app(cx);
    for (keys, spread) in [("", 30), ("n", 30)] {
        app.v.update(|_, cx| settings::change(cx, |c| c.spacing = Spacing::Compact));
        app.press(keys);
        // Every row gets drawn, and so measured.
        for _ in 0..140 {
            app.press("down");
        }
        app.press("home");
        app.v.update(|_, cx| settings::change(cx, |c| c.spacing = Spacing::Comfortable));
        app.screen();
        for _ in 0..spread {
            app.press("down");
            let (row, list) = app.desk(|desk, _, _| {
                let (list, ix) = match &desk.tasks {
                    Some(tasks) => (&tasks.list, tasks.cursor.unwrap()),
                    None => {
                        let chosen = desk.page.selected;
                        let ix = desk.rows.iter().position(|row| row.id == chosen);
                        (&desk.list, ix.unwrap())
                    }
                };
                (list.bounds_for_item(ix), list.viewport_bounds())
            });
            let row = row.expect("the selected row is drawn");
            assert!(
                row.top() >= list.top() - px(1.) && row.bottom() <= list.bottom() + px(1.),
                "{keys}: {row:?} isn't in {list:?}"
            );
        }
        app.press("home");
    }
}

#[gpui_kit::test]
fn the_graph_keeps_its_place(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.press("g");
    let to = |app: &mut App, at: Point<Pixels>| app.desk(|desk, _, _| desk.pan.set_offset(at));
    to(&mut app, point(px(0.), px(-600.)));
    app.screen();
    let mut seen = vec![];
    every_choice(&mut app, |app, _| seen.push(app.desk(|desk, _, _| desk.pan.offset().y)));
    let expected = [-600., -600. * 15. / 13., -600. * 11. / 12., -600.];
    for (seen, expected) in seen.iter().zip(expected) {
        assert!((*seen - px(expected)).abs() < px(1.), "{seen:?} instead of {expected}");
    }
}

#[gpui_kit::test]
fn next_tasks_keep_their_place(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.press("n down down down");
    let chosen = |app: &mut App| {
        let screen = app.screen();
        let label = screen.focused().to_owned();
        assert_eq!(screen.get("ListBoxOption", &label)["selected"], true);
        label
    };
    let before = chosen(&mut app);
    every_choice(&mut app, |app, _| assert_eq!(chosen(app), before));
}

#[gpui_kit::test]
fn an_unfinished_edit_stays(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.press("home down e enter e");
    app.v.simulate_input("Half typed");
    let focused = app.screen().focused().to_owned();
    every_choice(&mut app, |app, _| {
        assert!(app.shown().contains("Half typed"));
        assert_eq!(app.screen().focused(), focused);
    });
    // The text and the undo history are still there after Settings has been over them.
    app.press("secondary-,").get("Dialog", "Settings");
    app.press("escape");
    assert_eq!(app.screen().focused(), focused);
    app.v.simulate_input("!");
    assert!(app.shown().contains("Half typed!"));
}

#[gpui_kit::test]
fn an_open_menu_stays(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.press("f tab tab");
    let focused = app.screen().focused().to_owned();
    every_choice(&mut app, |app, _| {
        assert!(app.desk(|desk, _, _| desk.menu == Some(Menu::Filters)));
        assert_eq!(app.screen().focused(), focused);
    });
    let clicked = |app: &mut App| {
        app.press("secondary-,").get("Dialog", "Settings");
        app.v
            .simulate_click(point(px(900.), px(560.)), Modifiers::default());
        app.press("escape");
    };
    clicked(&mut app);
    assert!(app.desk(|desk, _, _| desk.menu == Some(Menu::Filters)));
    assert_eq!(app.screen().focused(), focused);
    app.press("escape b");
    let focused = app.screen().focused().to_owned();
    clicked(&mut app);
    assert_eq!(app.screen().focused(), focused);
    // Without Settings a click outside closes it.
    app.v
        .simulate_click(point(px(100.), px(600.)), Modifiers::default());
    assert_ne!(app.screen().focused(), focused);
}

#[gpui_kit::test]
fn all_of_the_sort_menu_shows(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.v.simulate_resize(size(px(640.), px(380.)));
    app.press("t down down down");
    assert!(app.shown().contains("not in use"));
    every_choice(&mut app, |app, choices| {
        let hidden = app.desk(|desk, _, _| desk.orders.measure().2);
        assert_eq!(hidden, px(0.), "{choices:?}");
    });
}

#[gpui_kit::test]
fn the_focused_choice_stays_in_view(cx: &mut TestAppContext) {
    let mut app = app(cx);
    app.press("f up");
    for height in [380., 650., 380.] {
        app.v.simulate_resize(size(px(640.), px(height)));
        every_choice(&mut app, |app, choices| {
            let (list, item, _) = app.desk(|desk, _, _| desk.options.measure());
            let item = item.expect("a choice has the focus");
            assert!(
                item.top() >= list.top() && item.bottom() <= list.bottom(),
                "{item:?} isn't in {list:?} with {choices:?}"
            );
        });
    }
}
