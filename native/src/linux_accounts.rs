use futures_lite::future::block_on;
use oo7::dbus::{Collection, Item, Service};

const ATTRS: [(&str, &str); 2] = [
    #[cfg(not(test))]
    ("application", "dev.local.canopy-pilot"),
    #[cfg(test)]
    ("application", "dev.local.canopy-pilot.test"),
    ("account", "canopy-pilot-accounts-v1"),
];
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

async fn read(collection: &Collection) -> Result<Option<(Item, Vec<u8>)>, &'static str> {
    let mut matches = collection.search_items(&ATTRS).await.map_err(|_| READ)?;
    if matches.len() > 1 {
        return Err(
            "Multiple Canopy Pilot entries in Secret Service. Resolve duplicates before retrying.",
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

pub fn load() -> Result<Option<Vec<u8>>, &'static str> {
    let _lock = super::lock()?;
    block_on(async { Ok(read(&collection().await?).await?.map(|(_, bytes)| bytes)) })
}

pub fn replace(previous: Option<&[u8]>, next: Option<&[u8]>) -> Result<(), &'static str> {
    let _lock = super::lock()?;
    block_on(async {
        let collection = collection().await?;
        let current = read(&collection).await?;
        if current.as_ref().map(|(_, bytes)| bytes.as_slice()) != previous {
            return Err("Saved accounts changed. Reload accounts before saving.");
        }
        match (current, next) {
            (None, None) => (),
            (None, Some(bytes)) => {
                collection
                    .create_item("Canopy Pilot accounts", &ATTRS, bytes, false, None)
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

    #[test]
    #[ignore = "Requires a disposable D-Bus session and empty temporary keyring"]
    fn isolated_secret_service() {
        assert_eq!(
            std::env::var("CANOPY_DISPOSABLE_KEYRING").as_deref(),
            Ok("1")
        );
        assert_eq!(load().unwrap(), None);
        let one = b"synthetic one".as_slice();
        let two = b"synthetic two".as_slice();
        replace(None, Some(one)).unwrap();
        assert_eq!(load().unwrap().as_deref(), Some(one));
        assert!(replace(None, Some(two)).is_err());
        replace(Some(one), Some(two)).unwrap();
        assert!(replace(Some(one), None).is_err());
        assert_eq!(load().unwrap().as_deref(), Some(two));
        replace(Some(two), None).unwrap();
        assert_eq!(load().unwrap(), None);
    }
}
