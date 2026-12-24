use crate::profile::{Lock, Profile};
use std::{fs::TryLockError, io::ErrorKind, path::Path};

/// Holds this profile's lock, then the earlier pilot's, because both apps write the same
/// credential item. A pilot that was never opened here has no folder, and none is created for it.
fn lock(profile: &Profile) -> Result<(Lock, Option<Lock>), &'static str> {
    let refused = |path: &Path, error| match error {
        TryLockError::WouldBlock => "Account store is busy",
        TryLockError::Error(_) => crate::live::intern_name(&format!(
            "Cannot use saved accounts because {} cannot be opened. Check its folder's permissions and retry.",
            path.display()
        )),
    };
    let path = profile.accounts_lock();
    let own = profile.lock(&path).map_err(|error| refused(&path, error))?;
    let pilot = match profile.pilot_accounts_lock() {
        None => None,
        Some(path) => match Lock::take(&path) {
            Ok(lock) => Some(lock),
            Err(TryLockError::Error(error)) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(refused(&path, error)),
        },
    };
    Ok((own, pilot))
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{Profile, lock};
    use gpui_apple::keychain;
    const EVERYDAY: &str = "canopy-pilot-account-store-v1.invalid";
    const SERVER: &str =
        if cfg!(test) { "canopy-pilot-account-store-test.invalid" } else { EVERYDAY };
    const ACCOUNT: &str = "canopy-pilot-accounts-v1";

    fn server(profile: &Profile) -> String {
        profile.isolated_name().map_or_else(
            || SERVER.into(),
            |name| format!("canopy-native-profile:{name}"),
        )
    }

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

    pub fn load(profile: &Profile) -> Result<Option<Vec<u8>>, &'static str> {
        let _lock = lock(profile)?;
        read(&server(profile), ACCOUNT)
    }

    pub fn replace(
        profile: &Profile,
        previous: Option<&[u8]>,
        next: Option<&[u8]>,
    ) -> Result<(), &'static str> {
        let _lock = lock(profile)?;
        change(&server(profile), ACCOUNT, previous, next)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::profile::tests::Home;

        /// Another name would lose the accounts that are already saved.
        #[test]
        fn saved_accounts_keep_their_names() {
            assert_eq!(EVERYDAY, "canopy-pilot-account-store-v1.invalid");
            assert_eq!(ACCOUNT, "canopy-pilot-accounts-v1");
            let home = Home::new();
            let folder = home.path().join("one");
            let one = format!("canopy-native-profile:{}", folder.display());
            assert_eq!(server(&home.isolated("one")), one);
        }

        #[test]
        fn each_profile_names_its_own_keychain_item() {
            let home = Home::new();
            let default = server(&home.default());
            let one = server(&home.isolated("one"));
            assert_eq!(default, SERVER);
            assert_ne!(one, default);
            assert_ne!(one, server(&home.isolated("two")));
            assert_eq!(one, server(&home.isolated("two/../one")));
        }

        #[test]
        #[ignore = "Creates and deletes synthetic macOS Keychain items"]
        fn synthetic_profiles_keep_accounts_apart() {
            let home = Home::new();
            let profiles = [home.default(), home.isolated("one"), home.isolated("two")];
            struct Cleanup(Vec<String>);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    for server in &self.0 {
                        let _ = keychain::delete_credentials(server);
                    }
                }
            }
            let _cleanup = Cleanup(profiles.iter().map(server).collect());
            crate::account_store::tests::profiles_keep_accounts_apart(&profiles);
        }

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
pub fn load(_: &Profile) -> Result<Option<Vec<u8>>, &'static str> {
    Err("Account persistence requires macOS Keychain")
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn replace(_: &Profile, _: Option<&[u8]>, _: Option<&[u8]>) -> Result<(), &'static str> {
    Err("Account persistence requires macOS Keychain")
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::{Lock, Profile, load, lock, replace};
    use crate::profile::tests::Home;
    use std::fs;

    #[test]
    fn default_accounts_hold_the_pilot_lock_too() {
        let home = Home::new();
        let profile = home.default();
        let pilot = profile.pilot_accounts_lock().unwrap();
        let folder = pilot.parent().unwrap();

        assert!(lock(&profile).unwrap().1.is_none());
        assert!(!folder.exists());

        fs::create_dir(folder).unwrap();
        let both = lock(&profile).unwrap();
        assert!(Lock::take(&pilot).is_err());
        assert!(Lock::take(&profile.accounts_lock()).is_err());
        drop(both);

        let old_pilot = Lock::take(&pilot).unwrap();
        assert_eq!(load(&profile), Err("Account store is busy"));
        assert_eq!(
            replace(&profile, None, Some(b"synthetic")),
            Err("Account store is busy")
        );
        assert!(Lock::take(&profile.accounts_lock()).is_ok());
        lock(&home.isolated("one")).unwrap();
        drop(old_pilot);
        lock(&profile).unwrap();
    }

    #[test]
    fn unusable_account_locks_are_named() {
        let home = Home::new();
        let profile = home.default();
        let pilot = profile.pilot_accounts_lock().unwrap();
        fs::create_dir_all(&pilot).unwrap();
        for path in [&pilot, &profile.accounts_lock()] {
            let _ = fs::remove_file(path);
            fs::create_dir_all(path).unwrap();
            let error = lock(&profile).err().unwrap();
            assert_eq!(
                error,
                format!(
                    "Cannot use saved accounts because {} cannot be opened. Check its folder's permissions and retry.",
                    path.display()
                )
            );
        }
        let one = home.isolated("one");
        lock(&one).unwrap();
        assert_eq!(one.pilot_accounts_lock(), None);
    }

    pub fn profiles_keep_accounts_apart(profiles: &[Profile; 3]) {
        for profile in profiles {
            assert_eq!(load(profile).unwrap(), None);
        }
        for (i, profile) in profiles.iter().enumerate() {
            replace(profile, None, Some(&[i as u8])).unwrap();
            for (j, other) in profiles.iter().enumerate() {
                let expected = (j <= i).then(|| vec![j as u8]);
                assert_eq!(load(other).unwrap(), expected);
            }
        }
        for (i, profile) in profiles.iter().enumerate() {
            replace(profile, Some(&[i as u8]), None).unwrap();
            for (j, other) in profiles.iter().enumerate() {
                let expected = (j > i).then(|| vec![j as u8]);
                assert_eq!(load(other).unwrap(), expected);
            }
        }
    }
}
