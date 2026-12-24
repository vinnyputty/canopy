use std::{
    ffi::OsString,
    fs::{self, DirBuilder, File, OpenOptions, TryLockError},
    io::{ErrorKind, Write},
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
    /// Electron's folder.
    electron: Option<PathBuf>,
    isolated: Option<String>,
}

pub struct Lock(File);

#[derive(Debug)]
pub enum Claim {
    Taken,
    Unusable(String),
}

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

/// Where the next contents of a file are written.
pub fn staged(path: &Path) -> PathBuf {
    path.with_extension("tmp")
}

/// The next contents of a file. They are removed again unless they are committed.
pub struct Staged {
    tmp: PathBuf,
    path: PathBuf,
}

impl Staged {
    pub fn commit(self) -> std::io::Result<()> {
        fs::rename(&self.tmp, &self.path)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.tmp);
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
            electron: folders.electron,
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
        let mut created = !directory.is_dir();
        if created && let Err(error) = DirBuilder::new().mode(0o700).create(directory) {
            created = false;
            // Another launch of this profile may have just created it.
            if !directory.is_dir() {
                return Err(match error.kind() {
                    ErrorKind::NotFound => format!(
                        "{VARIABLE} is set to {shown}, but the folder that should contain it doesn't exist. Create that folder first."
                    ),
                    ErrorKind::AlreadyExists => {
                        format!("{VARIABLE} is set to {shown}, which isn't a folder.")
                    }
                    _ => format!(
                        "Cannot create {shown}, the folder {VARIABLE} is set to. Check its permissions or choose another folder."
                    ),
                });
            }
        }
        let result = Self::verify(directory, folders);
        if created && result.is_err() {
            let _ = fs::remove_dir(directory);
        }
        result
    }

    fn verify(directory: &Path, folders: &Folders) -> Result<Self, String> {
        let shown = directory.display();
        let directory = directory
            .canonicalize()
            .map_err(|_| unwritable(directory, true))?;
        if [&folders.native, &folders.pilot, &folders.electron]
            .into_iter()
            .flatten()
            .any(|folder| contains(folder, &directory))
        {
            return Err(format!(
                "{VARIABLE} is set to {shown}, which holds your everyday Canopy data. Choose a separate folder."
            ));
        }
        let name = directory
            .to_str()
            .ok_or_else(|| {
                format!("{VARIABLE} is set to {shown}. Choose a folder whose name is plain text.")
            })?
            .to_owned();
        Ok(Self {
            directory,
            pilot: None,
            electron: folders.electron.clone(),
            isolated: Some(name),
        })
    }

    /// Makes this process the only one using the profile, for as long as the lock is kept.
    pub fn claim(&self) -> Result<Lock, Claim> {
        let unusable = || Claim::Unusable(unwritable(&self.directory, self.isolated.is_some()));
        let lock =
            self.lock(&self.directory.join("instance.lock"))
                .map_err(|error| match error {
                    TryLockError::WouldBlock => Claim::Taken,
                    TryLockError::Error(_) => unusable(),
                })?;
        let probe = self.directory.join(".canopy-write-check");
        let _ = fs::remove_file(&probe);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&probe)
            .map_err(|_| unusable())?;
        let _ = fs::remove_file(probe);
        Ok(lock)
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

    /// Replaces one of this profile's files in one step, or leaves it as it was.
    pub fn replace(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.stage(path, bytes)?.commit()
    }

    /// Writes the next contents of a file beside it. Only `commit` changes the file, and it needs no
    /// more space.
    pub fn stage(&self, path: &Path, bytes: &[u8]) -> std::io::Result<Staged> {
        let staged = Staged {
            tmp: staged(path),
            path: path.to_owned(),
        };
        let _ = fs::remove_file(&staged.tmp);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged.tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(staged)
    }

    /// The folder other launches reach the running copy through.
    pub fn instance(&self) -> PathBuf {
        self.directory.join("instance")
    }

    /// Holds a folder of saved trees for each account.
    pub fn trees(&self) -> PathBuf {
        self.directory.join("trees-v1")
    }

    /// Holds a folder of unsent text for each account.
    pub fn drafts(&self) -> PathBuf {
        self.directory.join("drafts-v1")
    }

    pub fn settings(&self) -> PathBuf {
        self.directory.join("settings-v1.json")
    }

    /// What the last import from Electron changed.
    pub fn import(&self) -> PathBuf {
        self.directory.join("import-v1.json")
    }

    /// The same for an import that is under way.
    pub fn next_import(&self) -> PathBuf {
        self.directory.join("import-v1.next.json")
    }

    /// Electron's folder, if this profile looks for a workspace there.
    pub fn electron(&self) -> Option<&Path> {
        self.electron_private().filter(|_| self.isolated.is_none())
    }

    /// Electron's folder, which no profile may read private data from.
    pub fn electron_private(&self) -> Option<&Path> {
        self.electron.as_deref()
    }

    pub fn window(&self) -> PathBuf {
        self.directory.join("window-v1.json")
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

fn unwritable(directory: &Path, isolated: bool) -> String {
    let shown = directory.display();
    if isolated {
        format!(
            "Cannot write to {shown}, the folder {VARIABLE} is set to. Check its permissions or choose another folder."
        )
    } else {
        format!(
            "Cannot write to {shown}, where Canopy keeps your workspaces. Check its permissions and the space left on the disk."
        )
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
