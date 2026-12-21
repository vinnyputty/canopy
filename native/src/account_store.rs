use std::path::PathBuf;
pub(crate) fn directory() -> Result<PathBuf, &'static str> {
    #[cfg(target_os = "linux")]
    if let Some(dir) = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return Ok(dir.join("canopy-pilot"));
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("Home directory unavailable")?;
    #[cfg(target_os = "linux")]
    return Ok(home.join(".local/state/canopy-pilot"));
    #[cfg(not(target_os = "linux"))]
    Ok(home.join("Library/Application Support/Canopy Pilot"))
}

#[cfg(unix)]
fn lock() -> Result<std::fs::File, &'static str> {
    use std::{
        fs::{self, OpenOptions},
        os::unix::fs::OpenOptionsExt,
    };

    let dir = directory()?;
    fs::create_dir_all(&dir).map_err(|_| "Cannot create account store directory")?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .open(dir.join("accounts-v1.lock"))
        .map_err(|_| "Cannot open account store lock")?;
    file.try_lock().map_err(|_| "Account store is busy")?;
    Ok(file)
}

#[cfg(target_os = "macos")]
mod platform {
    use super::lock;
    use gpui_apple::keychain;
    const SERVER: &str = "canopy-pilot-account-store-v1.invalid";
    const ACCOUNT: &str = "canopy-pilot-accounts-v1";

    fn read(server: &str, account: &str) -> Result<Option<Vec<u8>>, &'static str> {
        match keychain::read_credentials(server).map_err(|_| "Cannot read account Keychain item")? {
            None => Ok(None),
            Some((found, bytes)) if found == account => Ok(Some(bytes)),
            Some(_) => Err("Foreign account Keychain item; refusing access"),
        }
    }

    fn change(
        server: &str,
        account: &str,
        previous: Option<&[u8]>,
        next: Option<&[u8]>,
    ) -> Result<(), &'static str> {
        let current = read(server, account)?;
        if current.as_deref() != previous {
            return Err("Account Keychain item changed; reload before saving");
        }
        match (previous, next) {
            (None, None) => Ok(()),
            (None, Some(bytes)) => {
                if keychain::write_credentials_if_not_exists(server, account, bytes)
                    .map_err(|_| "Cannot create account Keychain item")?
                {
                    Ok(())
                } else {
                    Err("Account Keychain item already exists")
                }
            }
            (Some(_), Some(bytes)) => keychain::write_credentials(server, account, bytes)
                .map_err(|_| "Cannot update account Keychain item"),
            (Some(_), None) => keychain::delete_credentials(server)
                .map_err(|_| "Cannot delete account Keychain item"),
        }
    }

    pub fn load() -> Result<Option<Vec<u8>>, &'static str> {
        let _lock = lock()?;
        read(SERVER, ACCOUNT)
    }

    pub fn replace(previous: Option<&[u8]>, next: Option<&[u8]>) -> Result<(), &'static str> {
        let _lock = lock()?;
        change(SERVER, ACCOUNT, previous, next)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        #[ignore = "Creates and deletes a uniquely named synthetic macOS Keychain item"]
        fn synthetic_keychain_roundtrip_and_stale_refusal() {
            let unique = format!(
                "canopy-pilot-synthetic-{}-{}.invalid",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            struct Cleanup(String);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    let _ = keychain::delete_credentials(&self.0);
                }
            }
            assert_eq!(read(&unique, ACCOUNT).unwrap(), None);
            assert!(
                keychain::write_credentials_if_not_exists(&unique, ACCOUNT, b"synthetic one")
                    .unwrap()
            );
            let _cleanup = Cleanup(unique.clone());
            assert_eq!(
                read(&unique, ACCOUNT).unwrap().as_deref(),
                Some(b"synthetic one".as_slice())
            );
            assert!(change(&unique, ACCOUNT, None, Some(b"overwrite")).is_err());
            change(
                &unique,
                ACCOUNT,
                Some(b"synthetic one"),
                Some(b"synthetic two"),
            )
            .unwrap();
            assert!(change(&unique, ACCOUNT, Some(b"synthetic one"), None).is_err());
            assert_eq!(
                read(&unique, ACCOUNT).unwrap().as_deref(),
                Some(b"synthetic two".as_slice())
            );
            assert!(read(&unique, "foreign").is_err());
            change(&unique, ACCOUNT, Some(b"synthetic two"), None).unwrap();
            assert_eq!(read(&unique, ACCOUNT).unwrap(), None);
        }
    }
}

#[cfg(target_os = "linux")]
#[path = "linux_accounts.rs"]
mod platform;

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use platform::{load, replace};

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn load() -> Result<Option<Vec<u8>>, &'static str> {
    Err("Account persistence requires macOS Keychain")
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn replace(_: Option<&[u8]>, _: Option<&[u8]>) -> Result<(), &'static str> {
    Err("Account persistence requires macOS Keychain")
}
