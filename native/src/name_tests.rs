//! The app is called Canopy wherever a person can read its name.

use crate::desktop::APP_ID;
use std::{
    fs,
    path::{Path, PathBuf},
};

const OLD: [&str; 5] = ["pilot", "study", "studies", "trial", "gpui"];

/// Names of saved data and of parts that nobody sees.
const HIDDEN: [(&str, &str); 10] = [
    ("account_store.rs", "canopy-pilot-account-store-v1.invalid"),
    ("account_store.rs", "canopy-pilot-account-store-test.invalid"),
    ("account_store.rs", "canopy-pilot-accounts-v1"),
    ("account_store.rs", "canopy-pilot-synthetic-{}-{}.invalid"),
    ("linux_accounts.rs", "dev.local.canopy-pilot"),
    ("linux_accounts.rs", "dev.local.canopy-pilot.test"),
    ("linux_accounts.rs", "canopy-pilot-accounts-v1"),
    ("profile.rs", "Canopy Pilot"),
    ("profile.rs", "canopy-pilot"),
    ("handoff.rs", ".runfiles/_main/jira_pilot_/jira_pilot"),
];

/// The texts in quotes in Rust code.
fn quoted(code: &str) -> Vec<String> {
    let code = code.replace("feature = \"pilot\"", "").replace("'\"'", "");
    let (mut texts, mut text) = (vec![], None::<String>);
    let mut rest = code.chars().peekable();
    while let Some(letter) = rest.next() {
        match (&mut text, letter) {
            (Some(text), '\\') => text.extend(rest.next()),
            (Some(_), '"') => texts.extend(text.take()),
            (Some(text), _) => text.push(letter),
            (None, '"') => text = Some(String::new()),
            (None, '/') if rest.peek() == Some(&'/') => {
                rest.by_ref().find(|letter| *letter == '\n');
            }
            (None, _) => (),
        }
    }
    texts
}

fn is_old(text: &str) -> bool {
    let text = text.to_lowercase();
    // The class names of the toolkit are not for people.
    !text.starts_with("gpui") && OLD.iter().any(|name| text.contains(name))
}

fn sources(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path());
    entries
        .flat_map(|path| if path.is_dir() { sources(&path) } else { vec![path] })
        .filter(|path| !path.to_str().unwrap().ends_with("tests.rs"))
        .collect()
}

#[test]
fn no_text_in_the_app_has_an_old_name() {
    assert_eq!(quoted(r#"f("a \"b\"", '"') // "no"
        #[cfg(feature = "pilot")] "c""#), ["a \"b\"", "c"]);
    assert!(is_old("CANOPY PILOT") && is_old("GitHub trial") && !is_old("Canopy"));
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut read, mut hidden, mut found) = (0, vec![], vec![]);
    for path in sources(&folder) {
        let name = path.strip_prefix(&folder).unwrap().to_str().unwrap().to_owned();
        for text in quoted(&fs::read_to_string(&path).unwrap()) {
            read += 1;
            match HIDDEN.iter().position(|(file, hidden)| *file == name && *hidden == text) {
                Some(n) => hidden.push(n),
                None if is_old(&text) => found.push(format!("{name}: {text}")),
                None => (),
            }
        }
    }
    assert!(read > 1000, "only {read} texts");
    assert_eq!(found, [""; 0]);
    let gone = (0..HIDDEN.len()).filter(|n| !hidden.contains(n)).map(|n| HIDDEN[n]);
    assert_eq!(gone.collect::<Vec<_>>(), []);
}

#[test]
fn no_message_of_a_command_has_an_old_name() {
    for (file, script) in [
        ("app.sh", include_str!("../app.sh")),
        ("package.sh", include_str!("../package.sh")),
        ("package-app.sh", include_str!("../package-app.sh")),
        ("packaging.sh", include_str!("../packaging.sh")),
        ("bundle.sh", include_str!("../bundle.sh")),
        ("check.sh", include_str!("../check.sh")),
        ("Info.plist", include_str!("../Info.plist")),
        ("launcher.desktop", include_str!("../launcher.desktop")),
    ] {
        let said = script.lines().filter(|line| {
            let shown = ["echo ", "printf ", "<string>", "=", "-string "];
            shown.iter().any(|sign| line.contains(sign)) && !line.trim_start().starts_with('#')
        });
        for line in said {
            // What an earlier build is called, and how Cargo is told what to build.
            let known = ["Canopy Pilot.app", "canopy-pilot", "--features pilot", "capture,pilot"];
            let line = known.iter().fold(line.to_owned(), |line, name| line.replace(name, ""));
            assert!(!is_old(&line), "{file}: {line}");
        }
    }
}

/// Canopy Electron's window and launcher are `canopy-electron`, so a desktop keeps the two apart.
#[test]
fn the_launcher_belongs_to_the_window() {
    let launcher = include_str!("../launcher.desktop");
    let value = |key: &str| launcher.lines().find_map(|line| line.strip_prefix(key)).unwrap();
    assert_eq!(APP_ID, "app.canopy.native");
    assert_eq!(value("StartupWMClass="), APP_ID);
    assert_eq!(value("Icon="), APP_ID);
    assert_eq!(value("Name="), "Canopy");
    let package = include_str!("../package-app.sh");
    for file in ["applications/app.canopy.native.desktop", "$icons/app.canopy.native.png"] {
        assert!(package.contains(file), "{file}");
    }
}
