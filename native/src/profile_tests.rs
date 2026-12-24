use super::*;
use std::{
    os::unix::fs::PermissionsExt,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

/// A temporary home folder with no real Canopy data in it.
pub(crate) struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Home {
    pub fn new() -> Self {
        Self::under(&std::env::temp_dir())
    }
    /// A path short enough for a socket, which the temporary folder on macOS is not.
    pub fn short() -> Self {
        Self::under(Path::new("/tmp"))
    }
    fn under(folder: &Path) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "canopy-home-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let path = folder.canonicalize().unwrap().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn default(&self) -> Profile {
        self.resolve(None).unwrap()
    }
    pub fn isolated(&self, name: &str) -> Profile {
        self.resolve(Some(self.0.join(name).as_os_str().to_owned()))
            .unwrap()
    }
    fn resolve(&self, directory: Option<OsString>) -> Result<Profile, String> {
        Profile::resolve(|name| match name {
            "HOME" => Some(self.0.clone().into_os_string()),
            VARIABLE => directory.clone(),
            _ => None,
        })
    }
}

impl Profile {
    /// For tests that never save.
    pub(crate) fn unused() -> Self {
        Self {
            directory: "/nonexistent/canopy".into(),
            pilot: None,
            electron: None,
            isolated: None,
        }
    }
}

#[test]
fn default_profile_uses_the_native_folder() {
    let home = Home::new();
    let profile = home.default();
    let (native, pilot) = if cfg!(target_os = "macos") {
        let support = home.path().join("Library/Application Support");
        (support.join("Canopy Native"), support.join("Canopy Pilot"))
    } else {
        let state = home.path().join(".local/state");
        (state.join("canopy-native"), state.join("canopy-pilot"))
    };
    assert_eq!(profile.workspaces(), native.join("workspaces-v1.json"));
    assert_eq!(profile.accounts_lock(), native.join("accounts-v1.lock"));
    assert_eq!(
        profile.pilot_workspaces(),
        Some(pilot.join("workspaces-v1.json"))
    );
    assert_eq!(profile.isolated_name(), None);
    assert!(!native.exists());
    profile.create().unwrap();
    assert_eq!(
        fs::metadata(&native).unwrap().permissions().mode() & 0o077,
        0
    );
}

#[test]
fn released_lock_is_free_while_a_copy_of_its_file_is_open() {
    let home = Home::new();
    let profile = home.default();
    let path = profile.accounts_lock();
    let lock = profile.lock(&path).unwrap();
    let copy = lock.0.try_clone().unwrap();
    assert!(matches!(profile.lock(&path), Err(TryLockError::WouldBlock)));
    assert!(
        home.isolated("one")
            .lock(&home.path().join("one/accounts-v1.lock"))
            .is_ok()
    );
    drop(lock);
    assert!(profile.lock(&path).is_ok());
    drop(copy);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_state_folder_must_be_absolute() {
    for (state, expected) in [("/state", "/state"), ("state", "/home/one/.local/state")] {
        let profile = Profile::resolve(|name| match name {
            "HOME" => Some("/home/one".into()),
            "XDG_STATE_HOME" => Some(state.into()),
            _ => None,
        })
        .unwrap();
        let expected = Path::new(expected);
        assert_eq!(
            profile.workspaces(),
            expected.join("canopy-native/workspaces-v1.json")
        );
        assert_eq!(
            profile.pilot_workspaces().unwrap(),
            expected.join("canopy-pilot/workspaces-v1.json")
        );
    }
}

#[test]
fn unknown_home_is_refused() {
    let home = Home::new();
    let directory = home.path().join("alone");
    for unknown in [None, Some("relative")] {
        let resolve = |isolated: Option<&Path>| {
            Profile::resolve(|name| match name {
                "HOME" => unknown.map(Into::into),
                VARIABLE => isolated.map(Into::into),
                _ => None,
            })
            .unwrap_err()
        };
        assert_eq!(
            resolve(None),
            "Your home folder is unknown. Set HOME and try again."
        );
        assert_eq!(
            resolve(Some(&directory)),
            format!(
                "Your home folder is unknown, so the app cannot tell whether {} holds your everyday Canopy data. Set HOME and try again.",
                directory.display()
            )
        );
        assert!(!directory.exists());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn state_folder_alone_is_enough_and_still_protected() {
    let home = Home::new();
    let state = home.path().join("state");
    let resolve = |isolated: Option<PathBuf>| {
        Profile::resolve(|name| match name {
            "XDG_STATE_HOME" => Some(state.clone().into()),
            VARIABLE => isolated.clone().map(Into::into),
            _ => None,
        })
    };
    assert_eq!(
        resolve(None).unwrap().workspaces(),
        state.join("canopy-native/workspaces-v1.json")
    );
    assert!(resolve(Some(home.path().join("one"))).is_ok());
    for folder in ["canopy-native", "canopy-pilot"] {
        let folder = state.join(folder);
        fs::create_dir_all(&folder).unwrap();
        assert!(resolve(Some(folder)).unwrap_err().contains("everyday"));
    }
}

#[test]
fn a_claimed_profile_is_left_alone_by_other_launches() {
    let home = Home::new();
    let folder = home.path().join("one");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(".canopy-write-check"), b"interrupted").unwrap();
    let lock = home.isolated("one").claim().unwrap();
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

    let changed = || fs::metadata(&folder).unwrap().modified().unwrap();
    let before = changed();
    assert!(matches!(home.isolated("one").claim(), Err(Claim::Taken)));
    assert_eq!(changed(), before);
    assert!(home.isolated("two").claim().is_ok());
    drop(lock);
    assert!(home.isolated("one").claim().is_ok());
}

#[test]
fn launches_that_create_the_same_folder_all_succeed() {
    let home = Home::new();
    for round in 0..50 {
        let name = format!("round-{round}");
        let ready = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    ready.wait();
                    home.isolated(&name);
                });
            }
        });
    }
}

#[test]
fn isolated_profiles_keep_every_path_inside_their_folder() {
    let home = Home::new();
    let one = home.isolated("one");
    let folder = home.path().join("one");
    assert_eq!(one.workspaces(), folder.join("workspaces-v1.json"));
    assert_eq!(one.accounts_lock(), folder.join("accounts-v1.lock"));
    assert_eq!(one.pilot_workspaces(), None);
    assert_eq!(one.isolated_name(), folder.to_str());
    assert_eq!(
        fs::metadata(&folder).unwrap().permissions().mode() & 0o077,
        0
    );
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);

    std::os::unix::fs::symlink(&folder, home.path().join("link")).unwrap();
    assert_eq!(home.isolated("link").isolated_name(), one.isolated_name());
    assert_ne!(home.isolated("two").isolated_name(), one.isolated_name());
}

#[test]
fn unusable_isolated_folders_are_refused() {
    let home = Home::new();
    let refuse = |directory: OsString, reason: &str| {
        let error = home.resolve(Some(directory)).unwrap_err();
        assert!(error.contains(reason), "{error}");
    };
    refuse("".into(), "needs a full path");
    refuse("relative/profile".into(), "needs a full path");

    let missing = home.path().join("missing");
    refuse(missing.join("profile").into(), "doesn't exist");
    assert!(!missing.exists());

    let file = home.path().join("file");
    fs::write(&file, b"kept").unwrap();
    refuse(file.clone().into(), "isn't a folder");
    assert_eq!(fs::read(&file).unwrap(), b"kept");

    let closed = home.path().join("closed");
    fs::create_dir(&closed).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o500)).unwrap();
    if fs::write(closed.join("probe"), b"").is_ok() {
        panic!("this test needs an account that file permissions apply to");
    }
    let claim = || match home.resolve(Some(closed.clone().into())).unwrap().claim() {
        Err(Claim::Unusable(error)) => error,
        _ => panic!("claimed a folder that cannot be written to"),
    };
    assert!(claim().contains("Cannot write to"));
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(closed.join("instance.lock"), b"").unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o500)).unwrap();
    assert!(claim().contains("Cannot write to"));
    refuse(closed.join("profile").into(), "Cannot create");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn isolated_profile_refuses_everyday_folders() {
    let home = Home::new();
    let folders = Folders::find(|name| (name == "HOME").then(|| home.path().into()));
    for folder in [folders.native, folders.pilot, folders.electron] {
        let folder = &folder.unwrap();
        fs::create_dir_all(folder.parent().unwrap()).unwrap();
        assert!(!folder.exists());
        let error = home.resolve(Some(folder.into())).unwrap_err();
        assert!(error.contains("everyday Canopy data"), "{error}");
        assert!(!folder.exists());

        fs::create_dir(folder).unwrap();
        let link = home.path().join("link");
        std::os::unix::fs::symlink(folder, &link).unwrap();
        for directory in [folder.clone(), folder.join("inner"), link.clone()] {
            assert!(home.resolve(Some(directory.into())).is_err());
        }
        assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
        fs::remove_file(link).unwrap();
    }
}

/// Runs an ignored test from this binary in its own process, under a shell that first runs
/// `limits`.
pub(crate) fn isolated_run(test: &str, home: &Home, limits: &str) -> std::process::Output {
    Command::new("/bin/bash")
        .args(["-c", &format!("{limits}; exec \"$0\" \"$@\"")])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", test, "--ignored", "--nocapture"])
        .env("CANOPY_TEST_HOME", home.path())
        .output()
        .unwrap()
}

/// The home folder `isolated_run` passed to this process.
pub(crate) fn passed_home() -> Profile {
    let home = std::env::var_os("CANOPY_TEST_HOME").expect("run through isolated_run");
    Profile::resolve(|name| (name == "HOME").then(|| home.clone())).unwrap()
}
