use super::*;
use crate::{
    account_window::harness::{App as Window_, Screen},
    look::look,
    profile::tests::Home,
};
use gpui_kit::{TestAppContext, px, size};
use serde_json::json;
use std::fs;

const OPEN: &str = "secondary-,";
const EVERYTHING: [(&str, &str, &str); 11] = [
    ("Theme", "System", "RadioButton"),
    ("Theme", "Light", "RadioButton"),
    ("Theme", "Dark", "RadioButton"),
    ("Palette", "Default", "RadioButton"),
    ("Palette", "Ocean", "RadioButton"),
    ("Palette", "Forest", "RadioButton"),
    ("Text size", "Small", "RadioButton"),
    ("Text size", "Medium", "RadioButton"),
    ("Text size", "Large", "RadioButton"),
    ("Row spacing", "Compact", "RadioButton"),
    ("Row spacing", "Comfortable", "RadioButton"),
];

fn read(stored: Value) -> Choices {
    Choices::read(stored.as_object().unwrap())
}

fn chosen(app: &mut Window_) -> Choices {
    app.v.update(|_, cx| cx.global::<Settings>().choices)
}

fn choose(app: &mut Window_, to: impl FnOnce(&mut Choices)) {
    app.v.update(|_, cx| change(cx, to));
}

fn on_disk(app: &Window_) -> Value {
    serde_json::from_slice(&fs::read(app.profile.settings()).unwrap()).unwrap()
}

fn dark(app: &mut Window_) -> bool {
    app.v.update(|_, cx| look(cx).dark)
}

fn checked(screen: &Screen) -> Vec<&str> {
    EVERYTHING
        .iter()
        .filter(|(_, label, role)| screen.get(role, label)["toggled"] == "True")
        .map(|(_, label, _)| *label)
        .collect()
}

#[test]
fn a_new_profile_starts_medium_and_comfortable() {
    let choices = read(json!({}));
    assert_eq!(choices, Choices::default());
    assert_eq!(
        (choices.theme, choices.palette, choices.text, choices.spacing),
        (Theme::System, Palette::Default, TextSize::Medium, Spacing::Comfortable)
    );
}

#[test]
fn each_value_that_makes_no_sense_gets_its_own_default() {
    for (stored, expected) in [
        (
            json!({"theme": "dark", "palette": "solar", "reading": {"textSize": "large", "spacing": 7}}),
            (Theme::Dark, Palette::Default, TextSize::Large, Spacing::Comfortable),
        ),
        (
            json!({"theme": null, "palette": "forest", "reading": "large"}),
            (Theme::System, Palette::Forest, TextSize::Medium, Spacing::Comfortable),
        ),
        (
            json!({"theme": ["dark"], "reading": {"textSize": "huge", "spacing": "compact"}}),
            (Theme::System, Palette::Default, TextSize::Medium, Spacing::Compact),
        ),
    ] {
        let c = read(stored.clone());
        assert_eq!((c.theme, c.palette, c.text, c.spacing), expected, "{stored}");
    }
}

#[test]
fn saving_leaves_what_a_newer_version_stored() {
    let newer = json!({
        "theme": "solar", "columns": ["key"],
        "reading": {"textSize": "huge", "spacing": "compact", "font": "serif"},
    });
    let mut stored = newer.as_object().unwrap().clone();
    let before = Choices::read(&stored);
    let after = Choices {
        palette: Palette::Ocean,
        spacing: Spacing::Comfortable,
        ..before
    };
    after.write(before, &mut stored);
    let mut expected = newer;
    expected["palette"] = "ocean".into();
    expected["reading"]["spacing"] = "comfortable".into();
    assert_eq!(Value::from(stored), expected);

    let mut odd = json!({"reading": 3}).as_object().unwrap().clone();
    after.write(before, &mut odd);
    assert_eq!(
        Value::from(odd),
        json!({"palette": "ocean", "reading": {"spacing": "comfortable"}})
    );
}

fn restart(app: &mut Window_, system: WindowAppearance) {
    let kept = Kept::load(&app.profile);
    app.v.update(|_, cx| start(kept, system, cx));
}

#[gpui_kit::test]
fn choices_last_and_belong_to_their_profile(cx: &mut TestAppContext) {
    let mut app = Window_::with_tree(cx);
    let workspaces = app.saved();
    choose(&mut app, |c| {
        *c = Choices {
            theme: Theme::Dark,
            palette: Palette::Forest,
            text: TextSize::Large,
            spacing: Spacing::Compact,
        }
    });
    let picked = chosen(&mut app);
    assert_eq!(
        on_disk(&app),
        json!({"theme": "dark", "palette": "forest",
            "reading": {"textSize": "large", "spacing": "compact"}})
    );
    assert_eq!(app.saved(), workspaces);

    app.v.update(|_, cx| start(Kept::default(), WindowAppearance::Light, cx));
    assert_eq!(chosen(&mut app), Choices::default());
    assert!(!dark(&mut app));
    restart(&mut app, WindowAppearance::Light);
    assert_eq!(chosen(&mut app), picked);
    assert!(dark(&mut app));

    let other = Home::new();
    let kept = Kept::load(&other.default());
    assert!(kept.stored.is_none());
}

#[gpui_kit::test]
fn a_damaged_file_costs_only_the_settings(cx: &mut TestAppContext) {
    let mut app = Window_::with_tree(cx);
    let workspaces = app.saved();
    let accounts = app.place();
    for damaged in [&b""[..], b"{", b"[]", b"null", b"\xff\xfe{}", b"{\"theme\": \"dark\""] {
        fs::write(app.profile.settings(), damaged).unwrap();
        restart(&mut app, WindowAppearance::Light);
        assert_eq!(chosen(&mut app), Choices::default());
        app.shown();
        assert_eq!(fs::read(app.profile.settings()).unwrap(), damaged);
        choose(&mut app, |c| c.palette = Palette::Ocean);
        assert_eq!(on_disk(&app), json!({"palette": "ocean"}));
        assert_eq!(app.saved(), workspaces);
        assert_eq!(app.place(), accounts);
    }
}

#[gpui_kit::test]
fn a_change_that_cannot_be_saved_says_so_until_it_can(cx: &mut TestAppContext) {
    const NOTE: &str = "Canopy couldn't save this change. It lasts until you quit.";
    let mut app = Window_::with_tree(cx);
    app.press(OPEN);
    assert!(app.screen().with_role("Alert").is_empty());
    fs::create_dir(app.profile.settings()).unwrap();
    choose(&mut app, |c| c.theme = Theme::Dark);
    assert!(dark(&mut app));
    app.screen().get("Alert", NOTE);

    fs::remove_dir(app.profile.settings()).unwrap();
    // Choosing the same again is a way to retry.
    choose(&mut app, |c| c.theme = Theme::Dark);
    assert!(app.screen().named("Alert", NOTE).is_none());
    assert_eq!(on_disk(&app), json!({"theme": "dark"}));
    // Nothing is written when nothing changes.
    fs::remove_file(app.profile.settings()).unwrap();
    choose(&mut app, |c| c.theme = Theme::Dark);
    assert!(!app.profile.settings().exists());
}

#[gpui_kit::test]
fn a_window_without_a_profile_of_its_own_says_its_changes_end(cx: &mut TestAppContext) {
    let mut app = Window_::with_tree(cx);
    let stored = json!({"theme": "dark"});
    fs::write(app.profile.settings(), stored.to_string()).unwrap();
    let kept = Kept::read(&app.profile);
    app.v.update(|_, cx| start(kept, WindowAppearance::Light, cx));
    assert!(dark(&mut app));
    let screen = app.press(OPEN);
    screen.get("Status", "Changes here last until you close this window.");
    assert_eq!(screen.focused(), "Dark");
    choose(&mut app, |c| c.theme = Theme::Light);
    assert!(!dark(&mut app));
    assert_eq!(on_disk(&app), stored);
}

#[gpui_kit::test]
fn system_follows_the_desktop_and_the_other_themes_do_not(cx: &mut TestAppContext) {
    let mut app = Window_::with_tree(cx);
    let system = |app: &mut Window_, now| {
        app.v.update(|_, cx| system_changed(now, cx));
        dark(app)
    };
    restart(&mut app, WindowAppearance::VibrantDark);
    assert!(dark(&mut app));
    assert!(!system(&mut app, WindowAppearance::Light));
    assert!(system(&mut app, WindowAppearance::Dark));

    choose(&mut app, |c| c.theme = Theme::Light);
    assert!(!dark(&mut app));
    assert!(!system(&mut app, WindowAppearance::Light));
    assert!(!system(&mut app, WindowAppearance::Dark));
    choose(&mut app, |c| c.theme = Theme::System);
    assert!(dark(&mut app));
    choose(&mut app, |c| c.theme = Theme::Dark);
    assert!(system(&mut app, WindowAppearance::Light));
    choose(&mut app, |c| c.theme = Theme::System);
    assert!(!dark(&mut app));
}

#[gpui_kit::test]
fn a_new_window_keeps_the_theme_it_opened_with(cx: &mut TestAppContext) {
    let mut app = Window_::with_tree(cx);
    app.v.update(|_, cx| start(Kept::default(), WindowAppearance::Dark, cx));
    // Every window here reports light at first.
    let open = |app: &mut Window_| {
        app.v.cx.open_window(size(px(300.), px(300.)), |w, _| {
            follow(w);
            gpui_kit::Empty
        });
        app.v.run_until_parked();
        dark(app)
    };
    assert!(open(&mut app));
    // The desktop changed after the app started and before the window was there.
    app.v.update(|_, cx| cx.global_mut::<Settings>().reported = WindowAppearance::Dark);
    assert!(!open(&mut app));
}

#[gpui_kit::test]
fn settings_that_something_else_wrote_are_shown_and_kept(cx: &mut TestAppContext) {
    let mut app = Window_::with_tree(cx);
    choose(&mut app, |c| c.text = TextSize::Large);
    let theirs = br#"{"theme":"dark","columns":["key"]}"#;
    app.profile.replace(&app.profile.settings(), theirs).unwrap();
    let profile = app.profile.clone();
    app.v.update(|_, cx| reload(&profile, cx));
    assert!(dark(&mut app));
    assert_eq!(chosen(&mut app).text, TextSize::Medium);
    choose(&mut app, |c| c.palette = Palette::Ocean);
    assert_eq!(on_disk(&app), json!({"theme": "dark", "columns": ["key"], "palette": "ocean"}));
}

#[gpui_kit::test]
fn a_choice_that_was_not_saved_outlives_what_something_else_wrote(cx: &mut TestAppContext) {
    let mut app = Window_::with_tree(cx);
    let (path, profile) = (app.profile.settings(), app.profile.clone());
    choose(&mut app, |c| c.palette = Palette::Ocean);
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    choose(&mut app, |c| c.theme = Theme::Dark);
    choose(&mut app, |c| c.text = TextSize::Large);
    choose(&mut app, |c| c.text = TextSize::Medium);
    app.v.update(|_, cx| reload(&profile, cx));
    assert!(dark(&mut app), "it still can't be saved");
    assert_eq!(chosen(&mut app).palette, Palette::Default);
    fs::remove_dir(&path).unwrap();
    let theirs = br#"{"theme":"light","palette":"forest","reading":{"textSize":"small","spacing":"compact"}}"#;
    profile.replace(&path, theirs).unwrap();
    app.v.update(|_, cx| reload(&profile, cx));
    let expected = json!({"theme": "dark", "palette": "forest", "reading": {"textSize": "medium", "spacing": "compact"}});
    assert_eq!(on_disk(&app), expected);
    let now = chosen(&mut app);
    assert_eq!((now.theme, now.text, now.spacing), (Theme::Dark, TextSize::Medium, Spacing::Compact));
    // Once it is saved, what others write counts again.
    profile.replace(&path, theirs).unwrap();
    app.v.update(|_, cx| reload(&profile, cx));
    assert_eq!(chosen(&mut app).theme, Theme::Light);
}

#[gpui_kit::test]
fn every_control_has_a_name_a_role_and_a_state(cx: &mut TestAppContext) {
    let mut app = Window_::with_tree(cx);
    let screen = app.press(OPEN);
    screen.get("Dialog", "Settings");
    for name in ["Appearance", "Reading"] {
        screen.get("Heading", name);
    }
    for (group, label, role) in EVERYTHING {
        screen.get("Group", group);
        screen.get(role, label);
    }
    for name in ["Reset appearance", "Reset reading", "Done"] {
        screen.get("Button", name);
    }
    assert_eq!(checked(&screen), ["System", "Default", "Medium", "Comfortable"]);

    choose(&mut app, |c| {
        c.theme = Theme::Dark;
        c.text = TextSize::Large;
    });
    assert_eq!(checked(&app.screen()), ["Dark", "Default", "Large", "Comfortable"]);
}

#[gpui_kit::test]
fn settings_work_by_keyboard_alone(cx: &mut TestAppContext) {
    let mut app = Window_::with_tree(cx);
    app.small();
    app.press("home");
    let before = app.screen().focused().to_owned();
    let mut stops = vec![app.press(OPEN).focused().to_owned()];
    loop {
        let next = app.press("tab").focused().to_owned();
        if next == stops[0] {
            break;
        }
        stops.push(next);
        assert!(stops.len() < 20, "{stops:?}");
    }
    assert_eq!(
        stops,
        ["System", "Default", "Reset appearance", "Medium", "Comfortable", "Reset reading", "Done"]
    );

    // The arrow keys choose, and go round.
    assert_eq!(app.press("down").focused(), "Light");
    assert_eq!(chosen(&mut app).theme, Theme::Light);
    app.press("right");
    assert_eq!(chosen(&mut app).theme, Theme::Dark);
    app.press("tab up");
    assert_eq!(chosen(&mut app).palette, Palette::Forest);
    app.press("tab tab down");
    assert_eq!(chosen(&mut app).text, TextSize::Large);
    app.press("tab left");
    assert_eq!(chosen(&mut app).spacing, Spacing::Compact);

    // Each group goes back on its own.
    assert_eq!(app.press("tab").focused(), "Reset reading");
    // A second press doesn't open another one.
    assert_eq!(app.press(OPEN).focused(), "Reset reading");
    app.press("enter");
    let reset = Choices {
        theme: Theme::Dark,
        palette: Palette::Forest,
        ..Default::default()
    };
    assert_eq!(chosen(&mut app), reset);
    choose(&mut app, |c| c.text = TextSize::Small);
    assert_eq!(app.press("shift-tab shift-tab shift-tab").focused(), "Reset appearance");
    app.press("enter");
    let reset = Choices {
        text: TextSize::Small,
        ..Default::default()
    };
    assert_eq!(chosen(&mut app), reset);

    let after = app.press("escape");
    assert!(after.named("Dialog", "Settings").is_none());
    assert_eq!(after.focused(), before);
    assert_ne!(app.press("down").focused(), before);
}

#[gpui_kit::test]
fn settings_open_without_a_tree_and_from_the_button(cx: &mut TestAppContext) {
    let mut app = Window_::new(cx);
    app.screen().get("Button", "Settings");
    app.press(OPEN).get("Dialog", "Settings");
    assert_eq!(app.press("shift-tab").focused(), "Done");
    app.press("enter");
    assert!(app.screen().named("Dialog", "Settings").is_none());

    app.v.dispatch_action(OpenSettings);
    app.screen().get("Dialog", "Settings");
    app.press("escape");
    for width in [640., 1000.] {
        app.v.simulate_resize(gpui_kit::size(px(width), px(380.)));
        app.screen().get("Button", "Settings");
    }
}

#[gpui_kit::test]
fn questions_and_launches_are_not_hidden_by_settings(cx: &mut TestAppContext) {
    let mut app = Window_::with_tree(cx);
    app.desk(|desk, w, cx| desk.type_title("Half typed", w, cx));
    app.press(OPEN).get("Dialog", "Settings");
    assert!(!app.v.simulate_close());
    let asked = app.screen();
    assert!(asked.named("Dialog", "Settings").is_none());
    asked.get("Button", "Keep editing");
    app.press("escape");
    assert!(app.shown().contains("Half typed"));

    let mut app = Window_::with_tree(cx);
    app.press(OPEN).get("Dialog", "Settings");
    app.command(&crate::account_window::harness::issue("alpha", "TEAM-20", "TEAM-22"));
    assert!(app.screen().named("Dialog", "Settings").is_none());
}
