use super::{Position, Store, Workspace};
use crate::account_window::{
    Account, Accounts, Action, Credentials, Page, Provider, Services, Session,
};
use gpui_kit::{AppContext, TestAppContext, VisualTestContext, base::Root, px, size};

fn account(id: &str) -> Account {
    Account {
        id: id.into(),
        label: format!("Offline {id}"),
        temporary: false,
        credentials: Credentials {
            provider: "github".into(),
            repositories: vec![format!("{id}/repo")],
            token: "offline-placeholder".into(),
            ..Default::default()
        },
    }
}
fn inspect(v: &mut VisualTestContext) -> String {
    v.run_until_parked();
    v.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
        w.debug_a11y_tree_json().unwrap()
    })
}
fn focused(tree: &str) -> String {
    let tree: serde_json::Value = serde_json::from_str(tree).unwrap();
    let id = ["active_descendant_focus", "gpui_focus"]
        .iter()
        .find_map(|key| tree[key].as_str())
        .expect("nothing has accessibility focus");
    tree["nodes"][id]["aria"]["label"].as_str().unwrap().into()
}
#[gpui_kit::test]
fn saved_workspace_lifecycle(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!(
        "canopy-workspace-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = dir.join("workspace.json");
    cx.update(gpui_kit::init);
    let mut entity = None;
    let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
        let view = cx.new(|cx| {
            let mut s = Accounts::empty(w, cx);
            s.store = Store::read(path.clone()).unwrap();
            s.book.entries = vec![account("alpha"), account("beta")];
            s.services = Services {
                load: || panic!("offline test must not read credentials"),
                save: Ok,
                verify: |_| panic!("offline test must not verify credentials"),
                open: |_, _| {
                    Ok((
                        Session::new(|| Err(crate::accounts::EXPIRED)),
                        Provider::Github,
                        Page::new(419),
                    ))
                },
            };
            s
        });
        entity = Some(view.clone());
        Root::new(view, w, cx)
    });
    let mut v = VisualTestContext::from_window(window.into(), cx);
    v.simulate_accessibility_activation();
    let view = entity.unwrap();
    macro_rules! act {
        ($action:expr) => {{
            v.update(|w, cx| view.update(cx, |s, cx| s.act($action, w, cx)));
            inspect(&mut v)
        }};
    }
    let field = "Issue key or URL";
    act!(Action::Select(1));
    v.simulate_keystrokes("7 down up");
    assert_eq!(focused(&inspect(&mut v)), field);
    assert!(focused(&act!(Action::Cancel)).contains("Offline beta"));
    let typed = |v: &mut VisualTestContext| {
        v.update(|_, cx| view.read(cx).root.read(cx).value().to_string())
    };
    v.simulate_keystrokes("down");
    assert!(focused(&inspect(&mut v)).contains("Offline beta"));
    assert_eq!(typed(&mut v), "7");
    v.update(|_, cx| view.update(cx, |s, _| s.pending = true));
    v.simulate_keystrokes("up enter");
    v.update(|_, cx| {
        view.update(cx, |s, _| {
            assert_eq!(s.selected, Some(1));
            s.pending = false;
        })
    });
    v.simulate_keystrokes("up up");
    assert!(focused(&inspect(&mut v)).contains("Offline alpha"));
    assert_eq!(typed(&mut v), "");
    v.simulate_keystrokes("down");
    assert!(focused(&inspect(&mut v)).contains("Offline beta"));
    v.simulate_keystrokes("enter");
    assert_eq!(focused(&inspect(&mut v)), field);
    v.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.tree.is_none() && s.selected == Some(1));
    });
    v.simulate_keystrokes("7 enter");
    assert!(inspect(&mut v).contains("Recover interrupted transfers"));
    act!(Action::Cancel);
    v.simulate_keystrokes("up");
    assert!(focused(&inspect(&mut v)).contains("Offline alpha"));
    assert_eq!(focused(&act!(Action::Remove(0))), "Disconnect account?");
    act!(Action::Cancel);
    assert!(act!(Action::Open).contains("Recover interrupted transfers"));
    // Restoring a filtered position uses the same public workspace entry point as a saved view.
    v.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.open_workspace(
                0,
                Some((
                    "alpha/repo#419".into(),
                    Some(Position::filtered(
                        "alpha/repo#419".into(),
                        "Recover".into(),
                    )),
                )),
                w,
                cx,
            )
        })
    });
    inspect(&mut v);
    act!(Action::NameView);
    v.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.view_name
                .update(cx, |i, cx| i.set_value("Recovery", w, cx))
        })
    });
    assert!(act!(Action::SaveView).contains("View saved"));
    act!(Action::Cancel);
    v.update(|_, cx| view.update(cx, |s, _| s.store = Store::read(path.clone()).unwrap()));
    assert!(act!(Action::Resume).contains("Recover"));
    v.update(|_, cx| {
        view.update(cx, |s, cx| {
            let (tabs, _) = s.tree.as_ref().unwrap().read(cx).capture();
            assert_eq!(tabs[0].query, "Recover");
            assert!(
                s.store
                    .get(&s.book.entries[0])
                    .unwrap()
                    .views
                    .contains_key("Recovery")
            );
            s.store
                .put(
                    &s.book.entries[1],
                    Some(Workspace {
                        tabs: vec![Position::filtered("beta/repo#419".into(), String::new())],
                        ..Default::default()
                    }),
                )
                .unwrap();
        })
    });
    act!(Action::Cancel);
    act!(Action::Tasks);
    v.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.tasks.iter().any(|t| t.account == 0));
        assert!(s.tasks.iter().any(|t| t.account == 1));
    });
    let index = v.update(|_, cx| {
        view.read(cx)
            .tasks
            .iter()
            .position(|t| t.account == 1)
            .unwrap()
    });
    v.update(|_, cx| {
        view.update(cx, |s, _| {
            s.tasks.swap(0, index);
            s.task_selected = 0;
        })
    });
    act!(Action::Tasks);
    v.update(|_, cx| assert_eq!(view.read(cx).task_selected, index));
    v.simulate_keystrokes("enter");
    assert!(inspect(&mut v).contains("Recover"));
    assert_eq!(v.update(|_, cx| view.read(cx).selected), Some(1));
    act!(Action::Cancel);
    act!(Action::Remove(0));
    act!(Action::Confirm(0));
    let disk = Store::read(path.clone()).unwrap();
    assert!(disk.get(&account("alpha")).is_none());
    assert!(disk.get(&account("beta")).is_some());
    let before = std::fs::read(&path).unwrap();
    let mut temporary = account("session");
    temporary.temporary = true;
    let mut disk = disk;
    disk.put(&temporary, Some(Workspace::default())).unwrap();
    assert!(disk.get(&temporary).is_none());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let mut external = Store::read(path.clone()).unwrap();
    let mut changed = external.get(&account("beta")).unwrap().clone();
    changed.views.insert(
        "External".into(),
        ("beta/repo#419".into(), "Recover".into()),
    );
    external.put(&account("beta"), Some(changed)).unwrap();
    act!(Action::LeaveUnsaved);
    v.update(|_, cx| {
        assert!(
            view.read(cx)
                .store
                .get(&account("beta"))
                .unwrap()
                .views
                .contains_key("External")
        );
    });
    std::fs::write(&path, b"broken").unwrap();
    act!(Action::LeaveUnsaved);
    v.update(|_, cx| assert!(view.read(cx).problem.is_some()));
    assert!(
        v.update(|_, cx| view.update(cx, |s, _| s
            .store
            .put(&account("beta"), Some(Workspace::default()))))
            .is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"broken");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn damaged_busy_and_concurrent_workspace_writes_preserve_the_original() {
    let dir = std::env::temp_dir().join(format!("canopy-storage-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("workspaces.json");
    let mut first = Store::read(path.clone()).unwrap();
    let mut stale = Store::read(path.clone()).unwrap();
    let a = account("alpha");
    first
        .put(
            &a,
            Some(Workspace {
                tabs: vec![Position::filtered("alpha/repo#419".into(), "needle".into())],
                ..Default::default()
            }),
        )
        .unwrap();
    let original = std::fs::read_to_string(&path).unwrap();
    assert!(original.contains("needle"));
    assert!(!original.contains("offline-placeholder"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o077,
            0
        );
    }
    assert!(
        stale
            .put(&account("beta"), Some(Workspace::default()))
            .is_err()
    );
    let lock = std::fs::File::open(path.with_extension("lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(first.put(&a, None).is_err());
    drop(lock);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert!(first.get(&a).is_some());
    std::fs::write(&path, b"bad data").unwrap();
    assert!(Store::read(path.clone()).is_err());
    assert!(first.put(&a, None).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"bad data");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unavailable_roots_survive_partial_resume_and_do_not_hide_available_tasks() {
    let open: super::OpenTree = |_, key| {
        if key == "offline" {
            Err("Access denied")
        } else {
            Ok((
                Session::new(|| Err("no refresh")),
                Provider::Github,
                Page::new(419),
            ))
        }
    };
    let a = account("alpha");
    let tab = |root: &str| Position::filtered(root.into(), String::new());
    let workspace = Workspace {
        tabs: vec![tab("offline"), tab("other")],
        ..Default::default()
    };
    let loaded = super::load(a.clone(), workspace, None, open).unwrap();
    assert_eq!(loaded.missing[0].root, "offline");
    assert_eq!(loaded.active, 0);
    assert_eq!(loaded.tabs.len(), 1);
    assert_eq!(loaded.tree.2.root, 400);
    let (tasks, missing) = super::tasks(
        vec![(0, a.clone(), vec!["offline".into(), "other".into()])],
        open,
    );
    assert_eq!(missing, 1);
    assert!(!tasks.is_empty());
    assert!(tasks.iter().all(|t| t.root == "other"));
    assert!(
        super::load(
            a,
            Workspace {
                tabs: vec![tab("offline")],
                ..Default::default()
            },
            None,
            open
        )
        .is_err()
    );
}

#[gpui_kit::test]
fn account_keys_reveal_rows_and_empty_tasks_are_named(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut entity = None;
    let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
        let view = cx.new(|cx| {
            let mut s = Accounts::empty(w, cx);
            s.book.entries = (0..12).map(|i| account(&format!("team{i}"))).collect();
            s.focus.focus(w, cx);
            s
        });
        entity = Some(view.clone());
        Root::new(view, w, cx)
    });
    let mut v = VisualTestContext::from_window(window.into(), cx);
    v.simulate_accessibility_activation();
    let view = entity.unwrap();
    assert_eq!(focused(&inspect(&mut v)), "Accounts");
    let check = |v: &mut VisualTestContext, index: usize| {
        assert!(focused(&inspect(v)).contains(&format!("Offline team{index} ")));
        v.update(|_, cx| {
            let s = view.read(cx);
            let row = s.account_rows.borrow()[index];
            let shown = s.scroll.bounds();
            assert!(row.top() >= shown.top() && row.bottom() <= shown.bottom());
        });
    };
    v.simulate_keystrokes("up");
    check(&mut v, 11);
    for index in (0..11).rev() {
        v.simulate_keystrokes("up");
        check(&mut v, index);
    }
    for index in 1..12 {
        v.simulate_keystrokes("down");
        check(&mut v, index);
    }
    v.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.selected = None;
            cx.notify();
        })
    });
    v.simulate_keystrokes("down");
    check(&mut v, 0);
    v.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.selected = None;
            s.book.entries.clear();
            cx.notify();
        })
    });
    v.simulate_keystrokes("up down enter");
    assert_eq!(focused(&inspect(&mut v)), "Accounts");
    v.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.screen = super::Screen::Tasks;
            cx.notify();
        })
    });
    let empty: serde_json::Value = serde_json::from_str(&inspect(&mut v)).unwrap();
    assert!(empty["nodes"].as_object().unwrap().values().any(|n| {
        n["aria"]["role"] == "Status" && n["aria"]["label"] == "No unfinished issues"
    }));
}
#[gpui_kit::test]
fn workspace_large_task_keyboard_scroll(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut entity = None;
    let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
        let view = cx.new(|cx| {
            let mut s = Accounts::empty(w, cx);
            s.screen = super::Screen::Tasks;
            s.tasks = (0..200)
                .map(|i| super::Task {
                    account: 0,
                    root: "root".into(),
                    key: format!("TASK-{i}"),
                    label: format!("Task {i}"),
                })
                .collect();
            s.focus.focus(w, cx);
            s
        });
        entity = Some(view.clone());
        Root::new(view, w, cx)
    });
    let mut v = VisualTestContext::from_window(window.into(), cx);
    v.simulate_accessibility_activation();
    let view = entity.unwrap();
    assert_eq!(focused(&inspect(&mut v)), "Task 0");
    v.simulate_keystrokes("down");
    assert_eq!(focused(&inspect(&mut v)), "Task 1");
    v.simulate_keystrokes("end");
    assert_eq!(focused(&inspect(&mut v)), "Task 199");
    v.update(|_, cx| {
        let s = view.read(cx);
        assert_eq!(s.task_selected, 199);
        assert!(s.task_scroll.offset().y < px(-100.));
        assert_eq!(s.task_scroll.bottom_item(), 199);
    });
    v.simulate_keystrokes("home");
    inspect(&mut v);
    v.update(|_, cx| assert_eq!(view.read(cx).task_selected, 0));
    v.simulate_keystrokes("pagedown up");
    inspect(&mut v);
    v.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.task_selected > 0 && s.task_selected < 199);
        assert!(
            s.task_scroll.top_item() <= s.task_selected
                && s.task_selected <= s.task_scroll.bottom_item()
        );
    });
    v.simulate_keystrokes("pageup");
    inspect(&mut v);
    v.update(|_, cx| assert_eq!(view.read(cx).task_selected, 0));
    v.simulate_keystrokes("escape");
    inspect(&mut v);
    v.update(|_, cx| assert!(view.read(cx).screen == super::Screen::List));
}
