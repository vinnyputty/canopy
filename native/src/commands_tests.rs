use super::*;
use std::collections::BTreeMap;

const AREAS: [Area; 8] = [
    Area::Everywhere,
    Area::Tree,
    Area::NextTasks,
    Area::Help,
    Area::Trial,
    Area::Edit,
    Area::Writing,
    Area::Accounts,
];

#[test]
fn every_action_says_what_it_is() {
    let mut helps = BTreeMap::new();
    for command in Command::ALL {
        let Definition { name, help, keys, places, .. } = command.definition();
        for words in [name, help] {
            assert!(!words.trim().is_empty(), "{command:?} has no words");
            assert!(!words.ends_with('.'), "{command:?}: {words}");
            let first = words.chars().next().unwrap();
            assert!(first.is_uppercase() || first == '+', "{command:?}: {words}");
        }
        assert_eq!(keys.is_empty(), places.is_empty(), "{command:?}");
        if !keys.is_empty() {
            assert_eq!(helps.insert(help, command), None, "{help} is said twice");
        }
    }
}

#[test]
fn no_two_actions_share_a_shortcut() {
    for area in AREAS {
        let mut taken = BTreeMap::new();
        for command in Command::ALL {
            let definition = command.definition();
            // What works everywhere must not be taken anywhere.
            let works = definition.places.contains(&area)
                || definition.places.contains(&Area::Everywhere);
            for key in definition.keys.iter().filter(|_| works) {
                let chord = Chord::read(key);
                let shown = [chord.shown(true), chord.shown(false)];
                assert_eq!(taken.insert(shown, command), None, "{key} in {area:?}");
            }
        }
    }
}

#[test]
fn shortcuts_read_as_each_system_writes_them() {
    let read = |keys: &'static [&'static str]| {
        [shown(keys, true), shown(keys, false), spoken(keys, true), spoken(keys, false)]
    };
    assert_eq!(read(&["secondary-k"]), ["⌘K", "Ctrl+K", "Command K", "Control K"]);
    assert_eq!(
        read(&["secondary-shift-t"]),
        ["⇧⌘T", "Ctrl+Shift+T", "Command Shift T", "Control Shift T"]
    );
    assert_eq!(
        read(&["alt-left", "secondary-[", "backspace"]),
        [
            "⌥←, ⌘[ or Backspace",
            "Alt+Left, Ctrl+[ or Backspace",
            "Option Left, Command left bracket or Backspace",
            "Alt Left, Control left bracket or Backspace",
        ]
    );
    assert_eq!(read(&["/"]), ["/", "/", "slash", "slash"]);
    assert_eq!(
        read(Command::SwitchTab.definition().keys)[..2],
        ["⌘1 to ⌘9", "Ctrl+1 to Ctrl+9"]
    );
    assert!(Command::EndTrial.shortcut().is_none());
    assert!(Command::SwitchTab.nth_shortcut(9).is_none());
    let mac = cfg!(target_os = "macos");
    let second = Command::SwitchTab.nth_shortcut(1).unwrap();
    assert_eq!(second.shown, if mac { "⌘2" } else { "Ctrl+2" });
}

#[gpui_kit::test]
fn a_shortcut_needs_exactly_its_keys(cx: &mut gpui_kit::TestAppContext) {
    cx.update(|cx| {
        let os = cx.platform_info().os;
        let asked = |key: &str, area| pressed(&Keystroke::parse_with_os(key, os).unwrap(), area, cx);
        let tree = |key: &str| asked(key, Area::Tree);
        assert_eq!(tree("secondary-w"), Some(Command::CloseTab));
        assert_eq!(tree("secondary-9"), Some(Command::SwitchTab));
        assert_eq!(tree("secondary-r"), Some(Command::Refresh));
        assert_eq!(tree("r"), Some(Command::ResetFilters));
        // A letter works with Caps Lock or Shift too, but not with anything else held.
        assert_eq!(tree("shift-r"), Some(Command::ResetFilters));
        for key in ["alt-r", "ctrl-cmd-r", "secondary-shift-r", "secondary-alt-r", "secondary-0"] {
            assert_eq!(tree(key), None, "{key}");
        }
        assert_eq!(tree("secondary-shift-t"), Some(Command::ReopenTab));
        assert_eq!(tree("secondary-t"), None);
        // The other system's key does nothing.
        let other = if cfg!(target_os = "macos") { "ctrl" } else { "cmd" };
        for key in ["w", "r", "1", "[", "shift-t", "shift-g"] {
            assert_eq!(tree(&format!("{other}-{key}")), None, "{other}-{key}");
        }
        assert_eq!(asked("d", Area::NextTasks), None);
        assert_eq!(asked("escape", Area::Help), Some(Command::Leave));
    });
}

/// The rows of the table in the README.
fn table() -> Vec<[String; 3]> {
    let commands = Command::ALL.iter().map(|command| command.definition());
    let commands = commands.filter(|definition| !definition.keys.is_empty());
    let row = |definition: Definition| {
        let keys = definition.keys;
        [definition.help.to_owned(), shown(keys, true), shown(keys, false)]
    };
    commands.map(row).collect()
}

#[test]
fn the_readme_lists_the_same_shortcuts() {
    let readme = include_str!("../README.md");
    let (_, after) = readme.split_once("## Keyboard and history").unwrap();
    let (section, _) = after.split_once("\n## ").unwrap();
    let rows = section.lines().filter(|line| line.starts_with('|')).skip(2);
    let cells = |line: &str| -> Vec<String> {
        line.trim_matches('|').split('|').map(|cell| cell.trim().to_owned()).collect()
    };
    let written: Vec<_> = rows.map(cells).collect();
    let wanted = table();
    let lines = wanted.iter().map(|row| format!("| {} |\n", row.join(" | ")));
    assert_eq!(
        written,
        wanted,
        "the table should be:\n| Action | macOS | Linux |\n| - | - | - |\n{}",
        lines.collect::<String>()
    );
}
