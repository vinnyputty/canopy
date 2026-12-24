use super::{Position, Store, Workspace};
use crate::account_window::{
    Account, Accounts, Action, Credentials, Page, Provider, Services, Session,
};
use crate::profile::{Profile, tests::Home};
use gpui_kit::{AppContext, TestAppContext, VisualTestContext, base::Root, px, size};

fn account(id: &str) -> Account {
    Account {
        id: id.into(),
        label: format!("Offline {id}"),
        temporary: false,
        limit: Default::default(),
        stop: Default::default(),
        credentials: Credentials {
            provider: "github".into(),
            repositories: vec![format!("{id}/repo")],
            token: "offline-placeholder".into(),
            ..Default::default()
        },
    }
}
fn opened(profile: &Profile) -> Store {
    let mut store = Store::new(profile);
    store.refresh().unwrap();
    store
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
    let home = Home::new();
    let profile = home.default();
    let path = profile.workspaces();
    cx.update(gpui_kit::init);
    let mut entity = None;
    let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
        let view = cx.new(|cx| {
            let mut s = Accounts::empty(profile.clone(), w, cx);
            s.book.entries = vec![account("alpha"), account("beta")];
            s.services = Services {
                load: |_| panic!("offline test must not read credentials"),
                save: |book, _| Ok(book),
                verify: |_| panic!("offline test must not verify credentials"),
                open: |_, _| {
                    Ok((
                        Session::new(|| Err(crate::accounts::EXPIRED)),
                        Provider::Github,
                        Page::new(419),
                    ))
                },
                ..Services::default()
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
    v.update(|_, cx| view.update(cx, |s, _| s.store = opened(&profile)));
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
    let disk = opened(&profile);
    assert!(disk.get(&account("alpha")).is_none());
    assert!(disk.get(&account("beta")).is_some());
    let before = std::fs::read(&path).unwrap();
    let mut temporary = account("session");
    temporary.temporary = true;
    let mut disk = disk;
    disk.put(&temporary, Some(Workspace::default())).unwrap();
    assert!(disk.get(&temporary).is_none());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let mut external = opened(&profile);
    let mut changed = external.get(&account("beta")).unwrap().clone();
    changed.views.insert(
        "External".into(),
        super::SavedView {
            root: "beta/repo#419".into(),
            query: "Recover".into(),
            ..Default::default()
        },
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
}

#[test]
fn damaged_busy_and_concurrent_workspace_writes_preserve_the_original() {
    let home = Home::new();
    let profile = home.default();
    let path = profile.workspaces();
    let mut first = opened(&profile);
    let mut stale = opened(&profile);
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
    assert!(Store::new(&profile).refresh().is_err());
    assert!(first.put(&a, None).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"bad data");
}

#[test]
fn unavailable_roots_survive_partial_resume_and_do_not_hide_available_tasks() {
    let open: fn(&Account, &str) -> super::Check<super::Tree> = |_, key| {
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
    let source = super::Source {
        services: super::Services {
            open,
            ..super::Services::default()
        },
        stop: Default::default(),
        trees: super::SavedTrees::new(&Profile::unused()),
    };
    let any = |_: &Page| true;
    let loaded = super::load(a.clone(), workspace, None, any, &source).unwrap();
    assert_eq!(loaded.missing[0].root, "offline");
    assert_eq!(loaded.active, 0);
    assert_eq!(loaded.tabs.len(), 1);
    assert_eq!(loaded.tabs[0].opened.page.root, 400);
    let found = super::tasks(
        vec![super::Roots {
            account: 0,
            permit: source.trees.permit(&a),
            a: a.clone(),
            keys: vec!["offline".into(), "other".into()],
        }],
        &source,
        std::time::SystemTime::UNIX_EPOCH,
    );
    assert!(found.unavailable && !found.old);
    assert!(!found.tasks.is_empty());
    assert!(found.tasks.iter().all(|t| t.root == "other"));
    assert!(
        super::load(
            a,
            Workspace {
                tabs: vec![tab("offline")],
                ..Default::default()
            },
            None,
            any,
            &source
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
            let mut s = Accounts::empty(Profile::unused(), w, cx);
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
            let mut s = Accounts::empty(Profile::unused(), w, cx);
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

fn pilot_file(profile: &Profile, bytes: &[u8]) -> std::path::PathBuf {
    let path = profile.pilot_workspaces().unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}
/// One tab as the first file format stored it.
fn first_tab(root: &str) -> serde_json::Value {
    let selected = serde_json::json!({"key": "alpha/repo#7", "parent": root, "relation": null});
    serde_json::json!({
        "root": root, "query": "needle", "selected": selected, "opened": null, "folded": [],
        "top": null, "offset": 0.0, "pan": [0.0, 0.0], "body": [0.0, 0.0],
        "graph": true, "links": true, "task": null,
    })
}
fn pilot_data() -> Vec<u8> {
    let tabs: Vec<_> = (0..200).map(|i| first_tab(&format!("alpha/repo#{i}"))).collect();
    let data = serde_json::json!({
        (account("alpha").name()): {
            "tabs": tabs, "active": 1, "views": {"Mine": ["alpha/repo#9", "uploads"]},
        },
    });
    let mut bytes = serde_json::to_vec_pretty(&data).unwrap();
    bytes.push(b'\n');
    assert!(bytes.len() > 4096);
    bytes
}
fn names(profile: &Profile) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(profile.workspaces().parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}
fn save(store: &mut Store) -> super::Check<()> {
    store.put(&account("beta"), Some(Workspace::default()))
}

#[test]
fn fresh_start_saves_without_a_pilot() {
    let home = Home::new();
    let profile = home.default();
    let mut store = opened(&profile);
    assert!(store.data.is_empty());
    assert!(!profile.workspaces().exists());
    save(&mut store).unwrap();
    assert!(opened(&profile).get(&account("beta")).is_some());
    assert!(!profile.pilot_workspaces().unwrap().exists());
}

#[test]
fn pilot_workspaces_carry_over_once() {
    let home = Home::new();
    let profile = home.default();
    let bytes = pilot_data();
    let pilot = pilot_file(&profile, &bytes);
    let mut store = opened(&profile);
    assert_eq!(store.get(&account("alpha")).unwrap().tabs.len(), 200);
    assert_eq!(std::fs::read(profile.workspaces()).unwrap(), bytes);
    assert_eq!(std::fs::read(&pilot).unwrap(), bytes);
    assert_eq!(
        std::fs::read_dir(pilot.parent().unwrap()).unwrap().count(),
        1
    );
    assert_eq!(
        names(&profile),
        ["workspaces-v1.json", "workspaces-v1.lock"]
    );
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(profile.workspaces())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }
    std::fs::write(&pilot, b"later damage").unwrap();
    save(&mut store).unwrap();
    let reopened = opened(&profile);
    assert!(reopened.get(&account("alpha")).is_some());
    assert!(reopened.get(&account("beta")).is_some());
}

#[test]
fn an_existing_file_is_kept_even_when_damaged() {
    for current in [b"{}".as_slice(), b"broken"] {
        let home = Home::new();
        let profile = home.default();
        pilot_file(&profile, &pilot_data());
        std::fs::create_dir_all(profile.workspaces().parent().unwrap()).unwrap();
        std::fs::write(profile.workspaces(), current).unwrap();
        let mut store = Store::new(&profile);
        assert_eq!(store.refresh().is_ok(), current == b"{}");
        assert!(store.data.is_empty());
        assert_eq!(std::fs::read(profile.workspaces()).unwrap(), current);
    }
}

#[test]
fn damaged_pilot_file_blocks_saving_until_it_is_moved() {
    let bytes = pilot_data();
    for damaged in [b"".as_slice(), b"null", &bytes[..bytes.len() / 2]] {
        let home = Home::new();
        let profile = home.default();
        let pilot = pilot_file(&profile, damaged);
        let mut store = Store::new(&profile);
        for error in [store.refresh(), save(&mut store)] {
            let error = error.unwrap_err();
            assert!(error.contains(pilot.to_str().unwrap()), "{error}");
            assert!(error.contains("will not be saved"));
        }
        assert!(!profile.workspaces().exists());
        assert_eq!(std::fs::read(&pilot).unwrap(), damaged);

        std::fs::write(&pilot, &bytes).unwrap();
        assert_eq!(save(&mut store), Err(super::COPIED));
        assert_eq!(std::fs::read(profile.workspaces()).unwrap(), bytes);
        // Saving the same thing again keeps failing, so nothing may offer to.
        let again = save(&mut store).unwrap_err();
        assert!(!super::can_retry(super::COPIED) && !super::can_retry(again));
        assert!(opened(&profile).get(&account("alpha")).is_some());
    }
    let home = Home::new();
    let profile = home.default();
    let pilot = pilot_file(&profile, b"broken");
    std::fs::rename(&pilot, pilot.with_extension("old")).unwrap();
    save(&mut opened(&profile)).unwrap();
}

#[test]
fn a_newer_pilot_file_is_not_called_damaged() {
    let home = Home::new();
    let profile = home.default();
    let bytes = br#"{"version": 4, "accounts": {"x": {"tabs": "stored differently"}}}"#;
    let pilot = pilot_file(&profile, bytes);
    let mut store = Store::new(&profile);
    let expected = format!(
        "Your saved workspaces were not brought over because a newer version of Canopy wrote {}. The file was left unchanged. New tabs and views will not be saved in this version. Update Canopy to use your saved workspaces.",
        pilot.display()
    );
    for result in [store.refresh(), save(&mut store)] {
        assert_eq!(result, Err(expected.as_str()));
    }
    assert!(!profile.workspaces().exists());
    assert_eq!(std::fs::read(&pilot).unwrap(), bytes);
}

#[test]
#[ignore = "Runs inside the interruption test"]
fn carry_over_in_a_separate_process() {
    let mut store = Store::new(&crate::profile::tests::passed_home());
    println!("carry-over: {:?}", store.refresh());
}

#[test]
fn interrupted_copy_is_completed_by_the_next_launch() {
    use std::os::unix::process::ExitStatusExt;
    let child = "account_window::workspace::tests::carry_over_in_a_separate_process";
    let bytes = pilot_data();
    // The size limit stops the write after 1 KiB: by killing the process, or by failing the write
    // as a full disk would.
    for (limits, killed) in [("ulimit -f 1", true), ("trap '' XFSZ; ulimit -f 1", false)] {
        let home = Home::new();
        let profile = home.default();
        let pilot = pilot_file(&profile, &bytes);
        let output = crate::profile::tests::isolated_run(child, &home, limits);
        let said = String::from_utf8_lossy(&output.stdout);
        if killed {
            assert!(output.status.signal().is_some(), "{output:?}");
        } else {
            assert!(said.contains("could not be copied"), "{output:?}");
            assert_eq!(names(&profile), ["workspaces-v1.lock"]);
        }
        assert!(!profile.workspaces().exists());
        assert_eq!(std::fs::read(&pilot).unwrap(), bytes);

        let output = crate::profile::tests::isolated_run(child, &home, "true");
        assert!(String::from_utf8_lossy(&output.stdout).contains("carry-over: Ok(())"));
        assert_eq!(std::fs::read(profile.workspaces()).unwrap(), bytes);
        assert_eq!(
            names(&profile),
            ["workspaces-v1.json", "workspaces-v1.lock"]
        );
    }
}

#[test]
fn leftovers_from_each_copy_step_do_not_stop_the_next_launch() {
    let bytes = pilot_data();
    for leftover in [None, Some(&b""[..]), Some(&bytes[..10]), Some(&bytes[..])] {
        let home = Home::new();
        let profile = home.default();
        pilot_file(&profile, &bytes);
        std::fs::create_dir_all(profile.workspaces().parent().unwrap()).unwrap();
        if let Some(part) = leftover {
            std::fs::write(profile.workspaces().with_extension("lock"), b"").unwrap();
            std::fs::write(profile.workspaces().with_extension("tmp"), part).unwrap();
        }
        opened(&profile);
        assert_eq!(std::fs::read(profile.workspaces()).unwrap(), bytes);
        assert_eq!(
            names(&profile),
            ["workspaces-v1.json", "workspaces-v1.lock"]
        );
    }
}

#[test]
fn blocked_copy_reports_and_retries() {
    let bytes = pilot_data();
    let home = Home::new();
    let profile = home.default();
    let pilot = pilot_file(&profile, &bytes);
    let path = profile.workspaces();
    let folder = path.parent().unwrap().to_owned();
    let not_copied = |cause: &str, advice: &str| {
        Err(format!(
            "Your saved workspaces could not be copied to {}{cause}. The originals were left unchanged. New tabs and views will not be saved until the copy works. {advice} The app tries again each time it opens.",
            folder.display()
        ))
    };
    let failed = not_copied("", "Check available space and folder permissions.");
    let mut store = Store::new(&profile);
    let mut refused = |expected: &Result<(), String>| {
        let alpha = account("alpha");
        for result in [store.refresh(), store.put(&alpha, None), save(&mut store)] {
            assert_eq!(result.map_err(String::from), *expected);
        }
        assert!(std::fs::symlink_metadata(&path).is_err());
        assert_eq!(std::fs::read(&pilot).unwrap(), bytes);
    };

    std::fs::write(&folder, b"in the way").unwrap();
    refused(&failed);
    assert_eq!(std::fs::read(&folder).unwrap(), b"in the way");
    std::fs::remove_file(&folder).unwrap();

    std::fs::create_dir(&folder).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0)).unwrap();
    refused(&failed);
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();

    let lock = std::fs::File::create(path.with_extension("lock")).unwrap();
    lock.try_lock().unwrap();
    refused(&not_copied(
        " because another copy of the app is using that folder",
        "Close the other copy.",
    ));
    lock.unlock().unwrap();

    std::fs::create_dir(path.with_extension("tmp")).unwrap();
    refused(&failed);
    std::fs::remove_dir(path.with_extension("tmp")).unwrap();

    assert_eq!(store.put(&account("alpha"), None), Err(super::COPIED));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    store.refresh().unwrap();
    store.put(&account("alpha"), None).unwrap();
    assert!(opened(&profile).get(&account("alpha")).is_none());
}

#[test]
fn unreadable_workspaces_name_the_cause_and_refuse_every_change() {
    let home = Home::new();
    for profile in [home.default(), home.isolated("one")] {
        let path = profile.workspaces();
        let mut store = opened(&profile);
        save(&mut store).unwrap();
        for (broken, cause) in [
            (
                false,
                format!(
                    "Your saved workspaces cannot be opened at {}. Nothing there was changed. New tabs and views will not be saved until the app can open it. Check the folder's permissions. The app checks again each time it opens.",
                    path.display()
                ),
            ),
            (
                true,
                format!(
                    "Your saved workspaces cannot be read because {} is damaged. The file was left unchanged. New tabs and views will not be saved until you repair the file or move it to another folder. The app checks again each time it opens.",
                    path.display()
                ),
            ),
        ] {
            let folder = path.parent().unwrap();
            let aside = folder.with_extension("aside");
            if broken {
                std::fs::write(&path, b"broken").unwrap();
            } else {
                std::fs::rename(folder, &aside).unwrap();
                std::fs::write(folder, b"in the way").unwrap();
            }
            for mut store in [Store::new(&profile), opened_before(&store)] {
                for result in [
                    store.refresh(),
                    store.put(&account("beta"), None),
                    store.put(&account("absent"), None),
                    save(&mut store),
                ] {
                    assert_eq!(result.map_err(String::from), Err(cause.clone()));
                }
            }
            if broken {
                assert_eq!(std::fs::read(&path).unwrap(), b"broken");
            } else {
                std::fs::remove_file(folder).unwrap();
                std::fs::rename(&aside, folder).unwrap();
            }
        }
    }
}
fn opened_before(store: &Store) -> Store {
    Store {
        profile: store.profile.clone(),
        previous: store.previous.clone(),
        data: store.data.clone(),
        ..Store::new(&store.profile)
    }
}

#[test]
fn isolated_workspaces_ignore_default_and_pilot_data() {
    let home = Home::new();
    let default = home.default();
    pilot_file(&default, &pilot_data());
    let mut one = opened(&home.isolated("one"));
    assert!(one.data.is_empty());
    assert!(!default.workspaces().exists());
    let mut everyday = opened(&default);
    one.refresh().unwrap();
    assert!(one.data.is_empty());

    let before = std::fs::read(default.workspaces()).unwrap();
    save(&mut one).unwrap();
    assert_eq!(std::fs::read(default.workspaces()).unwrap(), before);
    everyday.refresh().unwrap();
    assert!(everyday.get(&account("beta")).is_none());
    assert!(opened(&home.isolated("two")).data.is_empty());

    let lock = std::fs::File::open(default.workspaces().with_extension("lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(everyday.put(&account("alpha"), None).is_err());
    one.put(&account("beta"), None).unwrap();
}

#[gpui_kit::test]
fn failed_carry_over_is_shown_with_the_accounts(cx: &mut TestAppContext) {
    let home = Home::new();
    let profile = home.default();
    let pilot = pilot_file(&profile, b"broken");
    cx.update(gpui_kit::init);
    let mut entity = None;
    let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
        let view = cx.new(|cx| {
            let mut s = Accounts::empty(profile.clone(), w, cx);
            s.services.load = |_| Ok(crate::accounts::Book::default());
            s.reload(w, cx);
            s
        });
        entity = Some(view.clone());
        Root::new(view, w, cx)
    });
    let mut v = VisualTestContext::from_window(window.into(), cx);
    v.simulate_accessibility_activation();
    let view = entity.unwrap();
    assert!(inspect(&mut v).contains(pilot.to_str().unwrap()));
    v.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.services.load = |_| Err("Keychain unavailable");
            s.act(Action::Retry, w, cx)
        })
    });
    let both = inspect(&mut v);
    assert!(both.contains("Keychain unavailable") && both.contains(pilot.to_str().unwrap()));
    v.update(|_, cx| {
        view.update(cx, |s, _| {
            s.services.load = |_| Ok(crate::accounts::Book::default())
        })
    });
    std::fs::write(&pilot, pilot_data()).unwrap();
    v.update(|w, cx| view.update(cx, |s, cx| s.act(Action::Retry, w, cx)));
    assert!(!inspect(&mut v).contains("not brought over"));
    v.update(|_, cx| assert!(view.read(cx).store.get(&account("alpha")).is_some()));
}

#[gpui_kit::test]
fn disconnect_never_leaves_saved_tabs_behind_silently(cx: &mut TestAppContext) {
    let home = Home::new();
    let profile = home.default();
    let pilot = pilot_file(&profile, &pilot_data());
    let path = profile.workspaces();
    std::fs::create_dir_all(path.with_extension("tmp")).unwrap();
    cx.update(gpui_kit::init);
    let mut entity = None;
    let window = cx.open_window(size(px(1000.), px(650.)), |w, cx| {
        let view = cx.new(|cx| {
            let mut s = Accounts::empty(profile.clone(), w, cx);
            s.book.entries = vec![account("alpha")];
            s.services.save = |_, _| panic!("the credential must be kept");
            s
        });
        entity = Some(view.clone());
        Root::new(view, w, cx)
    });
    let mut v = VisualTestContext::from_window(window.into(), cx);
    v.simulate_accessibility_activation();
    let view = entity.unwrap();
    macro_rules! disconnect {
        () => {{
            v.update(|w, cx| {
                view.update(cx, |s, cx| {
                    s.act(Action::Remove(0), w, cx);
                    s.act(Action::Confirm(0), w, cx);
                })
            });
            inspect(&mut v)
        }};
    }
    let shown = disconnect!();
    assert!(shown.contains("Nothing was disconnected. Your saved workspaces could not be copied"));
    assert!(shown.contains("Disconnect account?"));
    assert_eq!(v.update(|_, cx| view.read(cx).book.entries.len()), 1);
    std::fs::remove_dir(path.with_extension("tmp")).unwrap();

    v.update(|_, cx| {
        view.update(cx, |s, _| {
            s.services.save = |book, profile| {
                std::fs::write(profile.workspaces(), b"broken").unwrap();
                Ok(book)
            }
        })
    });
    let shown = disconnect!();
    assert!(shown.contains("The account was disconnected, but its saved tabs, views, and pinned, recent and closed roots were not removed. To remove them, connect it again and disconnect."));
    assert!(shown.contains("is damaged"));

    std::fs::copy(&pilot, &path).unwrap();
    v.update(|_, cx| {
        view.update(cx, |s, _| {
            s.book.entries = vec![account("alpha")];
            s.services.save = |book, _| Ok(book);
        })
    });
    disconnect!();
    v.update(|_, cx| assert_eq!(view.read(cx).problem, None));
    assert!(opened(&profile).get(&account("alpha")).is_none());
}

fn written(profile: &Profile, data: &serde_json::Value) -> Vec<u8> {
    let bytes = serde_json::to_vec(data).unwrap();
    std::fs::create_dir_all(profile.workspaces().parent().unwrap()).unwrap();
    std::fs::write(profile.workspaces(), &bytes).unwrap();
    bytes
}

#[test]
fn files_of_the_first_format_open_and_the_next_save_numbers_them() {
    let home = Home::new();
    let profile = home.default();
    written(&profile, &serde_json::from_slice(&pilot_data()).unwrap());
    let mut store = opened(&profile);
    let check = |store: &Store| {
        let alpha = store.get(&account("alpha")).unwrap();
        assert_eq!((alpha.tabs.len(), alpha.active), (200, 1));
        assert_eq!(alpha.tabs[3].root, "alpha/repo#3");
        assert_eq!(alpha.tabs[3].query, "needle");
        let view = store.view(&account("alpha"), "Mine").unwrap();
        assert_eq!(view.root, "alpha/repo#9");
        assert_eq!(view.goal(), super::Goal::View("uploads".into(), Default::default()));
        assert!(alpha.pinned.is_empty() && alpha.recent.is_empty() && alpha.closed.is_empty());
        assert!(alpha.tabs.iter().all(|tab| tab.arrangement == Default::default()));
    };
    check(&store);
    save(&mut store).unwrap();
    let saved = std::fs::read(profile.workspaces()).unwrap();
    let file: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(file["version"], 3);
    check(&opened(&profile));
    // What the versions before this one do with it: they refuse it, so they never write over it.
    assert!(serde_json::from_slice::<super::BTreeMap<String, super::FirstWorkspace>>(&saved).is_err());
}

#[test]
fn a_file_from_a_newer_version_is_named_as_one_and_left_alone() {
    let home = Home::new();
    let profile = home.default();
    let bytes = written(
        &profile,
        &serde_json::json!({"version": 4, "accounts": {"x": {"tabs": "stored differently"}}}),
    );
    let mut store = Store::new(&profile);
    let expected = format!(
        "Your saved workspaces cannot be read because a newer version of Canopy wrote {}. The file was left unchanged. New tabs and views will not be saved in this version. Update Canopy to use your saved workspaces.",
        profile.workspaces().display()
    );
    for result in [store.refresh(), save(&mut store), store.put(&account("beta"), None)] {
        assert_eq!(result, Err(expected.as_str()));
    }
    assert_eq!(std::fs::read(profile.workspaces()).unwrap(), bytes);
}

#[test]
fn numbered_files_that_make_no_sense_count_as_damaged() {
    let home = Home::new();
    let profile = home.default();
    let name = account("alpha").name();
    let good = serde_json::json!({
        "version": 2,
        "accounts": {name.clone(): {
            "tabs": [first_tab("alpha/repo#1")], "active": 0,
            "views": {"Mine": {"root": "alpha/repo#1", "query": "", "arrangement": {
                "filters": {"status": [{"name": "Open"}], "assignee": ["me", "missing"]},
                "hide_done": true, "sort": {"by": "title", "descending": true},
            }}},
            "pinned": ["alpha/repo#1"], "recent": ["alpha/repo#1"], "closed": [],
        }},
    });
    written(&profile, &good);
    assert!(opened(&profile).get(&account("alpha")).is_some());
    let changes: [(&str, serde_json::Value); 9] = [
        ("/version", 1.into()),
        ("/version", "2".into()),
        ("/accounts", serde_json::Value::Null),
        ("/accounts/NAME/active", 1.into()),
        ("/accounts/NAME/pinned", serde_json::json!([""])),
        ("/accounts/NAME/recent", serde_json::json!([""])),
        ("/accounts/NAME/closed", serde_json::json!([first_tab("")])),
        ("/accounts/NAME/views/Mine/arrangement/sort/by", "colour".into()),
        ("/accounts/NAME/views/Mine/arrangement/filters", serde_json::json!({"colour": []})),
    ];
    for (place, value) in changes {
        let mut damaged = good.clone();
        let pointer = place.replace("NAME", &name.replace('~', "~0").replace('/', "~1"));
        *damaged.pointer_mut(&pointer).unwrap() = value;
        let bytes = written(&profile, &damaged);
        let mut store = Store::new(&profile);
        for result in [store.refresh(), save(&mut store)] {
            assert!(result.unwrap_err().contains("is damaged"), "{place}");
        }
        assert_eq!(std::fs::read(profile.workspaces()).unwrap(), bytes);
    }
}
