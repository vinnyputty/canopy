use super::*;

fn check_review_order(source: &Page) {
    let expected: std::collections::BTreeMap<String, Vec<(String, usize)>> =
        serde_json::from_str(include_str!("../../fixtures/github-order.json")).unwrap();
    for (name, root) in [("relay", 400), ("storage", 500)] {
        let mut page = source.clone();
        page.root = root;
        page = page.whole();
        page.show_links(false);
        let actual = page
            .rows()
            .iter()
            .map(|row| (page.issue(row.id).key.clone(), row.depth))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected[name], "complete {name} ordered paths");
    }
}

pub fn run() {
    let mut ctx = HeadlessAppContext::with_platform(
        platform::current_platform(true).text_system(),
        std::sync::Arc::new(assets::Assets),
        platform::current_headless_renderer,
    );
    ctx.update(gpui_kit::init);
    ctx.update(|cx| {
        let kept = crate::settings::Kept {
            stored: Some(br#"{"theme": "dark"}"#.to_vec()),
            save: None,
        };
        crate::settings::start(kept, WindowAppearance::Dark, cx)
    });
    let mut saved = None;
    let handle = ctx
        .open_window(size(px(1000.), px(650.)), |w, cx| {
            crate::settings::follow(w);
            let view = cx.new(|cx| Desk::new(w, cx));
            saved = Some(view.clone());
            cx.new(|cx| base::Root::new(view, w, cx))
        })
        .unwrap();
    ctx.run_until_parked();
    let outline = ctx.capture_screenshot(handle.into()).unwrap();
    outline.save("outline.png").unwrap();
    assert!(
        outline.pixels().any(|pixel| pixel != outline.get_pixel(0, 0)),
        "the offscreen renderer drew a blank window"
    );
    let v = saved.unwrap();
    macro_rules! update {
        ($op:expr) => {{
            ctx.update_window(handle.into(), |_, w, cx| {
                v.update(cx, |s, cx| ($op)(s, w, cx))
            })
            .unwrap()
        }};
    }
    macro_rules! state {
        () => {
            update!(|s: &mut Desk, _, _| (
                s.page.root,
                s.page.selected,
                s.page.opened,
                s.graph,
                s.rows.len()
            ))
        };
    }
    macro_rules! click {
        ($x:expr,$y:expr) => {
            click!($x, $y, handle)
        };
        ($x:expr,$y:expr,$window:expr) => {{
            ctx.update_window($window.into(), |_, w, cx| {
                let position = point(px($x), px($y));
                w.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        button: MouseButton::Left,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        button: MouseButton::Left,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
            })
            .unwrap();
            ctx.run_until_parked();
            ctx.capture_screenshot($window.into()).unwrap();
        }};
    }
    macro_rules! click_row {
        ($x:expr,$ix:expr) => {{
            let row = update!(|s: &mut Desk, _, _| s.list.bounds_for_item($ix).unwrap());
            click!($x, f32::from(row.origin.y) + 20.)
        }};
    }
    macro_rules! key {
        ($k:expr) => {{
            ctx.update_window(handle.into(), |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::KeyDown(KeyDownEvent {
                        keystroke: Keystroke::parse_with_os($k, cx.platform_info().os).unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                );
            })
            .unwrap();
            ctx.run_until_parked();
            ctx.capture_screenshot(handle.into()).unwrap();
        }};
    }
    macro_rules! edit_text {
        ($value:expr) => {{
            update!(|s: &mut Desk, w: &mut Window, cx: &mut Context<Desk>| {
                let Some(edit::Editor::Field { input, .. }) = &s.editor else {
                    panic!("editor unavailable")
                };
                input.update(cx, |i, cx| {
                    i.select_all(w, cx);
                    i.replace_text_in_range(None, $value, w, cx);
                });
            });
            ctx.run_until_parked();
            ctx.capture_screenshot(handle.into()).unwrap();
        }};
    }
    key!("e");
    assert!(update!(|s: &mut Desk, _, _| s.editor.is_none()));
    macro_rules! exercise_edit {
        ($title:expr,$shot:expr) => {{
            assert!(!update!(|s: &mut Desk, _, _| s.trial.edits.enabled));
            key!("e");
            key!("escape");
            assert!(!update!(|s: &mut Desk, _, _| s.trial.edits.enabled));
            key!("e");
            key!("enter");
            key!("e");
            edit_text!($title);
            ctx.capture_screenshot(handle.into())
                .unwrap()
                .save($shot)
                .unwrap();
            key!("escape");
            assert!(update!(|s: &mut Desk, _, _| matches!(
                s.editor,
                Some(edit::Editor::Field { discard: true, .. })
            )));
            key!("escape");
            key!("enter");
            assert!(update!(|s: &mut Desk, _, _| s.editor.is_none()));
            assert_eq!(
                update!(|s: &mut Desk, _, _| s.page.issue(419).title),
                $title
            );
            key!("e");
            edit_text!("Discard me");
            key!("escape");
            key!("enter");
            key!("secondary-r");
            assert_eq!(
                update!(|s: &mut Desk, _, _| s.page.issue(419).title),
                $title
            );
        }};
    }
    let initial = state!();
    key!("h");
    assert!(update!(|s: &mut Desk, _, _| s.help));
    ctx.capture_screenshot(handle.into())
        .unwrap()
        .save("help.png")
        .unwrap();
    key!("escape");
    assert!(!update!(|s: &mut Desk, _, _| s.help));
    assert_eq!(state!(), initial);
    click!(193., 73.);
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.tasks.as_ref().unwrap().ids.clone()),
        [400, 402, 419, 423, 421, 410, 431]
    );
    ctx.capture_screenshot(handle.into())
        .unwrap()
        .save("next-tasks.png")
        .unwrap();
    key!("down");
    key!("escape");
    assert_eq!(state!(), initial);
    key!("n");
    click!(201., 250.);
    assert_eq!(state!(), initial);
    assert!(update!(|s: &mut Desk, _, _| s.tasks.is_none()));
    let y = |s: &mut Desk| s.list.bounds_for_item(4).unwrap().origin.y;
    let child = update!(|s: &mut Desk, _, _| y(s));
    key!("down");
    ctx.run_until_parked();
    ctx.capture_screenshot(handle.into()).unwrap();
    assert_eq!(state!().1, 423);
    assert_eq!(child, update!(|s: &mut Desk, _, _| y(s)));
    click_row!(190., 3);
    assert_eq!(state!(), (400, 419, None, false, 11));
    println!(
        "Child movement on explicit toggle {:?}",
        child - update!(|s: &mut Desk, _, _| y(s))
    );
    assert_eq!(child - update!(|s: &mut Desk, _, _| y(s)), px(36.));
    click_row!(190., 3);
    assert_eq!(state!(), (400, 419, Some(419), false, 11));
    click_row!(61., 3);
    assert_eq!(state!(), (400, 419, Some(419), false, 9));
    click_row!(61., 3);
    assert_eq!(state!().4, 11);
    click!(148., 273.);
    assert_eq!(state!(), (500, 514, Some(514), false, 8));
    ctx.capture_screenshot(handle.into())
        .unwrap()
        .save("storage.png")
        .unwrap();
    click!(131., 25.);
    assert_eq!(state!(), (400, 419, Some(419), false, 11));
    key!("left");
    assert_eq!(state!().4, 9);
    key!("o");
    assert_eq!(state!(), (500, 514, Some(514), false, 8));
    assert_eq!(update!(|s: &mut Desk, _, _| s.tabs.len()), 2);
    key!("alt-left");
    assert_eq!(state!(), (400, 419, Some(419), false, 9));
    key!("right");
    key!("l");
    assert_eq!(state!().4, 9);
    key!("l");
    assert_eq!(state!().4, 11);
    click!(104., 73.);
    assert_eq!(state!(), (400, 419, Some(419), true, 11));
    ctx.capture_screenshot(handle.into())
        .unwrap()
        .save("graph.png")
        .unwrap();
    let linked = update!(|s: &mut Desk, _, _| s.page.links_for(419)[0].0);
    assert_ne!(linked, 514);
    click!(823., 260.);
    assert_eq!(state!(), (400, linked, Some(linked), true, 11));
    click!(39., 73.);
    assert_eq!(state!(), (400, linked, Some(linked), false, 11));
    click_row!(190., 3);
    assert_eq!(state!(), (400, 419, Some(419), false, 11));
    click!(937., 74.);
    assert_eq!(state!().4, 9);
    click!(937., 74.);
    assert_eq!(state!().4, 11);
    click_row!(942., 3);
    // The open details stay, and the line that names the filter moves the rows down.
    assert_eq!(state!(), (400, 419, Some(419), false, 4));
    click_row!(944., 2);
    assert_eq!(state!().4, 11);
    click!(820., 24.);
    update!(|s: &mut Desk, w: &mut Window, cx: &mut Context<Desk>| s
        .input
        .update(cx, |i, cx| i.replace_text_in_range(None, "checksum", w, cx)));
    ctx.run_until_parked();
    assert_eq!(state!(), (400, 423, None, false, 6));
    ctx.capture_screenshot(handle.into())
        .unwrap()
        .save("checksum.png")
        .unwrap();
    key!("escape");
    click!(104., 73.);
    assert_eq!(state!(), (400, 423, None, true, 6));
    key!("down");
    key!("down");
    assert_eq!(state!(), (400, 428, None, true, 6));
    click!(39., 73.);
    assert_eq!(state!(), (400, 428, None, false, 6));
    key!("enter");
    assert_eq!(state!().2, Some(428));
    key!("escape");
    assert_eq!(state!().2, None);
    click!(356., 25.);
    assert_eq!(state!().0, 500);
    click!(131., 25.);
    assert_eq!(state!(), (400, 428, None, false, 6));
    assert!(update!(|s: &mut Desk, w: &mut Window, _| s
        .focus
        .is_focused(w)));
    key!("enter");
    key!("alt-right");
    assert_eq!(state!().0, 500);
    key!("alt-left");
    assert_eq!(state!(), (400, 428, Some(428), false, 6));
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.page.query.clone()),
        "checksum"
    );
    key!("secondary-w");
    assert_eq!(state!().0, 500);
    key!("secondary-w");
    assert_eq!(update!(|s: &mut Desk, _, _| s.tabs.clone()), [500]);
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.notice),
        Some("Keep one tab open")
    );
    key!("secondary-[");
    assert_eq!(state!(), (400, 428, Some(428), false, 6));
    assert_eq!(update!(|s: &mut Desk, _, _| s.tabs.clone()), [500, 400]);
    key!("secondary-]");
    assert_eq!(state!().0, 500);
    key!("secondary-2");
    assert_eq!(state!().0, 400);
    assert!(update!(|s: &mut Desk, _, _| s.forward.is_empty()));
    key!("/");
    assert!(update!(|s: &mut Desk,
                     w: &mut Window,
                     cx: &mut Context<Desk>| s
        .input
        .read(cx)
        .focus_handle(cx)
        .is_focused(w)));
    key!("alt-right");
    assert_eq!(state!().0, 400);
    key!("escape");
    assert!(update!(|s: &mut Desk, w: &mut Window, _| s
        .focus
        .is_focused(w)));
    update!(|s: &mut Desk, w: &mut Window, cx: &mut Context<Desk>| {
        s.input.update(cx, |i, cx| {
            i.replace_text_in_range(Some(0..8), "no such issue", w, cx)
        });
    });
    ctx.run_until_parked();
    assert_eq!(state!().4, 0);
    key!("enter");
    assert_eq!(state!().2, None);
    key!("n");
    key!("down");
    key!("escape");
    assert_eq!(state!().4, 0);
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.page.query.clone()),
        "no such issue"
    );
    update!(|s: &mut Desk, w: &mut Window, cx: &mut Context<Desk>| {
        s.input.update(cx, |i, cx| {
            i.replace_text_in_range(Some(0..13), "checksum", w, cx);
            i.replace_text_in_range(Some(0..8), "Ben Wu", w, cx);
        });
    });
    ctx.run_until_parked();
    assert_eq!(state!(), (400, 428, None, false, 3));
    // The status filter joins the search, and the same key takes it away.
    key!("s");
    assert_eq!(update!(|s: &mut Desk, _, _| s.page.query.clone()), "Ben Wu");
    assert!(update!(|s: &mut Desk, _, _| s
        .page
        .arrangement
        .filters
        .has(Facet::Status, &Choice::Name("Done".into()))));
    key!("s");
    assert!(update!(|s: &mut Desk, _, _| s
        .page
        .arrangement
        .filters
        .is_empty()));
    key!("r");
    assert_eq!(state!().4, 11);
    key!("end");
    key!("enter");
    let sample = state!();
    let history_before =
        update!(|s: &mut Desk, _, _| (s.tabs.clone(), s.history.len(), s.forward.len()));
    click!(940., 634.);
    assert!(update!(|s: &mut Desk, _, _| s.trial.confirming()));
    key!("escape");
    assert!(!update!(|s: &mut Desk, _, _| s.trial.confirming()));
    assert_eq!(state!(), sample);
    key!("secondary-shift-g");
    assert!(update!(|s: &mut Desk, _, _| s.trial.confirming()));
    key!("enter");
    assert_eq!(state!(), (400, 419, Some(419), false, 11));
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.page.issue(419).key),
        "team/relay#419"
    );
    ctx.capture_screenshot(handle.into())
        .unwrap()
        .save("github.png")
        .unwrap();
    click!(737., 634.);
    assert!(update!(|s: &mut Desk, _, _| matches!(
        s.editor,
        Some(edit::Editor::Permission(None))
    )));
    ctx.capture_screenshot(handle.into())
        .unwrap()
        .save("enable-edits.png")
        .unwrap();
    key!("escape");
    exercise_edit!("Resume interrupted uploads", "github-edit.png");
    key!("o");
    assert_eq!(state!(), (500, 514, Some(514), false, 8));
    key!("n");
    key!("secondary-r");
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.tasks.as_ref().unwrap().ids[0]),
        500
    );
    key!("escape");
    key!("alt-left");
    assert_eq!(state!().1, 419);
    key!("secondary-r");
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.notice),
        Some("GitHub sample refreshed")
    );
    key!("/");
    update!(|s: &mut Desk, w: &mut Window, cx: &mut Context<Desk>| {
        s.input
            .update(cx, |i, cx| i.replace_text_in_range(None, "checksum", w, cx));
    });
    ctx.run_until_parked();
    assert_eq!(state!(), (400, 423, None, false, 6));
    key!("escape");
    key!("g");
    key!("down");
    key!("down");
    key!("g");
    assert_eq!(state!(), (400, 428, None, false, 6));
    key!("secondary-shift-g");
    assert_eq!(state!(), sample);
    assert_eq!(
        update!(|s: &mut Desk, _, _| (s.tabs.clone(), s.history.len(), s.forward.len())),
        history_before
    );
    assert_eq!(update!(|s: &mut Desk, _, _| s.page.issue(419).key), "#419");
    key!("secondary-shift-j");
    key!("escape");
    assert_eq!(state!(), sample);
    key!("secondary-shift-j");
    key!("enter");
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.page.issue(419).key),
        "REL-419"
    );
    ctx.capture_screenshot(handle.into())
        .unwrap()
        .save("jira.png")
        .unwrap();
    exercise_edit!("Resume a paused transfer", "jira-edit.png");
    key!("n");
    ctx.capture_screenshot(handle.into())
        .unwrap()
        .save("jira-tasks.png")
        .unwrap();
    key!("secondary-r");
    key!("down");
    key!("up");
    key!("enter");
    assert_eq!(state!().1, 419);
    key!("o");
    assert_eq!(state!().1, 514);
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.page.issue(514).key),
        "STORE-514"
    );
    key!("n");
    key!("secondary-r");
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.tasks.as_ref().unwrap().ids[0]),
        500
    );
    key!("escape");
    key!("alt-left");
    assert_eq!(state!().1, 419);
    key!("secondary-r");
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.notice),
        Some("Jira sample refreshed")
    );
    key!("/");
    update!(|s: &mut Desk, w: &mut Window, cx: &mut Context<Desk>| {
        s.input
            .update(cx, |i, cx| i.replace_text_in_range(None, "checksum", w, cx));
    });
    ctx.run_until_parked();
    assert_eq!(state!(), (400, 423, None, false, 6));
    key!("escape");
    key!("g");
    key!("down");
    key!("down");
    key!("g");
    assert_eq!(state!(), (400, 428, None, false, 6));
    key!("secondary-shift-j");
    assert_eq!(state!(), sample);
    let before = state!();
    let history = update!(|s: &mut Desk, _, _| s.history.len());
    update!(|s: &mut Desk, w, cx| s.do_it(DeskAction::Jump(9999), w, cx));
    assert_eq!(state!(), before);
    assert_eq!(update!(|s: &mut Desk, _, _| s.history.len()), history);
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.notice),
        Some("Issue unavailable")
    );
    update!(|s: &mut Desk, w, cx| {
        let link = Link {
            from: 419,
            target: Err("Could not load linked issue"),
            label: "Blocked by",
        };
        s.page = Page::from_issues(&ALL, &[link], Completeness::Complete, 419).unwrap();
        s.refresh(None);
        let linked = s.page.links_for(419)[0].0;
        s.do_it(DeskAction::Jump(linked), w, cx);
        assert_eq!(s.notice, Some("Could not load linked issue"));
        assert_eq!(s.page.root, 400);
        assert_eq!(s.history.len(), history);
    });
    let mut narrow = None;
    let small = ctx
        .open_window(size(px(640.), px(380.)), |w, cx| {
            let view = cx.new(|cx| Desk::new(w, cx));
            narrow = Some(view.clone());
            cx.new(|cx| base::Root::new(view, w, cx))
        })
        .unwrap();
    ctx.run_until_parked();
    ctx.capture_screenshot(small.into())
        .unwrap()
        .save("compact.png")
        .unwrap();
    let nv = narrow.unwrap();
    // The switch for linked issues ends at the right margin. This is near its left end.
    click!(530., 73., small);
    assert!(!ctx.update(|cx| nv.read(cx).page.links));
    click!(530., 73., small);
    assert!(ctx.update(|cx| nv.read(cx).page.links));
    let mut pan = point(px(0.), px(0.));
    for action in [
        DeskAction::Toggle(linked),
        DeskAction::Graph(true),
        DeskAction::Jump(linked),
        DeskAction::Back,
    ] {
        ctx.update_window(small.into(), |_, w, cx| {
            nv.update(cx, |s, cx| s.do_it(action, w, cx))
        })
        .unwrap();
        ctx.run_until_parked();
        let shot = ctx.capture_screenshot(small.into()).unwrap();
        let offset = ctx.update(|cx| nv.read(cx).pan.offset());
        if matches!(action, DeskAction::Graph(true)) {
            assert!(offset.x <= px(-108.), "{offset:?}");
            pan = offset;
        }
        if matches!(action, DeskAction::Back) {
            assert_eq!(offset, pan);
            shot.save("compact-graph.png").unwrap()
        }
    }
    macro_rules! narrow_action {
        ($action:expr) => {{
            ctx.update_window(small.into(), |_, w, cx| {
                nv.update(cx, |s, cx| s.do_it($action, w, cx))
            })
            .unwrap();
            ctx.run_until_parked();
            ctx.capture_screenshot(small.into()).unwrap();
        }};
    }
    ctx.update(|cx| nv.read(cx).pan.set_offset(Point::default()));
    narrow_action!(DeskAction::Jump(9999));
    assert_eq!(ctx.update(|cx| nv.read(cx).pan.offset()), Point::default());
    narrow_action!(DeskAction::Graph(false));
    narrow_action!(DeskAction::Move(431));
    narrow_action!(DeskAction::Toggle(431));
    let top = ctx.update(|cx| {
        let s = nv.read(cx);
        let bottom = s.list.bounds_for_item(10).unwrap().bottom();
        assert!(bottom <= px(347.), "bottom {bottom:?}");
        s.list.logical_scroll_top()
    });
    assert!(top.item_ix > 0);
    narrow_action!(DeskAction::Refresh);
    narrow_action!(DeskAction::Tab(500));
    narrow_action!(DeskAction::Back);
    ctx.update(|cx| {
        let s = nv.read(cx);
        assert_eq!(s.list.logical_scroll_top(), top);
        assert_eq!(s.page.opened, Some(431));
    });
    narrow_action!(DeskAction::TrialSetup);
    narrow_action!(DeskAction::Connect);
    ctx.capture_screenshot(small.into())
        .unwrap()
        .save("github-compact.png")
        .unwrap();
    macro_rules! workflow {
        ($step:literal, $actual:expr, $expected:expr) => {
            assert_eq!(
                $actual, $expected,
                "Native {} (left = actual, right = expected)",
                $step
            );
        };
    }
    macro_rules! trial_search {
        ($query:literal) => {{
            ctx.update_window(small.into(), |_, w, cx| {
                nv.update(cx, |s, cx| {
                    s.input.update(cx, |i, cx| {
                        i.focus(w, cx);
                        i.replace_text_in_range(Some(0..i.value().len()), $query, w, cx);
                    })
                })
            })
            .unwrap();
            ctx.run_until_parked();
            ctx.capture_screenshot(small.into()).unwrap();
        }};
    }
    narrow_action!(DeskAction::Fold(410));
    trial_search!("team/relay");
    narrow_action!(DeskAction::Toggle(419));
    ctx.update(|cx| {
        nv.read(cx).list.scroll_to(ListOffset {
            item_ix: 1,
            offset_in_item: px(4.),
        })
    });
    ctx.capture_screenshot(small.into()).unwrap();
    ctx.update(|cx| check_review_order(&nv.read(cx).page));
    let relay_position = |s: &Desk| {
        (
            s.page.root,
            s.page.selected,
            s.page.opened,
            s.page.query.clone(),
            s.page.folded.clone(),
            s.list.logical_scroll_top(),
        )
    };
    let before_jump = ctx.update(|cx| {
        let s = nv.read(cx);
        workflow!(
            "cross-repository child",
            s.page.issue(423).key,
            "team/storage#423"
        );
        workflow!(
            "Relay path",
            s.page.ancestors(423),
            Some(vec![400, 402, 419])
        );
        workflow!(
            "blocker",
            s.page.blockers(419),
            "Blocked by team/storage#514"
        );
        workflow!(
            "Relay position",
            (
                s.page.selected,
                s.page.opened,
                s.page.query.as_str(),
                s.page.folded.contains(&410)
            ),
            (419, Some(419), "team/relay", true)
        );
        let top = s.list.logical_scroll_top();
        workflow!("scroll before jump", top.item_ix, 1);
        relay_position(s)
    });
    let blocker = ctx.update(|cx| nv.read(cx).page.links_for(419).first().map(|&(id, _)| id));
    workflow!("blocker link available", blocker.is_some(), true);
    narrow_action!(DeskAction::Jump(blocker.unwrap()));
    ctx.update(|cx| {
        let s = nv.read(cx);
        workflow!("Storage tab", s.tabs.as_slice(), &[400, 500]);
        workflow!(
            "Storage destination",
            (s.page.root, s.page.selected, s.page.opened),
            (500, 514, Some(514))
        );
        workflow!(
            "Storage ancestry",
            s.page.ancestors(514),
            Some(vec![500, 512])
        );
    });
    narrow_action!(DeskAction::Back);
    workflow!(
        "Back to Relay",
        ctx.update(|cx| relay_position(nv.read(cx))),
        before_jump
    );
    let history = ctx.update(|cx| nv.read(cx).history.len());
    narrow_action!(DeskAction::Jump(9999));
    ctx.update(|cx| {
        let s = nv.read(cx);
        workflow!("missing target notice", s.notice, Some("Issue unavailable"));
        workflow!("missing target position", relay_position(s), before_jump);
        workflow!("missing target history", s.history.len(), history);
    });
    trial_search!("checksum");
    ctx.update(|cx| {
        let s = nv.read(cx);
        workflow!(
            "checksum rows",
            s.rows
                .iter()
                .map(|row| (row.id, row.depth))
                .collect::<Vec<_>>(),
            [(400, 0), (402, 1), (419, 2), (423, 3), (410, 1), (428, 2)]
        );
    });
    narrow_action!(DeskAction::Disconnect);
    narrow_action!(DeskAction::Help);
    ctx.capture_screenshot(small.into())
        .unwrap()
        .save("help-compact.png")
        .unwrap();
    narrow_action!(DeskAction::Help);
    narrow_action!(DeskAction::JiraSetup);
    narrow_action!(DeskAction::Connect);
    ctx.capture_screenshot(small.into())
        .unwrap()
        .save("jira-compact.png")
        .unwrap();
    narrow_action!(DeskAction::Tasks);
    ctx.capture_screenshot(small.into())
        .unwrap()
        .save("compact-tasks.png")
        .unwrap();
    narrow_action!(DeskAction::Tasks);
    narrow_action!(DeskAction::Disconnect);
    narrow_action!(DeskAction::Tasks);
    narrow_action!(DeskAction::Tasks);
    ctx.update(|cx| {
        let s = nv.read(cx);
        assert_eq!(s.list.logical_scroll_top(), top);
        assert_eq!(s.page.opened, Some(431));
        assert_eq!(s.page.issue(431).key, "#431");
    });
    narrow_action!(DeskAction::Fold(410));
    ctx.update(|cx| {
        assert_eq!(nv.read(cx).page.selected, 410);
        assert_eq!(nv.read(cx).page.opened, None);
    });
    update!(|s: &mut Desk, _, cx: &mut Context<Desk>| {
        let mut issues = ALL.to_vec();
        let item = issues.iter_mut().find(|i| i.id == 419).unwrap();
        item.body = Description::Rich(
            "First line\nSecond line\nThird line\nFourth line\nFifth line\nSixth line\nLast line"
                .into(),
        );
        s.page = Page::from_issues(&issues, &[], Completeness::Complete, 419).unwrap();
        s.refresh(None);
        cx.notify();
    });
    ctx.run_until_parked();
    ctx.capture_screenshot(handle.into()).unwrap();
    key!("pagedown");
    let offset = update!(|s: &mut Desk, _, _| s.body_scroll.offset());
    assert!(offset.y < px(0.), "long description must scroll");
    key!("secondary-1");
    assert_eq!(state!().0, 500);
    key!("alt-left");
    assert_eq!(update!(|s: &mut Desk, _, _| s.body_scroll.offset()), offset);
    key!("pageup");
    assert_eq!(
        update!(|s: &mut Desk, _, _| s.body_scroll.offset().y),
        px(0.)
    );
    update!(|s: &mut Desk, _, _| {
        s.history.clear();
        s.forward.clear();
        let unchanged = s.list.logical_scroll_top();
        assert_eq!(s.navigate(DeskAction::Back).unwrap(), unchanged);
        assert_eq!(s.navigate(DeskAction::Forward).unwrap(), unchanged);
        assert_eq!(s.navigate(DeskAction::Tab(400)).unwrap(), unchanged);
        assert!(s.history.is_empty() && s.forward.is_empty());
        for ix in 0..101 {
            s.navigate(DeskAction::Tab(if ix % 2 == 0 { 500 } else { 400 }))
                .unwrap();
        }
        assert_eq!(s.history.len(), 100);
        assert_eq!(s.history[0].page.root, 500);
    });
    println!("Native interactions passed");
}

#[cfg(test)]
mod tests {
    use super::{Desk, base, px, size};
    use crate::desk::MORE;
    use crate::model::{ALL, Completeness, Description, Gaps, Page};
    use gpui_kit::{AppContext, TestAppContext, VisualTestContext};
    use serde_json::Value;

    fn tree(visual: &mut VisualTestContext) -> Value {
        visual.run_until_parked();
        visual.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap()
        })
    }

    fn node<'a>(tree: &'a Value, role: &str, label: &str) -> &'a Value {
        tree["nodes"]
            .as_object()
            .unwrap()
            .values()
            .map(|n| &n["aria"])
            .find(|n| {
                n["role"] == role && n["label"].as_str().is_some_and(|s| s.starts_with(label))
            })
            .unwrap_or_else(|| panic!("Missing {role} {label}"))
    }

    fn focused(tree: &Value) -> &Value {
        &tree["nodes"][tree["active_descendant_focus"].as_str().unwrap()]["aria"]
    }

    #[cfg(feature = "pilot")]
    #[gpui_kit::test]
    fn live_pilot_navigation_and_failed_refresh(cx: &mut TestAppContext) {
        use crate::model::Provider;
        use crate::pilot::Session;
        cx.update(gpui_kit::init);
        let page = |body: &str| {
            let rows = serde_json::from_value(serde_json::json!([
                {"key":"TEST-1","id":"901","title":"Parent","status":"Open","who":"Test","done":false},
                {"key":"TEST-2","id":"902","title":"Child","parent":"TEST-1","body":body,"status":"Open","who":"Test","done":false}
            ])).unwrap();
            crate::live::jira_page(rows).unwrap()
        };
        let mut reads = [Err("network"), Ok(page("Updated details"))].into_iter();
        let session = Session::new(move || reads.next().unwrap());
        let mut desk = None;
        let win = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let view =
                cx.new(|cx| Desk::pilot(w, cx, (session, Provider::Jira, page("First details"))));
            desk = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let desk = desk.unwrap();
        let mut v = VisualTestContext::from_window(win.into(), cx);
        v.simulate_accessibility_activation();
        node(&tree(&mut v), "Tab", "TEST-1");
        v.simulate_keystrokes("left");
        assert_eq!(v.update(|_, cx| desk.read(cx).rows.len()), 1);
        v.simulate_keystrokes("right down e");
        v.update(|_, cx| {
            let s = desk.read(cx);
            assert!(s.editor.is_none() && !s.editable());
            assert_eq!(s.page.selected, 902);
        });
        v.simulate_keystrokes("/ c h i l d escape enter");
        node(&tree(&mut v), "Paragraph", "First details");
        v.simulate_keystrokes("o");
        tree(&mut v);
        assert!(v.update(|_, cx| desk.read(cx).page.query.is_empty()));
        v.simulate_keystrokes("alt-left secondary-r");
        let failed = tree(&mut v);
        node(&failed, "Status", "Refresh failed");
        node(&failed, "Paragraph", "First details");
        v.simulate_keystrokes("secondary-r");
        let updated = tree(&mut v);
        node(&updated, "Status", "Live tree refreshed");
        node(&updated, "Paragraph", "Updated details");
        v.update(|_, cx| {
            let s = desk.read(cx);
            assert!(s.trial.stale.is_none());
            assert_eq!(s.page.selected, 902);
            assert_eq!(s.page.opened, Some(902));
            assert_eq!(s.page.query, "child");
        });
    }

    #[cfg(feature = "pilot")]
    #[gpui_kit::test]
    fn a_direct_launch_takes_in_a_partial_tree(cx: &mut TestAppContext) {
        use crate::{model::Provider, pilot::Session};
        cx.update(gpui_kit::init);
        let page = |title: &str, partial: bool| {
            let links = serde_json::json!([
                {"key":"OPS-3","id":"903","title":"Elsewhere","label":"blocks","direction":"outward"}
            ]);
            let links = if partial { serde_json::json!([]) } else { links };
            let rows = serde_json::from_value(serde_json::json!([
                {"key":"TEST-1","id":"901","title":"Parent","status":"Open","who":"Test",
                    "done":false,"more":partial},
                {"key":"TEST-2","id":"902","title":title,"parent":"TEST-1","status":"Open",
                    "who":"Test","done":false,"childrenIncomplete":partial,
                    "linksIncomplete":partial,"links":links}
            ]));
            crate::live::jira_page(rows.unwrap()).unwrap()
        };
        let fresh = page("Renamed", true);
        let session = Session::new(move || Ok(fresh.clone()));
        let mut desk = None;
        let win = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let first = (session, Provider::Jira, page("Child", false));
            let view = cx.new(|cx| Desk::pilot(w, cx, first));
            desk = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let mut v = VisualTestContext::from_window(win.into(), cx);
        v.simulate_accessibility_activation();
        tree(&mut v);
        v.simulate_keystrokes("secondary-r");
        let updated = tree(&mut v);
        node(&updated, "TreeItem", "TEST-2 Children unavailable · Renamed");
        node(&updated, "Status", MORE);
        v.update(|_, cx| {
            let s = desk.unwrap().read(cx);
            assert!(s.trial.stale.is_none());
            // A link that couldn't be read this time doesn't look removed.
            assert_eq!(s.page.links_for(902).len(), 1);
        });
    }

    #[cfg(feature = "pilot")]
    fn exercise_link(cx: &mut TestAppContext, source: Page, target: Page, refreshed: Page) {
        use crate::pilot::Session;
        cx.update(gpui_kit::init);
        let provider = source
            .issue(source.root)
            .identity
            .project
            .connection
            .provider;
        let source_id = source.root;
        let target_id = target.root;
        let source_key = source.issue(source_id).key;
        let target_key = target.issue(target_id).key;
        let mut reads = [
            Ok(target.clone()),
            Err("Issue repository is not selected"),
            Ok(target),
            Ok(refreshed),
        ]
        .into_iter();
        let session = Session::routed(move |issue| {
            assert_eq!(issue.unwrap().id, target_id);
            reads.next().expect("an open tree should be reused")
        });
        let mut desk = None;
        let win = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let view = cx.new(|cx| Desk::pilot(w, cx, (session, provider, source)));
            desk = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let desk = desk.unwrap();
        let mut v = VisualTestContext::from_window(win.into(), cx);
        v.simulate_accessibility_activation();
        v.simulate_keystrokes("left / t a r g e t escape enter");
        node(&tree(&mut v), "Button", "Follow");
        let check_source = |v: &mut VisualTestContext| {
            v.update(|_, cx| {
                let s = desk.read(cx);
                assert_eq!(s.page.root, source_id);
                assert_eq!(s.page.query, "target");
                assert!(s.page.folded.contains(&source_id));
                assert_eq!(s.page.opened, Some(s.page.selected));
                assert_eq!(s.page.issue(s.page.selected).key, target_key);
            })
        };
        v.update(|w, cx| {
            desk.update(cx, |s, wcx| {
                let row = s.page.selected;
                s.do_it(super::DeskAction::Jump(row), w, wcx);
                s.do_it(super::DeskAction::Move(row), w, wcx);
            })
        });
        tree(&mut v);
        check_source(&mut v);
        v.simulate_keystrokes("o");
        node(&tree(&mut v), "Status", "Issue repository is not selected");
        check_source(&mut v);
        v.update(|_, cx| assert!(desk.read(cx).history.is_empty()));
        v.simulate_keystrokes("o");
        let opened = tree(&mut v);
        node(&opened, "Tab", &source_key);
        node(&opened, "Tab", &target_key);
        node(&opened, "Paragraph", "First details");
        v.simulate_keystrokes("secondary-r");
        node(&tree(&mut v), "Paragraph", "Updated details");
        v.simulate_keystrokes("alt-left");
        tree(&mut v);
        check_source(&mut v);
        v.simulate_keystrokes("alt-right");
        node(&tree(&mut v), "Paragraph", "Updated details");
        v.simulate_keystrokes("secondary-w");
        tree(&mut v);
        check_source(&mut v);
        v.update(|_, cx| assert_eq!(desk.read(cx).tabs, [source_id]));
        v.simulate_keystrokes("alt-left");
        node(&tree(&mut v), "Paragraph", "Updated details");
        v.simulate_keystrokes("secondary-1 o");
        node(&tree(&mut v), "Paragraph", "Updated details");
        v.update(|_, cx| assert_eq!(desk.read(cx).tabs, [source_id, target_id]));
    }

    #[cfg(feature = "pilot")]
    #[gpui_kit::test]
    fn jira_cross_project_navigation(cx: &mut TestAppContext) {
        let page = |key: &str, id: &str, body: &str, links: Value| {
            crate::live::jira_page(
                serde_json::from_value(serde_json::json!([{
                    "key":key,"id":id,"title":"Task","status":"Open","who":"Test","done":false,
                    "body":body,"links":links
                }]))
                .unwrap(),
            )
            .unwrap()
        };
        let source = page(
            "APP-1",
            "90",
            "Source",
            serde_json::json!([{
                "key":"DB-1", "id":"91","title":"Target","label":"is blocked by","direction":"inward","done":false
            }]),
        );
        assert_eq!(source.rows()[1].relation, Some("← is blocked by"));
        exercise_link(
            cx,
            source,
            page("DB-1", "91", "First details", serde_json::json!([])),
            page("DB-1", "91", "Updated details", serde_json::json!([])),
        );
    }

    #[cfg(feature = "pilot")]
    #[gpui_kit::test]
    fn github_cross_repository_navigation(cx: &mut TestAppContext) {
        let issue = |repo: &str, id: usize, title: &str, body: &str, count: usize| {
            serde_json::json!({
                "id":id,"number":1,"title":title,"body":body,"html_url":format!("https://github.com/Team/{repo}/issues/1"),
                "state":"open","labels":[],"comments":0,"assignees":[],"sub_issues_summary":{"total":0},
                "issue_dependencies_summary":{"blocked_by":count,"blocking":0}
            })
        };
        let source = crate::live::github_for("account", "team/app", 1, &mut |path| {
            Ok(match path {
                "/repos/team/app/issues/1" => issue("App", 90, "Source", "Source", 1),
                "/repos/team/app/issues/1/dependencies/blocked_by?per_page=100&page=1" => {
                    serde_json::json!([issue("Db", 91, "Target", "Preview", 0)])
                }
                _ => panic!("unexpected GET {path}"),
            })
        })
        .unwrap();
        let target = |body| {
            crate::live::github_for("account", "team/db", 1, &mut |_| {
                Ok(issue("Db", 91, "Target", body, 0))
            })
            .unwrap()
        };
        exercise_link(
            cx,
            source,
            target("First details"),
            target("Updated details"),
        );
    }

    #[cfg(feature = "review")]
    #[gpui_kit::test]
    fn review_startup(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut desk = None;
        let win = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let view = cx.new(|cx| Desk::review(w, cx));
            desk = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let mut v = VisualTestContext::from_window(win.into(), cx);
        v.simulate_accessibility_activation();
        let desk = desk.unwrap();
        if option_env!("CANOPY_LARGE_TREE").is_some() {
            let (_, fixture) = crate::desk::trial::large_review_page();
            v.update(|_, cx| {
                let mut page = desk.read(cx).page.clone();
                assert_eq!(page.rows().len(), 10101);
                assert_eq!(page.selected, page.root);
                assert_eq!(page.opened, None);
                for (query, field) in [("", "rows"), ("region 3", "filtered")] {
                    page.search(query.into());
                    let actual = page
                        .rows()
                        .iter()
                        .map(|row| (page.issue(row.id).key.clone(), row.depth))
                        .collect::<Vec<_>>();
                    assert_eq!(serde_json::to_value(actual).unwrap(), fixture[field]);
                }
                page.search(String::new());
                let branch = page.rows()[1].id;
                page.fold(branch);
                let collapsed: Vec<_> = page
                    .rows()
                    .iter()
                    .map(|r| (page.issue(r.id).key, r.depth))
                    .collect();
                let mut expected = fixture["rows"].as_array().unwrap().clone();
                expected.drain(2..102);
                assert_eq!(
                    serde_json::to_value(collapsed).unwrap(),
                    serde_json::Value::Array(expected)
                );
                page.fold(branch);
                assert_eq!(page.rows().len(), 10101);
                assert!(!desk.read(cx).trial.can_edit());
            });
            v.simulate_keystrokes("secondary-r");
            v.update(|_, cx| {
                let state = desk.read(cx);
                assert_eq!(state.rows.len(), 10101);
                let refreshed: Vec<_> = state
                    .rows
                    .iter()
                    .map(|r| (state.page.issue(r.id).key, r.depth))
                    .collect();
                assert_eq!(serde_json::to_value(refreshed).unwrap(), fixture["rows"]);
                let issue = state.page.issue(state.rows[2].id);
                assert_eq!(issue.key, "sample/project-0#102");
                assert!(issue.title.starts_with("Updated 27:"));
                assert_eq!(state.page.selected, state.page.root);
            });
            return;
        }
        v.update(|_, cx| super::check_review_order(&desk.read(cx).page));
        for keys in ["", "e", "secondary-shift-g", "secondary-shift-j", "secondary-r"] {
            if !keys.is_empty() {
                v.simulate_keystrokes(keys);
            }
            let state = tree(&mut v);
            assert!(!state.to_string().contains("Enable sample edits"));
            v.update(|_, cx| {
                let s = desk.read(cx);
                assert_eq!(s.tabs, [400, 500]);
                assert_eq!(
                    (s.page.root, s.page.selected, s.page.opened),
                    (400, 419, Some(419))
                );
                assert_eq!(s.page.issue(419).key, "team/relay#419");
                assert_eq!(s.rows.len(), 11);
                assert!(s.trial.connected() && !s.trial.can_edit() && s.editor.is_none());
            });
        }
        v.simulate_keystrokes("o");
        tree(&mut v);
        v.update(|_, cx| {
            assert_eq!(
                desk.read(cx).page.issue(desk.read(cx).page.selected).key,
                "team/storage#514"
            )
        });
    }

    #[gpui_kit::test]
    fn help_is_account_free_and_never_renders_workspace_data(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
            let view = cx.new(|cx| Desk::new(w, cx));
            base::Root::new(view, w, cx)
        });
        let mut v = VisualTestContext::from_window(window.into(), cx);
        v.simulate_accessibility_activation();
        for (keys, session) in [
            ("", "Local sample"),
            ("secondary-shift-g enter", "GitHub sample"),
            ("secondary-shift-j enter", "Jira sample"),
        ] {
            if !keys.is_empty() {
                v.simulate_keystrokes(keys);
            }
            let before = tree(&mut v);
            node(&before, "Button", "Help");
            v.simulate_keystrokes("h");
            let help = tree(&mut v);
            node(&help, "Dialog", "Canopy help");
            node(
                &help,
                "Status",
                "Updates unavailable in this offline sample.",
            );
            node(&help, "Paragraph", "If setup fails");
            for field in [
                format!("Build: {}", env!("CARGO_PKG_VERSION")),
                format!("OS: {}", std::env::consts::OS),
                format!("CPU: {}", std::env::consts::ARCH),
                format!("Session: {session}"),
                "Updates: Unavailable".into(),
            ] {
                node(&help, "Paragraph", &field);
            }
            let dump = help.to_string();
            for private in [
                "team/relay",
                "REL-419",
                "Mira Chen",
                "mira-chen",
                "sample-user",
                "Recover interrupted transfers",
                "/Users/",
                "/home/",
            ] {
                assert!(!dump.contains(private), "{private}");
            }
            v.simulate_keystrokes("escape");
            let restored = tree(&mut v);
            let selected = |t: &Value| focused(t)["label"].clone();
            assert_eq!(selected(&before), selected(&restored));
            if !keys.is_empty() {
                v.simulate_keystrokes(keys.split_once(' ').unwrap().0);
                tree(&mut v);
            }
        }
    }

    #[gpui_kit::test]
    fn duplicate_sessions_scaling_and_close_with_draft(cx: &mut TestAppContext) {
        use super::edit::Editor;
        cx.update(gpui_kit::init);
        let mut open = || {
            let mut desk = None;
            let win = cx.open_window(size(px(700.), px(420.)), |w, cx| {
                let view = cx.new(|cx| Desk::new(w, cx));
                desk = Some(view.clone());
                base::Root::new(view, w, cx)
            });
            (win, desk.unwrap())
        };
        let (first, desk) = open();
        let (second, other) = open();
        let mut v = VisualTestContext::from_window(first.into(), cx);
        v.simulate_accessibility_activation();
        v.update(|w, _| w.activate_window());
        tree(&mut v);
        assert!(v.simulate_close());
        v.simulate_keystrokes("secondary-shift-g enter");
        tree(&mut v);
        v.simulate_keystrokes("e enter e");
        tree(&mut v);
        assert!(v.simulate_close());
        v.update(|w, cx| {
            let Some(Editor::Field { input, .. }) = &desk.read(cx).editor else {
                panic!("expected editor")
            };
            input
                .clone()
                .update(cx, |i, cx| i.set_value("Unsaved issue", w, cx));
            assert!(!other.read(cx).trial.connected());
            assert!(other.read(cx).editor.is_none());
            assert_eq!(other.read(cx).page.issue(419).key, "#419");
        });
        v.deactivate_window();
        v.update(|w, _| w.activate_window());
        for scale in [1.25, 2., 1., 1.25] {
            v.simulate_scale_factor_change(scale);
            tree(&mut v);
            v.update(|w, _| {
                assert_eq!(w.scale_factor(), scale);
                assert_eq!(w.viewport_size(), size(px(700.), px(420.)));
            });
        }
        assert!(!v.simulate_close());
        assert!(!v.simulate_close());
        node(&tree(&mut v), "Dialog", "Discard changes and close?");
        v.simulate_keystrokes("escape");
        tree(&mut v);
        v.update(|w, cx| {
            use gpui_kit::Focusable;
            let Some(Editor::Field { input, .. }) = &desk.read(cx).editor else {
                panic!("lost draft")
            };
            assert_eq!(input.read(cx).value().as_ref(), "Unsaved issue");
            assert!(input.read(cx).focus_handle(cx).is_focused(w));
        });
        v.simulate_keystrokes("escape enter");
        node(&tree(&mut v), "Tree", "Issue outline");
        v.simulate_keystrokes("e");
        tree(&mut v);
        v.update(|w, cx| {
            let Some(Editor::Field { input, .. }) = &desk.read(cx).editor else {
                panic!("expected editor")
            };
            input
                .clone()
                .update(cx, |i, cx| i.set_value("Close me", w, cx));
        });
        assert!(!v.simulate_close());
        tree(&mut v);
        v.simulate_keystrokes("enter");
        v.run_until_parked();
        cx.update(|cx| {
            assert_eq!(cx.windows().len(), 1);
            assert_eq!(cx.windows()[0], second.into());
        });
    }

    #[gpui_kit::test]
    fn task_keyboard_reset_empty_and_fresh_session(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        for restart in [false, true] {
            let mut desk = None;
            let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
                let view = cx.new(|cx| Desk::new(w, cx));
                desk = Some(view.clone());
                base::Root::new(view, w, cx)
            });
            let desk = desk.unwrap();
            let mut v = VisualTestContext::from_window(window.into(), cx);
            v.simulate_accessibility_activation();
            let initial = tree(&mut v);
            node(&initial, "Button", "Next tasks");
            v.update(|_, cx| {
                let s = desk.read(cx);
                assert_eq!(s.tabs, [400, 500]);
                assert_eq!(s.page.selected, 419);
                assert!(
                    s.tasks.is_none()
                        && s.page.folded.is_empty()
                        && s.page.query.is_empty()
                        && !s.trial.connected()
                );
            });
            if restart {
                break;
            }
            v.simulate_keystrokes("left s g");
            node(&tree(&mut v), "Button", "Reset filters");
            v.simulate_keystrokes("n");
            let tasks = tree(&mut v);
            node(&tasks, "ListBox", "Unfinished issues");
            let active = node(&tasks, "ListBoxOption", "#419 ");
            assert_eq!(active["selected"], true);
            assert!(
                active["label"]
                    .as_str()
                    .unwrap()
                    .contains("Blocked by #514")
            );
            assert_eq!(active, focused(&tasks));
            v.simulate_keystrokes("down");
            let moved = tree(&mut v);
            assert_eq!(node(&moved, "ListBoxOption", "#423 "), focused(&moved));
            v.simulate_keystrokes("up");
            let back = tree(&mut v);
            assert_eq!(node(&back, "ListBoxOption", "#419 "), focused(&back));
            v.simulate_keystrokes("down escape");
            tree(&mut v);
            v.update(|_, cx| {
                let s = desk.read(cx);
                assert!(s.graph && s.page.folded.contains(&419));
                assert!(s.page.query.is_empty());
                let blocked = crate::model::Choice::Name("Blocked".into());
                assert!(s.page.arrangement.filters.has(crate::model::Facet::Status, &blocked));
                assert_eq!(s.page.selected, 419);
            });
            v.simulate_keystrokes("secondary-2 s secondary-1 r");
            tree(&mut v);
            v.update(|_, cx| {
                let s = desk.read(cx);
                assert!(!s.page.is_narrowed() && s.page.folded.contains(&419));
                assert!(s.saved[&500].page.is_narrowed());
                assert!(s.input.read(cx).value().is_empty());
            });
            v.simulate_keystrokes("s n down enter");
            let shown = tree(&mut v);
            assert_eq!(node(&shown, "TreeItem", "#423 ")["selected"], true);
            v.update(|_, cx| {
                let s = desk.read(cx);
                assert!(!s.graph && s.page.query.is_empty() && !s.page.folded.contains(&419));
                assert_eq!(s.page.opened, Some(423));
            });
            for coverage in [
                Completeness::Complete,
                Completeness::Partial { next_cursor: None },
            ] {
                v.update(|w, cx| {
                    desk.update(cx, |s, cx| {
                        let mut issues = ALL.to_vec();
                        for i in &mut issues {
                            i.done = Some(true)
                        }
                        s.page = Page::from_issues(&issues, &[], coverage, 419).unwrap();
                        s.refresh(None);
                        s.do_it(super::DeskAction::Tasks, w, cx);
                    })
                });
                let empty = tree(&mut v);
                node(&empty, "Status", "No unfinished issues");
                assert_eq!(
                    empty["nodes"][empty["gpui_focus"].as_str().unwrap()]["aria"]["label"],
                    "Next tasks"
                );
                if coverage != Completeness::Complete {
                    node(&empty, "Status", "Incomplete results");
                    node(
                        &empty,
                        "Status",
                        "No unfinished issues in the available data",
                    );
                }
                v.simulate_keystrokes("down enter");
                node(&tree(&mut v), "Status", "No unfinished issues");
                v.simulate_keystrokes("escape");
                tree(&mut v);
            }
            v.simulate_keystrokes("secondary-shift-j enter");
            tree(&mut v);
            v.simulate_keystrokes("n");
            let jira = tree(&mut v);
            let task = node(&jira, "ListBoxOption", "REL-419 ");
            assert!(
                task["label"]
                    .as_str()
                    .unwrap()
                    .contains("High priority. Blocked by STORE-514")
            );
            v.update(|_, cx| {
                desk.update(cx, |s, cx| {
                    s.trial.stale = Some("Jira rate limit reached. Retry later.");
                    cx.notify();
                })
            });
            v.simulate_keystrokes("down");
            node(
                &tree(&mut v),
                "Status",
                "Showing previous results. Jira rate limit reached.",
            );
            v.simulate_keystrokes("secondary-r");
            let fresh = tree(&mut v);
            assert!(!fresh.to_string().contains("Showing previous results"));
            node(&fresh, "ListBoxOption", "REL-423 ");
        }
    }

    #[gpui_kit::test]
    fn sibling_columns_align_across_key_and_title_widths(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut columns = None;
        let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let view = cx.new(|cx| {
                let mut desk = Desk::new(w, cx);
                let mut issues = ALL.to_vec();
                for (id, key, title) in [(417, "#999", "Fix"), (419, "#1000", "Retry failed uploads after the client reconnects and verify all checksums before completing the transfer")] {
                    let issue = issues.iter_mut().find(|i| i.id == id).unwrap();
                    issue.done = Some(false);
                    issue.key = key.into();
                    issue.title = title.into();
                }
                desk.page = Page::from_issues(&issues, &[], Completeness::Complete, 419).unwrap();
                desk.refresh(None);
                columns = Some(desk.columns.clone());
                desk
            });
            base::Root::new(view, w, cx)
        });
        let columns = columns.unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.simulate_accessibility_activation();
        for (first, second) in [(417, 419), (999, 1000)] {
            if first == 999 {
                visual.simulate_keystrokes("secondary-shift-j enter");
                tree(&mut visual);
                visual.simulate_keystrokes("o escape end");
                let storage = tree(&mut visual);
                node(&storage, "TreeItem", "STORE-999 ");
                node(&storage, "TreeItem", "STORE-1000 ");
            }
            for task_mode in [false, true] {
                if task_mode {
                    visual.simulate_keystrokes("n");
                    tree(&mut visual);
                }
                for (width, height) in [(1000., 650.), (640., 380.)] {
                    visual.simulate_resize(size(px(width), px(height)));
                    if task_mode {
                        tree(&mut visual);
                        visual.simulate_keystrokes(if first == 999 {
                            "end"
                        } else {
                            "home down down down"
                        });
                    }
                    columns.borrow_mut().clear();
                    tree(&mut visual);
                    let rows = columns.borrow();
                    assert!(
                        rows.contains_key(&first) && rows.contains_key(&second),
                        "{task_mode} {width} {first} {second} {:?}",
                        rows.keys()
                    );
                    let [.., key, title, status] = rows[&first].as_slice() else {
                        panic!("missing columns")
                    };
                    let [.., next_key, next_title, next_status] = rows[&second].as_slice() else {
                        panic!("missing columns")
                    };
                    if task_mode {
                        assert_eq!(rows[&first].len(), 3);
                        assert!(status.origin.x > px(width - 130.));
                    }
                    assert!(title.origin.x >= key.origin.x + key.size.width + px(8.));
                    assert!(
                        next_title.origin.x >= next_key.origin.x + next_key.size.width + px(8.)
                    );
                    for (name, a, b) in [
                        ("key", key, next_key),
                        ("title", title, next_title),
                        ("status", status, next_status),
                    ] {
                        assert!(a.size.width > px(0.) && b.size.width > px(0.));
                        assert_eq!(a.origin.x, b.origin.x, "{name} at {width}px");
                    }
                }
            }
            visual.simulate_keystrokes("escape");
            tree(&mut visual);
        }
    }

    #[cfg(feature = "pilot")]
    #[gpui_kit::test]
    fn distant_selection_is_visible_after_reset(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let window = cx.open_window(size(px(1000.), px(350.)), |w, cx| {
            let session = crate::pilot::Session::new(|| panic!("issue is already loaded"));
            let view = cx.new(|cx| {
                Desk::pilot(
                    w,
                    cx,
                    (session, crate::model::Provider::Github, Page::new(419)),
                )
            });
            base::Root::new(view, w, cx)
        });
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.simulate_accessibility_activation();
        tree(&mut visual);
        visual.simulate_keystrokes("/ 4 3 1 escape enter");
        node(&tree(&mut visual), "Button", "Reveal in tree");
        visual.simulate_keystrokes("o");
        assert_eq!(
            node(&tree(&mut visual), "TreeItem", "#431 ")["selected"],
            true
        );
        visual.simulate_keystrokes("alt-left");
        node(&tree(&mut visual), "Button", "Reveal in tree");
        visual.simulate_keystrokes("alt-right");
        assert_eq!(
            node(&tree(&mut visual), "TreeItem", "#431 ")["selected"],
            true
        );
    }

    #[gpui_kit::test]
    fn accessibility(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut desk = None;
        let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
            let view = cx.new(|cx| Desk::new(w, cx));
            desk = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let desk = desk.unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.simulate_accessibility_activation();
        let first = tree(&mut visual);
        node(&first, "Tree", "Issue outline");
        node(&first, "SearchInput", "Find issues or people");
        assert_eq!(node(&first, "Tab", "Relay 2.4")["selected"], true);
        let row = node(&first, "TreeItem", "#419 ");
        assert_eq!(row["selected"], true);
        assert_eq!(row["expanded"], true);
        assert_eq!(row["level"], 3);
        assert_eq!(row, focused(&first));
        node(
            &first,
            "TreeItem",
            "#514 Persist upload offsets Open Blocked by",
        );
        node(&first, "Button", "Blocked by");
        node(&first, "Paragraph", "Resume from");
        visual.simulate_keystrokes("left");
        assert_eq!(
            node(&tree(&mut visual), "TreeItem", "#419 ")["expanded"],
            false
        );
        visual.simulate_keystrokes("right g");
        let graph = tree(&mut visual);
        node(&graph, "Tree", "Issue graph");
        assert_eq!(node(&graph, "TreeItem", "#419 ")["selected"], true);
        assert_eq!(node(&graph, "TreeItem", "#419 ")["expanded"], true);
        visual.simulate_keystrokes("left");
        assert_eq!(
            node(&tree(&mut visual), "TreeItem", "#419 ")["expanded"],
            false
        );
        visual.simulate_keystrokes("right g");
        visual.simulate_resize(size(px(640.), px(380.)));
        tree(&mut visual);
        visual.simulate_keystrokes("end");
        tree(&mut visual);
        let top = visual.update(|_, cx| desk.read(cx).list.logical_scroll_top());
        assert!(top.item_ix > 0);
        visual.simulate_resize(size(px(740.), px(380.)));
        tree(&mut visual);
        visual.update(|_, cx| {
            let s = desk.read(cx);
            assert_eq!(s.page.selected, 431);
            assert_eq!(s.list.logical_scroll_top(), top);
        });
        visual.simulate_resize(size(px(1000.), px(650.)));
        for (body, role, label) in [
            (Description::Loading, "Status", "Loading description…"),
            (Description::Unavailable, "Alert", "Description unavailable"),
            (
                Description::Text("  ".into()),
                "Paragraph",
                "No description",
            ),
            (
                Description::Rich("Readable content".into()),
                "Paragraph",
                "Readable content",
            ),
        ] {
            visual.update(|_, cx| {
                desk.update(cx, |s, cx| {
                    let mut issues = ALL.to_vec();
                    issues.iter_mut().find(|i| i.id == 419).unwrap().body = body;
                    issues
                        .iter_mut()
                        .find(|i| i.id == 417)
                        .unwrap()
                        .children_unknown = true;
                    s.page = Page::from_issues(
                        &issues,
                        &[],
                        Completeness::Partial { next_cursor: None },
                        419,
                    )
                    .unwrap();
                    s.refresh(None);
                    cx.notify();
                })
            });
            let state = tree(&mut visual);
            node(&state, role, label);
            node(&state, "TreeItem", "#417 Children unavailable");
            node(&state, "Status", "Some issues are unavailable");
            visual.update(|_, cx| {
                desk.update(cx, |s, cx| {
                    let gap = |comments, not_selected| Gaps {
                        comments,
                        not_selected,
                        ..Gaps::default()
                    };
                    let gaps = [(417, gap(true, false)), (419, gap(false, true))];
                    s.page = s.page.clone().with_gaps(&gaps.into(), true);
                    s.refresh(None);
                    cx.notify();
                })
            });
            let state = tree(&mut visual);
            node(&state, "TreeItem", "#417 Children and comments unavailable");
            node(&state, "TreeItem", "#419 Repository not selected");
            node(&state, "Status", MORE);
            assert!(state.to_string().contains("because its repository isn’t selected"));
            visual.simulate_keystrokes("n");
            let tasks = tree(&mut visual);
            node(&tasks, "Status", &format!("Incomplete results. {MORE}"));
            visual.simulate_keystrokes("escape");
        }
    }
}
