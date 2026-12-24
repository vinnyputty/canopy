//! Going back to Canopy Electron. `//native:check` runs this with Electron's own code.

use super::{
    Action, Command,
    harness::{App, WORKSPACE, WRITTEN, account},
    importing::tests::{change, go, look_now},
    importing::Do,
};
use crate::{electron, pilot::Reader, settings::Theme};
use gpui_kit::TestAppContext;
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process,
    time::SystemTime,
};

/// Everything a later start of Electron could notice.
fn state(folder: &Path) -> BTreeMap<PathBuf, (u64, u32, SystemTime, Vec<u8>)> {
    let mut files = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        let about = fs::metadata(&folder).unwrap();
        let mut names = vec![];
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            names.extend_from_slice(path.as_os_str().as_encoded_bytes());
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let about = fs::metadata(&path).unwrap();
            let contents = fs::read(&path).unwrap();
            files.insert(path, (about.ino(), about.mode(), about.modified().unwrap(), contents));
        }
        names.sort();
        files.insert(folder, (about.ino(), about.mode(), about.modified().unwrap(), names));
    }
    files
}

#[gpui_kit::test]
#[ignore = "Needs Canopy Electron's code. bazel run //native:check runs it"]
fn electron_opens_its_workspace_as_it_left_it(cx: &mut TestAppContext) {
    let electron = |mode: &str, folder: &Path| {
        let ran = process::Command::new(std::env::var_os("CANOPY_ELECTRON_PROFILE").unwrap())
            .arg(mode)
            .arg(folder)
            .args(["https://alpha.atlassian.net", &account("alpha").id])
            .status();
        assert!(ran.unwrap().success(), "Canopy Electron couldn't {mode} its profile");
    };
    let mut app = App::new(cx);
    WORKSPACE.set(|message| {
        let reader = std::env::var("CANOPY_IMPORT_READER").unwrap();
        Reader::launch(&reader, &["workspace".into()])?.exchange(message)
    });
    let folder = app.profile.electron().unwrap().to_owned();
    electron("write", &folder);
    fs::create_dir(folder.join("Local Storage")).unwrap();
    fs::write(folder.join("Local Storage/leveldb"), "left alone").unwrap();
    let before = state(&folder);
    assert!(before.contains_key(&electron::usual(&folder)));
    assert!(before.contains_key(&folder.join("credentials.json")));

    app.act(Action::Cancel);
    let preview = go(&mut app, Do::Look);
    assert!(preview.contains("Import this workspace?"), "{preview}");
    go(&mut app, Do::Import);
    assert!(app.saved().contains("HARBOR-900"));
    assert_eq!(look_now(&mut app).theme, Theme::Dark);

    app.open_tabs();
    app.allow_edits();
    app.press("p down");
    app.desk(|desk, w, cx| {
        desk.type_title("Changed in Canopy", w, cx);
        desk.save_draft(w, cx);
    });
    app.shown();
    assert_eq!(WRITTEN.take(), ["Changed in Canopy"]);
    change(&mut app, |choices| choices.theme = Theme::Light);
    app.act(Action::Cancel);
    let mut app = app.started_again(cx);
    assert_eq!(look_now(&mut app).theme, Theme::Light);
    go(&mut app, Do::AskUndo);
    go(&mut app, Do::Undo);
    assert!(!app.saved().contains("HARBOR-900"));
    assert!(app.shown().contains(Command::Import.name()));

    assert!(state(&folder) == before, "Canopy changed Canopy Electron's profile");
    electron("check", &folder);
}
