//! Shows what an import of a real file would do. Everything it writes is in a temporary folder.

use super::{tests::text, *};
use crate::{
    electron::tests::{github, jira},
    pilot::Reader,
    profile::{Profile, tests::Home},
};
use std::{fmt::Write as _, path::PathBuf, prelude::v1::test};

/// Accounts that own everything in the file, and the IDs it knows them by. Browser sign-ins have
/// none, because they never match.
fn owners(file: &electron::Workspace) -> (Vec<Account>, Vec<String>) {
    let ids = mentioned(file).into_iter().filter(|id| *id != DEMO && !from_browser(id));
    ids.enumerate()
        .map(|(n, id)| {
            let known = file.connections.iter().find(|connection| connection.id == id);
            let number = n + 1;
            let credentials = if id.starts_with("github:") {
                let (roots, _) = belongings(id, file);
                let mut repositories = vec![];
                for root in roots {
                    let repository = root.split('#').next().unwrap_or_default();
                    note(&mut repositories, &repository.to_lowercase());
                }
                Credentials {
                    provider: "github".into(),
                    repositories,
                    ..Default::default()
                }
            } else {
                let site = known.map(|connection| connection.url.trim_start_matches("https://"));
                Credentials {
                    provider: "jira".into(),
                    site: site.map_or(format!("site-{number}.atlassian.net"), str::to_owned),
                    ..Default::default()
                }
            };
            let account = Account {
                credentials,
                id: format!("rehearsal-{number}"),
                label: known.map_or(format!("Account {number}"), |known| known.name.clone()),
                temporary: false,
                limit: Default::default(),
                stop: Default::default(),
            };
            (account, id.to_owned())
        })
        .unzip()
}

/// The workspace and settings files.
fn files(profile: &Profile) -> [Option<Vec<u8>>; 2] {
    [profile.workspaces(), profile.settings()].map(|path| read(&path).unwrap())
}

fn opened(profile: &Profile) -> Store {
    let mut store = Store::new(profile);
    store.refresh().unwrap();
    store
}

/// Imports into `profile`, closes it, opens it again and undoes the import.
fn there_and_back(
    profile: &Profile,
    accounts: &[Account],
    ids: &[String],
    file: &electron::Workspace,
) -> Result<Vec<Section>, String> {
    let mut store = opened(profile);
    let (before, data) = (files(profile), store.data.clone());
    let plan = store.plan_for(accounts, ids, file, &Map::new());
    if plan.is_empty() {
        return Ok(plan.sections);
    }
    store.import(&plan, Path::new("rehearsal"), SystemTime::now())?;
    let mut store = opened(profile);
    if !plan.accounts.iter().all(|(name, change)| store.data.get(name) == change.after.as_ref()) {
        return Err("The import saved something else than the preview says.".into());
    }
    if !store.plan_for(accounts, ids, file, &Map::new()).is_empty() {
        return Err("Importing the file a second time would add something again.".into());
    }
    let last = store.last_import(accounts)?.ok_or("There is no import to undo.")?;
    if !last.since.is_empty() {
        return Err(format!("Undo names work nobody did:\n{}", text(&last.since)));
    }
    store.undo_import(accounts, &last)?;
    let after = files(profile);
    if opened(profile).data != data || after[1] != before[1] {
        return Err("Undo did not bring the workspace back.".into());
    }
    if before[0].is_some() && after[0] != before[0] {
        return Err("Undo brought the workspace back, but its file has other bytes.".into());
    }
    Ok(plan.sections)
}

fn rehearse(file: &electron::Workspace) -> Result<String, String> {
    let (accounts, ids) = owners(file);
    let mut report = String::new();
    let home = Home::new();
    let preview = there_and_back(&home.default(), &accounts, &ids, file)?;
    writeln!(report, "PREVIEW, with nothing in Canopy yet\n\n{}", text(&preview)).unwrap();
    report.push_str("New profile: imported, restarted, undone. The workspace is empty again.\n");

    let home = Home::new();
    let profile = home.default();
    let mut store = opened(&profile);
    for account in &accounts {
        let root = match account.credentials.repositories.first() {
            Some(repository) => format!("{repository}#999999"),
            None => "REHEARSAL-1".into(),
        };
        let mut own = Workspace::sample(vec![], &[("Rehearsal", &root, "search")]);
        own.add_tab(&root);
        own.pinned = vec![root.clone()];
        own.recent = vec![root];
        store.put(account, Some(own)).unwrap();
    }
    let settings = br#"{"theme":"light","reading":{"textSize":"small"}}"#;
    profile.replace(&profile.settings(), settings).unwrap();
    there_and_back(&profile, &accounts, &ids, file)?;
    report.push_str(
        "Profile in use: imported, restarted, undone. The workspace and settings files came back byte for byte.\n",
    );
    Ok(report)
}

#[test]
fn accounts_are_made_up_for_everything_that_can_match() {
    for (file, other) in [(jira(), None), (github(), Some("Whole repositories: harbor/lantern"))] {
        let report = rehearse(&file).unwrap();
        assert!(report.contains("byte for byte"));
        assert!(!report.contains("Connect these accounts first"), "{report}");
        assert!(!report.contains("Issues in other repositories"), "{report}");
        assert!(report.contains("Browser sign-ins") && report.contains("COVE-7"));
        assert!(other.is_none_or(|other| report.contains(other)), "{report}");
    }
}

#[test]
#[ignore = "Reads the file in CANOPY_IMPORT_FILE. Run bazel run //native:rehearse-import"]
fn a_file_of_your_own() {
    let variable = |name| PathBuf::from(std::env::var_os(name).unwrap_or_default());
    let (path, reader) = (variable("CANOPY_IMPORT_FILE"), variable("CANOPY_IMPORT_READER"));
    // Electron's own folder, so that the same files in it are refused.
    let everyday = Profile::resolve(|name| {
        let allowed = name != "CANOPY_USER_DATA";
        allowed.then(|| std::env::var_os(name)).flatten()
    });
    let folder = everyday.as_ref().ok().and_then(Profile::electron_private);
    let stamp = || {
        let file = std::fs::metadata(&path).ok()?;
        Some((file.modified().ok()?, std::fs::read(&path).ok()?))
    };
    let result = electron::read(&path, folder).and_then(|contents| {
        let before = stamp();
        let file = electron::parse(&contents, |message| {
            Reader::launch(reader.to_str().unwrap(), &["workspace".into()])?.exchange(message)
        })?;
        Ok((before, file))
    });
    let (before, file) = match result {
        Ok(read) => read,
        Err(problem) => {
            println!("\n{}\n", problem.explain(&path));
            std::process::exit(1);
        }
    };
    println!("\nREHEARSAL OF {}", path.display());
    println!(
        "Every token and GitHub account in it counts as connected here, with all of its repositories.\n"
    );
    match rehearse(&file) {
        Ok(report) => println!("{report}"),
        Err(problem) => panic!("{problem}"),
    }
    assert!(before == stamp(), "the file changed");
    println!("The file you chose is unchanged.\n");
}
