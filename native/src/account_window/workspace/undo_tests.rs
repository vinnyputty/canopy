use super::{super::import::tests as import_tests, *};
use crate::{
    electron::tests::{github, jira},
    profile::{Profile, tests::Home},
};
use import_tests::{accounts, store, text};
use std::{os::unix::fs::PermissionsExt, prelude::v1::test};

const SETTINGS: &str = r#"{"palette":"ocean"}"#;

fn noon() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

fn mine(root: &str) -> Position {
    Position::filtered(root.into(), "mine".into())
}

/// A profile with something of its own in every place an import adds to.
fn lived_in(home: &Home) -> (Profile, Store) {
    let profile = home.default();
    let mut store = store(&profile);
    let accounts = accounts();
    let mut jira = Workspace::sample(vec![mine("MINE-1")], &[("Mine", "MINE-1", "q")]);
    jira.pinned = vec!["MINE-1".into()];
    store.put(&accounts[0], Some(jira)).unwrap();
    let other = Workspace::sample(vec![mine("harbor/lantern#1")], &[]);
    store.put(&accounts[1], Some(other)).unwrap();
    profile.replace(&profile.settings(), SETTINGS.as_bytes()).unwrap();
    (profile, store)
}

fn both(profile: &Profile) -> [Option<Vec<u8>>; 2] {
    [profile.workspaces(), profile.settings()].map(|path| read(&path).unwrap())
}

fn files(profile: &Profile) -> Vec<String> {
    let folder = profile.workspaces().parent().unwrap().to_owned();
    let names = fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = names.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.retain(|name| !name.ends_with(".lock"));
    names.sort();
    names
}

fn copy(from: &Profile, home: &Home) -> Profile {
    let to = home.default();
    let folder = |profile: &Profile| profile.workspaces().parent().unwrap().to_owned();
    fs::create_dir_all(folder(&to)).unwrap();
    for name in files(from) {
        fs::copy(folder(from).join(&name), folder(&to).join(&name)).unwrap();
    }
    to
}

fn bring(store: &mut Store) -> Plan {
    let plan = store.plan(&accounts(), &jira());
    assert!(plan.accounts.len() == 1 && plan.look.is_some());
    store.import(&plan, Path::new("/theirs/workspace.json"), noon()).unwrap();
    plan
}

fn last(store: &Store) -> Option<LastImport> {
    store.last_import(&accounts()).unwrap()
}

#[test]
fn undo_puts_everything_back_even_after_a_restart() {
    let home = Home::new();
    let (profile, mut first) = lived_in(&home);
    let before = both(&profile);
    assert_eq!(last(&first), None);
    let plan = bring(&mut first);
    let after = both(&profile);
    assert!(before[0] != after[0] && before[1] != after[1]);
    assert!(first.data[&accounts()[0].name()] == plan.accounts[&accounts()[0].name()].after);

    let mut again = store(&profile);
    assert!(again.data == first.data);
    let import = last(&again).unwrap();
    assert_eq!(import, LastImport { source: "/theirs/workspace.json".into(), at: noon(), since: vec![] });
    again.undo_import(&accounts(), &import).unwrap();
    assert!(both(&profile) == before);
    assert_eq!(files(&profile), ["settings-v1.json", "workspaces-v1.json"]);
    assert_eq!(last(&again), None);
    assert!(store(&profile).data == again.data);
}

#[test]
fn undo_of_the_first_thing_ever_saved_leaves_nothing() {
    let home = Home::new();
    let profile = home.default();
    let mut store = store(&profile);
    bring(&mut store);
    store.undo_import(&accounts(), &last(&store).unwrap()).unwrap();
    assert!(store.data.is_empty());
    assert_eq!(files(&profile), ["workspaces-v1.json"]);
}

#[test]
fn a_crash_leaves_the_old_workspace_or_the_complete_new_one() {
    let home = Home::new();
    let (profile, mut first) = lived_in(&home);
    let before = (first.data.clone(), both(&profile)[1].clone());
    let mut crashes = vec![];
    let mut save = |step| {
        let home = Home::new();
        let copy = copy(&profile, &home);
        crashes.push((step, home, copy));
    };
    let plan = first.plan(&accounts(), &jira());
    first.import_during(&plan, Path::new("/x"), noon(), &mut save).unwrap();
    let after = (first.data.clone(), both(&profile)[1].clone());
    let steps: Vec<_> = crashes.iter().map(|(step, ..)| *step).collect();
    assert_eq!(steps, [Step::Recorded, Step::Prepared, Step::Settings, Step::Workspace]);
    for (step, _home, profile) in &crashes {
        assert!(profile.next_import().exists(), "{step:?}");
        let mut next = store(profile);
        let now = (next.data.clone(), both(profile)[1].clone());
        assert!(!profile.next_import().exists(), "{step:?}");
        if *step == Step::Workspace {
            assert!(now == after);
            next.undo_import(&accounts(), &last(&next).unwrap()).unwrap();
            assert!((next.data.clone(), both(profile)[1].clone()) == before);
        } else {
            assert!(now == before, "{step:?}");
            assert_eq!(last(&next), None, "{step:?}");
            // Nothing stands in the way of trying again.
            bring(&mut next);
        }
    }

    let import = last(&first).unwrap();
    let mut crashes = vec![];
    let mut save = |step| {
        let home = Home::new();
        let copy = copy(&profile, &home);
        crashes.push((step, home, copy));
    };
    first.undo_during(&accounts(), &import, &mut save).unwrap();
    for (step, _home, profile) in &crashes {
        let mut next = store(profile);
        assert!(next.data == if *step == Step::Workspace { before.0.clone() } else { after.0.clone() });
        match last(&next) {
            None => assert_eq!(*step, Step::Workspace),
            Some(import) => next.undo_import(&accounts(), &import).unwrap(),
        }
        assert!((next.data.clone(), both(profile)[1].clone()) == before, "{step:?}");
        assert!(!profile.import().exists(), "{step:?}");
    }
}

#[test]
fn a_look_on_its_own_survives_a_crash_and_can_be_undone() {
    let home = Home::new();
    let (profile, mut first) = lived_in(&home);
    let before = both(&profile);
    let mut plan = first.plan(&accounts(), &jira());
    plan.accounts.clear();
    let mut crashes = vec![];
    let mut save = |step| {
        let home = Home::new();
        let copy = copy(&profile, &home);
        crashes.push((step, home, copy));
    };
    first.import_during(&plan, Path::new("/x"), noon(), &mut save).unwrap();
    assert!(both(&profile)[0] == before[0] && both(&profile)[1] != before[1]);
    for (step, _home, profile) in &crashes {
        let next = store(profile);
        let landed = [Step::Settings, Step::Workspace].contains(step);
        assert_eq!(both(profile)[1] != before[1], landed, "{step:?}");
        assert_eq!(last(&next).is_some(), landed, "{step:?}");
    }
    first.undo_import(&accounts(), &last(&first).unwrap()).unwrap();
    assert!(both(&profile) == before);
}

/// Makes the next write of `path` fail before it is complete, as a full disk does.
fn no_room(path: &Path) {
    let tmp = path.with_extension("tmp");
    fs::create_dir(&tmp).unwrap();
    fs::write(tmp.join("full"), "").unwrap();
}

#[test]
fn a_full_disk_changes_nothing() {
    for part in [Profile::next_import, Profile::workspaces, Profile::settings] {
        let home = Home::new();
        let (profile, mut store) = lived_in(&home);
        // An import that can still be undone must stay so.
        store.import(&store.plan(&accounts(), &github()), Path::new("/first"), noon()).unwrap();
        let (before, data, first) = (both(&profile), store.data.clone(), last(&store));
        let mut plan = store.plan(&accounts(), &jira());
        let settings = String::from_utf8(before[1].clone().unwrap()).unwrap();
        plan.look = Some(LookChange { before: Some(settings), after: "{}".into() });
        no_room(&part(&profile));
        let problem = store.import(&plan, Path::new("/x"), noon()).unwrap_err();
        assert_eq!(
            problem,
            "Canopy couldn't save. Check that this computer has free space and that you can write to Canopy's folder, then try again. Nothing was imported."
        );
        assert!(both(&profile) == before && store.data == data);
        assert!(!profile.next_import().exists());
        assert_eq!(last(&store), first);
    }
    for part in [Profile::workspaces, Profile::settings] {
        let home = Home::new();
        let (profile, mut store) = lived_in(&home);
        bring(&mut store);
        let (before, data) = (both(&profile), store.data.clone());
        no_room(&part(&profile));
        let import = last(&store).unwrap();
        let problem = store.undo_import(&accounts(), &import).unwrap_err();
        assert!(problem.ends_with("then try again. Nothing was undone."), "{problem}");
        assert!(both(&profile) == before && store.data == data);
        assert_eq!(last(&store), Some(import));
    }
}

#[test]
fn a_folder_that_becomes_read_only_half_way_changes_nothing() {
    for stop in [Step::Prepared, Step::Settings] {
        let home = Home::new();
        let (profile, mut store) = lived_in(&home);
        let (before, data) = (both(&profile), store.data.clone());
        let folder = profile.workspaces().parent().unwrap().to_owned();
        let allow = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
        let plan = store.plan(&accounts(), &jira());
        let failed = store.import_during(&plan, Path::new("/x"), noon(), |step| {
            if step == stop {
                allow(0o500);
            }
        });
        allow(0o700);
        assert_eq!(failed, Err(FAILED));
        assert!(store.data == data);
        // The settings can't be put back before the folder is writable again.
        store.refresh().unwrap();
        assert!(both(&profile) == before, "{stop:?}");
        assert_eq!(last(&store), None);
        assert!(!profile.next_import().exists());
    }
}

#[test]
fn undo_says_what_else_it_takes_back() {
    let home = Home::new();
    let (profile, mut store) = lived_in(&home);
    bring(&mut store);
    let accounts = accounts();
    let a = &accounts[0];
    let mut ws = store.get(a).unwrap().clone();
    ws.tabs.retain(|tab| tab.root != "MINE-1");
    ws.tabs.push(mine("SINCE-1"));
    ws.closed.insert(0, mine("SINCE-2"));
    ws.pinned = vec!["SINCE-3".into()];
    ws.views.remove("Mine");
    let view = SavedView { root: "SINCE-4".into(), ..Default::default() };
    ws.views.insert("Since".into(), view.clone());
    ws.views.insert("Blocked here".into(), view);
    store.put(a, Some(ws)).unwrap();
    profile.replace(&profile.settings(), b"{}").unwrap();
    // Work with another account stays, so there is nothing to say about it.
    let other = Workspace::sample(vec![mine("harbor/lantern#7")], &[]);
    store.put(&accounts[1], Some(other.clone())).unwrap();

    let import = last(&store).unwrap();
    assert_eq!(
        text(&import.since),
        "Jira  ·  Mira  ·  harbor-sample.atlassian.net
  - Tabs you opened: SINCE-1, SINCE-2
    They go away.
  - Views you saved: “Blocked here”, “Since”
    They go away.
  - Issues you pinned: SINCE-3
    They aren't pinned any more.
  - Tabs you closed: MINE-1
    They open again.
  - Views you removed: “Mine”
    They come back.
  - Issues you unpinned: MINE-1
    They're pinned again.
Settings
  - Changes you made in Settings
    They go back to how they were before the import.
"
    );
    store.undo_import(&accounts, &import).unwrap();
    assert_eq!(both(&profile)[1].as_deref(), Some(SETTINGS.as_bytes()));
    assert_eq!(store.get(a).unwrap().tabs.len(), 1);
    assert!(*store.get(&accounts[1]).unwrap() == other);
}

#[test]
fn undo_says_that_places_go_back_too() {
    for change in [
        (|ws| ws.tabs[3] = mine(&ws.tabs[3].root)) as fn(&mut Workspace),
        |ws| ws.active += 1,
        |ws| visit(&mut ws.recent, "SINCE-1".into()),
    ] {
        let home = Home::new();
        let (_, mut store) = lived_in(&home);
        bring(&mut store);
        let a = &accounts()[0];
        let mut ws = store.get(a).unwrap().clone();
        change(&mut ws);
        store.put(a, Some(ws)).unwrap();
        let said = text(&last(&store).unwrap().since);
        assert!(said.contains("Your place, search, filters and sort in each tab"), "{said}");
    }
}

#[test]
fn undo_takes_back_only_what_was_agreed_to() {
    let home = Home::new();
    let (profile, mut store) = lived_in(&home);
    bring(&mut store);
    let agreed = last(&store).unwrap();
    let a = &accounts()[0];
    let mut ws = store.get(a).unwrap().clone();
    ws.pinned.push("SINCE-1".into());
    store.put(a, Some(ws)).unwrap();
    let before = both(&profile);
    let problem = store.undo_import(&accounts(), &agreed).unwrap_err();
    assert_eq!(
        problem,
        "Your saved workspace changed in the meantime. Go back to Accounts, then try again. Nothing was undone."
    );
    assert!(both(&profile) == before);
}

#[test]
fn an_import_adds_only_to_what_the_preview_was_made_for() {
    let home = Home::new();
    let (profile, mut first) = lived_in(&home);
    let changed = "Your saved workspace changed in the meantime. Go back to Accounts, then try again. Nothing was imported.";
    let a = &accounts()[0];
    let refused = |store: &mut Store, plan: &Plan| {
        let before = both(&profile);
        assert_eq!(store.import(plan, Path::new("/x"), noon()), Err(changed));
        assert!(both(&profile) == before);
        assert!(!profile.next_import().exists());
    };
    let plan = first.plan(&accounts(), &jira());
    let mut ws = first.get(a).unwrap().clone();
    ws.pinned.push("SINCE-1".into());
    first.put(a, Some(ws)).unwrap();
    refused(&mut first, &plan);

    let plan = first.plan(&accounts(), &jira());
    profile.replace(&profile.settings(), b"{}").unwrap();
    refused(&mut first, &plan);

    let plan = first.plan(&accounts(), &jira());
    let mut other = store(&profile);
    let ws = Workspace::sample(vec![mine("harbor/lantern#9")], &[]);
    other.put(&accounts()[1], Some(ws)).unwrap();
    refused(&mut first, &plan);

    first.refresh().unwrap();
    let plan = first.plan(&accounts(), &jira());
    let lock = first.lock().unwrap();
    assert_eq!(
        first.import(&plan, Path::new("/x"), noon()),
        Err("Another copy of Canopy is saving. Wait a moment, then try again. Nothing was imported.")
    );
    drop(lock);
    first.import(&plan, Path::new("/x"), noon()).unwrap();
}

#[test]
fn a_damaged_native_workspace_is_never_replaced() {
    let home = Home::new();
    let (profile, mut store) = lived_in(&home);
    let plan = store.plan(&accounts(), &jira());
    fs::write(profile.workspaces(), "damaged").unwrap();
    let problem = store.import(&plan, Path::new("/x"), noon()).unwrap_err();
    assert!(problem.contains("is damaged. The file was left unchanged."), "{problem}");
    assert!(problem.ends_with("Nothing was imported."), "{problem}");
    assert_eq!(fs::read(profile.workspaces()).unwrap(), b"damaged");
    assert!(both(&profile)[1].as_deref() == Some(SETTINGS.as_bytes()));
}

#[test]
fn a_damaged_record_only_costs_the_undo() {
    let home = Home::new();
    let (profile, mut first) = lived_in(&home);
    bring(&mut first);
    for damage in ["damaged", r#"{"version":2,"source":"","at":0,"accounts":{},"look":null}"#] {
        fs::write(profile.import(), damage).unwrap();
        let next = store(&profile);
        assert!(next.data == first.data);
        assert_eq!(
            next.last_import(&accounts()).unwrap_err(),
            format!(
                "Canopy can't undo the last import, because {} can't be read. Your workspace stays as it is.",
                profile.import().display()
            )
        );
        assert!(profile.import().exists());
    }
    // One that was never finished can't have changed anything yet.
    fs::write(profile.next_import(), "damaged").unwrap();
    assert!(store(&profile).data == first.data);
    assert!(!profile.next_import().exists());
    first.import(&first.plan(&accounts(), &github()), Path::new("/x"), noon()).unwrap();
    assert!(last(&first).is_some());
}

#[test]
fn nothing_of_a_disconnected_account_is_kept_for_undo() {
    let home = Home::new();
    let (profile, mut store) = lived_in(&home);
    let accounts = accounts();
    let mut file = jira();
    file.tabs.extend(github().tabs);
    let plan = store.plan(&accounts, &file);
    assert_eq!(plan.accounts.len(), 2);
    store.import(&plan, Path::new("/x"), noon()).unwrap();
    store.put(&accounts[0], None).unwrap();
    let record = fs::read_to_string(profile.import()).unwrap();
    assert!(!record.contains("HARBOR-") && record.contains("harbor/lantern#100"));
    store.undo_import(&accounts, &last(&store).unwrap()).unwrap();
    assert!(store.get(&accounts[0]).is_none());

    let mut plan = store.plan(&accounts, &jira());
    plan.look = None;
    store.import(&plan, Path::new("/x"), noon()).unwrap();
    store.put(&accounts[0], None).unwrap();
    assert!(!profile.import().exists());

    // A record that can't be cleaned goes as a whole.
    for damage in [true, false] {
        store.import(&store.plan(&accounts, &file), Path::new("/x"), noon()).unwrap();
        if damage {
            fs::write(profile.import(), "damaged HARBOR-100").unwrap();
        } else {
            no_room(&profile.import());
        }
        store.put(&accounts[0], None).unwrap();
        assert!(!profile.import().exists());
        store.put(&accounts[1], None).unwrap();
    }
}

#[test]
fn an_import_that_was_undone_by_hand_is_not_offered() {
    let home = Home::new();
    let (profile, mut first) = lived_in(&home);
    let before = (first.data.clone(), both(&profile)[1].clone().unwrap());
    bring(&mut first);
    let a = &accounts()[0];
    first.put(a, before.0.get(&a.name()).cloned()).unwrap();
    assert!(last(&first).is_some(), "the look is still imported");
    profile.replace(&profile.settings(), &before.1).unwrap();
    assert_eq!(last(&first), None);
    store(&profile);
    assert!(!profile.import().exists());
}

#[test]
fn the_preview_says_when_an_earlier_import_can_no_longer_be_undone() {
    let home = Home::new();
    let (_, mut store) = lived_in(&home);
    let warns = |store: &Store, file| {
        let sections = store.plan(&accounts(), &file).sections;
        text(&sections).contains("You can undo only the latest import")
    };
    assert!(!warns(&store, github()));
    bring(&mut store);
    assert!(warns(&store, github()));
    assert!(!warns(&store, jira()), "there is nothing left to import");
    store.undo_import(&accounts(), &last(&store).unwrap()).unwrap();
    assert!(!warns(&store, github()));
}
