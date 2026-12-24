use super::*;
use crate::profile::tests::Home;
use std::os::unix::fs::{PermissionsExt, symlink};

/// What the reader answers for a large, messy workspace. `native-import.test.ts` makes them.
pub(crate) fn jira() -> Workspace {
    serde_json::from_str(include_str!("../fixtures/electron-jira.json")).unwrap()
}
pub(crate) fn github() -> Workspace {
    serde_json::from_str(include_str!("../fixtures/electron-github.json")).unwrap()
}

/// What it answers for a workspace that only a hand-edited file can hold.
pub(crate) fn hostile() -> Result<Workspace, Problem> {
    let data: Value = serde_json::from_str(include_str!("../fixtures/electron-hostile.json")).unwrap();
    parse("", |_| Ok(serde_json::json!({"ok": true, "data": data})))
}

fn folder(home: &Home) -> PathBuf {
    let folder = home.path().join("Canopy");
    fs::create_dir(&folder).unwrap();
    for name in [WORKSPACE, SIGN_INS, "cache.json", "backup.json"] {
        fs::write(folder.join(name), name).unwrap();
    }
    folder
}

#[test]
fn reads_the_workspace_and_changes_nothing_beside_it() {
    let home = Home::new();
    let folder = folder(&home);
    let state = || {
        let mut files: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .map(|path| (path.clone(), stamp(&path.metadata().unwrap())))
            .collect();
        files.sort();
        (files, stamp(&folder.metadata().unwrap()))
    };
    let before = state();
    assert_eq!(read(&usual(&folder), Some(&folder)), Ok(WORKSPACE.into()));
    assert_eq!(state(), before);
}

#[test]
fn nothing_else_in_the_folder_of_electron_is_opened() {
    let home = Home::new();
    let folder = folder(&home);
    let elsewhere = home.path().join("elsewhere");
    fs::create_dir_all(folder.join("more")).unwrap();
    fs::create_dir(&elsewhere).unwrap();
    fs::write(folder.join("more/workspace.json"), "").unwrap();
    fs::create_dir(elsewhere.join("old")).unwrap();
    fs::write(elsewhere.join("old/Credentials.json"), "").unwrap();
    fs::write(elsewhere.join("backup.json"), "a backup").unwrap();
    symlink(folder.join(SIGN_INS), elsewhere.join("link.json")).unwrap();
    symlink(folder.join("cache.json"), elsewhere.join("cache.json")).unwrap();
    symlink(&folder, elsewhere.join("folder")).unwrap();
    symlink(elsewhere.join("backup.json"), elsewhere.join("credentials.json")).unwrap();
    for private in [
        folder.join(SIGN_INS),
        folder.join("cache.json"),
        folder.join("backup.json"),
        folder.join("more/workspace.json"),
        elsewhere.join("old/Credentials.json"),
        elsewhere.join("credentials.json"),
        elsewhere.join("link.json"),
        elsewhere.join("cache.json"),
        elsewhere.join("folder/cache.json"),
        elsewhere.join("../Canopy/credentials.json"),
    ] {
        // A file that can't be opened shows that it wasn't tried.
        assert_eq!(read(&private, Some(&folder)), Err(Problem::Private), "{private:?}");
    }
    assert_eq!(read(&folder.join(SIGN_INS), None), Err(Problem::Private));
    assert_eq!(read(&elsewhere.join("link.json"), None), Err(Problem::Private));
    for allowed in [elsewhere.join("backup.json"), elsewhere.join("folder/workspace.json")] {
        assert!(read(&allowed, Some(&folder)).is_ok(), "{allowed:?}");
    }
}

#[test]
fn says_why_a_file_cannot_be_read() {
    let home = Home::new();
    let file = |name: &str, contents: &[u8]| {
        let path = home.path().join(name);
        fs::write(&path, contents).unwrap();
        path
    };
    assert_eq!(read(&home.path().join("none.json"), None), Err(Problem::Missing));
    assert_eq!(read(home.path(), None), Err(Problem::NotAFile));
    let locked = file("locked.json", b"{}");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(read(&locked, None), Err(Problem::Unreadable));
    assert_eq!(read(&file("bytes.json", &[0xff]), None), Err(Problem::Damaged));

    let most = vec![b' '; LARGEST as usize];
    assert!(read(&file("most.json", &most), None).is_ok());
    let more = vec![b' '; LARGEST as usize + 1];
    assert_eq!(read(&file("more.json", &more), None), Err(Problem::Large));

    // Opening a pipe that nobody writes to would wait for good.
    let pipe = home.path().join("pipe.json");
    let name = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    assert_eq!(read(&pipe, None), Err(Problem::NotAFile));
}

#[test]
fn refuses_a_file_that_changes_while_it_is_read() {
    let home = Home::new();
    let path = home.path().join("workspace.json");
    let read = |during: &dyn Fn()| {
        fs::write(&path, "before").unwrap();
        // Linux gives two writes within a few milliseconds the same time.
        let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(earlier).unwrap();
        read_during(&path, None, during)
    };
    assert_eq!(read(&|| ()), Ok("before".into()));
    assert_eq!(read(&|| fs::write(&path, "longer than before").unwrap()), Err(Problem::Changed));
    assert_eq!(read(&|| fs::write(&path, "beside").unwrap()), Err(Problem::Changed));
    // Electron puts a new file in its place, so what was read is still one complete workspace.
    let next = home.path().join("next");
    assert_eq!(
        read(&|| {
            fs::write(&next, "after").unwrap();
            fs::rename(&next, &path).unwrap();
        }),
        Err(Problem::Changed)
    );
}

#[test]
fn passes_on_what_the_reader_says() {
    let answer = |answer: Value| parse("{}", |_| Ok(answer)).map(|_| ()).unwrap_err();
    let refused = |error| serde_json::json!({"ok": false, "error": error});
    assert_eq!(answer(refused("damaged")), Problem::Damaged);
    assert_eq!(answer(refused("newer")), Problem::Newer);
    assert_eq!(answer(refused("large")), Problem::Large);
    assert_eq!(answer(serde_json::json!({"ok": true, "data": {}})), Problem::NoReader);
    assert_eq!(parse("{}", |_| Err("no reader")).map(|_| ()), Err(Problem::NoReader));
    let data: Value = serde_json::from_str(include_str!("../fixtures/electron-jira.json")).unwrap();
    let read = parse("the text", |message| {
        assert_eq!(message, &serde_json::json!({"contents": "the text"}));
        Ok(serde_json::json!({"ok": true, "data": data}))
    });
    assert_eq!(read.unwrap().tabs.len(), jira().tabs.len());
}

#[test]
fn another_name_for_the_sign_ins_is_refused_too() {
    let home = Home::new();
    let folder = folder(&home);
    let other = home.path().join("backup.json");
    fs::hard_link(folder.join(SIGN_INS), &other).unwrap();
    assert_eq!(read(&other, Some(&folder)), Err(Problem::Private));
    fs::remove_file(folder.join(SIGN_INS)).unwrap();
    assert!(read(&other, Some(&folder)).is_ok(), "nothing says what it was");
}
