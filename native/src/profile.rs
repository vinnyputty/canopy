use std::{
    ffi::OsString,
    fs::{self, DirBuilder, File, OpenOptions, TryLockError},
    io::ErrorKind,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

pub const VARIABLE: &str = "CANOPY_USER_DATA";
const WORKSPACES: &str = "workspaces-v1.json";
const ACCOUNTS_LOCK: &str = "accounts-v1.lock";

/// Where one copy of the app keeps its files and which saved accounts it may use.
#[derive(Clone, Debug)]
pub struct Profile {
    directory: PathBuf,
    pilot: Option<PathBuf>,
    isolated: Option<String>,
}

pub struct Lock(File);

impl Lock {
    /// Fails with `NotFound` if the folder is missing.
    pub fn take(path: &Path) -> Result<Self, TryLockError> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path)
            .map_err(TryLockError::Error)?;
        file.try_lock()?;
        Ok(Self(file))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // A process being launched on another thread briefly shares this file. Closing our copy
        // would leave the lock held until that launch finishes.
        let _ = self.0.unlock();
    }
}

/// The folders an isolated profile must stay out of. Each is `None` when its location is unknown.
struct Folders {
    native: Option<PathBuf>,
    pilot: Option<PathBuf>,
    electron: Option<PathBuf>,
}

impl Folders {
    fn find(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let absolute = |name| {
            variable(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let home = |folder| Some(absolute("HOME")?.join(folder));
        let (state, config, native, pilot) = if cfg!(target_os = "macos") {
            let support = home("Library/Application Support");
            (support.clone(), support, "Canopy Native", "Canopy Pilot")
        } else {
            (
                absolute("XDG_STATE_HOME").or_else(|| home(".local/state")),
                absolute("XDG_CONFIG_HOME").or_else(|| home(".config")),
                "canopy-native",
                "canopy-pilot",
            )
        };
        Self {
            native: state.as_ref().map(|state| state.join(native)),
            pilot: state.map(|state| state.join(pilot)),
            electron: config.map(|config| config.join("Canopy")),
        }
    }
}

impl Profile {
    pub fn from_environment() -> Result<Self, String> {
        Self::resolve(|name| std::env::var_os(name))
    }

    pub(crate) fn resolve(variable: impl Fn(&str) -> Option<OsString>) -> Result<Self, String> {
        let folders = Folders::find(&variable);
        if let Some(directory) = variable(VARIABLE) {
            return Self::isolated(Path::new(&directory), &folders);
        }
        Ok(Self {
            directory: folders
                .native
                .ok_or("Your home folder is unknown. Set HOME and try again.")?,
            pilot: folders.pilot,
            isolated: None,
        })
    }

    fn isolated(directory: &Path, folders: &Folders) -> Result<Self, String> {
        let shown = directory.display();
        if !directory.is_absolute() {
            return Err(format!(
                "{VARIABLE} needs a full path that starts with /. It is set to \"{shown}\"."
            ));
        }
        if folders.native.is_none() {
            return Err(format!(
                "Your home folder is unknown, so the app cannot tell whether {shown} holds your everyday Canopy data. Set HOME and try again."
            ));
        }
        let created = !directory.is_dir();
        if created {
            DirBuilder::new()
                .mode(0o700)
                .create(directory)
                .map_err(|error| match error.kind() {
                    ErrorKind::NotFound => format!(
                        "{VARIABLE} is set to {shown}, but the folder that should contain it doesn't exist. Create that folder first."
                    ),
                    ErrorKind::AlreadyExists => {
                        format!("{VARIABLE} is set to {shown}, which isn't a folder.")
                    }
                    _ => format!(
                        "Cannot create {shown}, the folder {VARIABLE} is set to. Check its permissions or choose another folder."
                    ),
                })?;
        }
        let result = Self::verify(directory, folders);
        if created && result.is_err() {
            let _ = fs::remove_dir(directory);
        }
        result
    }

    fn verify(directory: &Path, folders: &Folders) -> Result<Self, String> {
        let shown = directory.display();
        let unwritable = || {
            format!(
                "Cannot write to {shown}, the folder {VARIABLE} is set to. Check its permissions or choose another folder."
            )
        };
        let directory = directory.canonicalize().map_err(|_| unwritable())?;
        if [&folders.native, &folders.pilot, &folders.electron]
            .into_iter()
            .flatten()
            .any(|folder| contains(folder, &directory))
        {
            return Err(format!(
                "{VARIABLE} is set to {shown}, which holds your everyday Canopy data. Choose a separate folder."
            ));
        }
        let probe = directory.join(format!(".canopy-write-check-{}", std::process::id()));
        let _ = fs::remove_file(&probe);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&probe)
            .map_err(|_| unwritable())?;
        let _ = fs::remove_file(probe);
        let name = directory
            .to_str()
            .ok_or_else(|| {
                format!("{VARIABLE} is set to {shown}. Choose a folder whose name is plain text.")
            })?
            .to_owned();
        Ok(Self {
            directory,
            pilot: None,
            isolated: Some(name),
        })
    }

    /// Takes an exclusive lock on one of this profile's files without waiting for it.
    pub fn lock(&self, path: &Path) -> Result<Lock, TryLockError> {
        self.create().map_err(TryLockError::Error)?;
        Lock::take(path)
    }

    fn create(&self) -> std::io::Result<()> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.directory)
    }

    pub fn workspaces(&self) -> PathBuf {
        self.directory.join(WORKSPACES)
    }

    pub fn pilot_workspaces(&self) -> Option<PathBuf> {
        Some(self.pilot.as_ref()?.join(WORKSPACES))
    }

    pub fn accounts_lock(&self) -> PathBuf {
        self.directory.join(ACCOUNTS_LOCK)
    }

    pub fn pilot_accounts_lock(&self) -> Option<PathBuf> {
        Some(self.pilot.as_ref()?.join(ACCOUNTS_LOCK))
    }

    /// Names the separate credential item of an isolated profile.
    pub fn isolated_name(&self) -> Option<&str> {
        self.isolated.as_deref()
    }
}

fn contains(folder: &Path, path: &Path) -> bool {
    let identity = |path: &Path| fs::metadata(path).ok().map(|m| (m.dev(), m.ino()));
    identity(folder).is_some_and(|folder| {
        path.ancestors()
            .any(|parent| identity(parent) == Some(folder))
    })
}

#[cfg(test)]
#[path = "profile_tests.rs"]
pub(crate) mod tests;
