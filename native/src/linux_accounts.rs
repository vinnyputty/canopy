use super::Profile;
use futures_lite::future::block_on;
use oo7::dbus::{Collection, Item, Service};

const EVERYDAY: &str = "dev.local.canopy-pilot";
const APPLICATION: &str = if cfg!(test) { "dev.local.canopy-pilot.test" } else { EVERYDAY };
const ACCOUNT: (&str, &str) = ("account", "canopy-pilot-accounts-v1");

// A search also returns items that carry extra attributes, so isolated profiles need their own
// application value to stay out of the everyday profile's results.
fn attributes(profile: &Profile) -> Vec<(&str, &str)> {
    match profile.isolated_name() {
        None => vec![("application", APPLICATION), ACCOUNT],
        Some(name) => vec![
            ("application", "app.canopy.native.isolated"),
            ("profile", name),
            ACCOUNT,
        ],
    }
}
const UNAVAILABLE: &str = "Start Secret Service and retry, or use a session connection.";
const LOCKED: &str =
    "Unlock the default Secret Service collection and retry, or use a session connection.";
const READ: &str = "Cannot read saved accounts. Check Secret Service and retry.";
const WRITE: &str = "Cannot save accounts. Reload accounts and check Secret Service.";

async fn collection() -> Result<Collection, &'static str> {
    let service = Service::encrypted().await.map_err(|_| UNAVAILABLE)?;
    let collection = service
        .with_alias(Service::DEFAULT_COLLECTION)
        .await
        .map_err(|_| UNAVAILABLE)?
        .ok_or(
            "Create a default Secret Service collection and retry, or use a session connection.",
        )?;
    if collection.is_locked().await.map_err(|_| UNAVAILABLE)? {
        return Err(LOCKED);
    }
    Ok(collection)
}

async fn read(
    collection: &Collection,
    profile: &Profile,
) -> Result<Option<(Item, Vec<u8>)>, &'static str> {
    let mut matches = collection
        .search_items(&attributes(profile))
        .await
        .map_err(|_| READ)?;
    if matches.len() > 1 {
        return Err(
            "Multiple Canopy account entries in Secret Service. Resolve duplicates before retrying.",
        );
    }
    let Some(item) = matches.pop() else {
        return Ok(None);
    };
    if item.is_locked().await.map_err(|_| READ)? {
        return Err(LOCKED);
    }
    let bytes = item.secret().await.map_err(|_| READ)?;
    Ok(Some((item, bytes.as_ref().to_vec())))
}

pub fn load(profile: &Profile) -> Result<Option<Vec<u8>>, &'static str> {
    let _lock = super::lock(profile)?;
    block_on(async {
        Ok(read(&collection().await?, profile)
            .await?
            .map(|(_, bytes)| bytes))
    })
}

pub fn replace(
    profile: &Profile,
    previous: Option<&[u8]>,
    next: Option<&[u8]>,
) -> Result<(), &'static str> {
    let _lock = super::lock(profile)?;
    block_on(async {
        let collection = collection().await?;
        let current = read(&collection, profile).await?;
        if current.as_ref().map(|(_, bytes)| bytes.as_slice()) != previous {
            return Err("Saved accounts changed. Reload accounts before saving.");
        }
        match (current, next) {
            (None, None) => (),
            (None, Some(bytes)) => {
                let label = profile.isolated_name().map_or_else(
                    || "Canopy accounts".into(),
                    |name| format!("Canopy accounts for {name}"),
                );
                collection
                    .create_item(&label, &attributes(profile), bytes, false, None)
                    .await
                    .map_err(|_| WRITE)?;
            }
            (Some((item, _)), Some(bytes)) => item.set_secret(bytes).await.map_err(|_| WRITE)?,
            (Some((item, _)), None) => item.delete(None).await.map_err(|_| WRITE)?,
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::tests::Home;

    /// Other attributes would lose the accounts that are already saved.
    #[test]
    fn saved_accounts_keep_their_attributes() {
        assert_eq!(EVERYDAY, "dev.local.canopy-pilot");
        let account = ("account", "canopy-pilot-accounts-v1");
        let home = Home::new();
        assert_eq!(attributes(&home.default()), [("application", APPLICATION), account]);
        let folder = home.path().join("one");
        assert_eq!(
            attributes(&home.isolated("one")),
            [
                ("application", "app.canopy.native.isolated"),
                ("profile", folder.to_str().unwrap()),
                account,
            ]
        );
    }

    #[test]
    #[ignore = "Requires a disposable D-Bus session and empty temporary keyring"]
    fn isolated_secret_service() {
        assert_eq!(
            std::env::var("CANOPY_DISPOSABLE_KEYRING").as_deref(),
            Ok("1")
        );
        let home = Home::new();
        let profile = &home.default();
        assert_eq!(load(profile).unwrap(), None);
        let one = b"synthetic one".as_slice();
        let two = b"synthetic two".as_slice();
        replace(profile, None, Some(one)).unwrap();
        assert_eq!(load(profile).unwrap().as_deref(), Some(one));
        assert!(replace(profile, None, Some(two)).is_err());
        replace(profile, Some(one), Some(two)).unwrap();
        assert!(replace(profile, Some(one), None).is_err());
        assert_eq!(load(profile).unwrap().as_deref(), Some(two));
        replace(profile, Some(two), None).unwrap();
        assert_eq!(load(profile).unwrap(), None);
        crate::account_store::tests::profiles_keep_accounts_apart(&[
            home.default(),
            home.isolated("one"),
            home.isolated("two"),
        ]);
    }
}
