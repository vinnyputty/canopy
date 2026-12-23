//! What people chose about the look of the app, and where it is kept.

mod screen;

use crate::look::Look;
use gpui_kit::{App, Global, SharedString, Window, WindowAppearance};
pub(crate) use screen::{KEYS, above, button, hold, offer};
#[cfg(feature = "pilot")]
pub(crate) use screen::{OpenSettings, close};
use serde_json::{Map, Value};

/// A choice with its names. The stored names are the ones Electron saves.
pub(crate) trait Choice: Copy + PartialEq + 'static {
    /// Each value, how it is stored, and what people read.
    const ALL: &'static [(Self, &'static str, &'static str)];

    fn stored(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(choice, ..)| *choice == self)
            .map_or("", |(_, stored, _)| stored)
    }

    fn read(value: Option<&Value>) -> Option<Self> {
        let value = value?.as_str()?;
        Self::ALL
            .iter()
            .find(|(_, stored, _)| *stored == value)
            .map(|(choice, ..)| *choice)
    }
}

macro_rules! choice {
    ($name:ident = $default:ident { $($value:ident: $stored:literal $label:literal),* }) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum $name {
            $($value),*
        }
        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }
        impl Choice for $name {
            const ALL: &'static [(Self, &'static str, &'static str)] =
                &[$((Self::$value, $stored, $label)),*];
        }
    };
}

choice!(Theme = System { System: "system" "System", Light: "light" "Light", Dark: "dark" "Dark" });
choice!(Palette = Default { Default: "default" "Default", Ocean: "ocean" "Ocean", Forest: "forest" "Forest" });
choice!(TextSize = Medium { Small: "small" "Small", Medium: "medium" "Medium", Large: "large" "Large" });
choice!(Spacing = Comfortable { Compact: "compact" "Compact", Comfortable: "comfortable" "Comfortable" });

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Choices {
    pub theme: Theme,
    pub palette: Palette,
    pub text: TextSize,
    pub spacing: Spacing,
}

const THEME: &str = "theme";
const PALETTE: &str = "palette";
const READING: &str = "reading";
const TEXT: &str = "textSize";
const SPACING: &str = "spacing";

impl Choices {
    /// A value that is missing or unknown gets its default. The others keep theirs.
    fn read(stored: &Map<String, Value>) -> Self {
        let reading = stored.get(READING);
        let reading = |name| reading.and_then(|reading| reading.get(name));
        Self {
            theme: Choice::read(stored.get(THEME)).unwrap_or_default(),
            palette: Choice::read(stored.get(PALETTE)).unwrap_or_default(),
            text: Choice::read(reading(TEXT)).unwrap_or_default(),
            spacing: Choice::read(reading(SPACING)).unwrap_or_default(),
        }
    }

    /// Writes the values that differ from `before`. Whatever else a newer version stored stays.
    fn write(self, before: Self, stored: &mut Map<String, Value>) {
        if self.theme != before.theme {
            stored.insert(THEME.into(), self.theme.stored().into());
        }
        if self.palette != before.palette {
            stored.insert(PALETTE.into(), self.palette.stored().into());
        }
        let reading = [
            (TEXT, self.text != before.text, self.text.stored()),
            (SPACING, self.spacing != before.spacing, self.spacing.stored()),
        ];
        for (name, _, value) in reading.into_iter().filter(|(_, changed, _)| *changed) {
            let reading = stored.entry(READING).or_insert_with(|| Map::new().into());
            if !reading.is_object() {
                *reading = Map::new().into();
            }
            reading[name] = value.into();
        }
    }
}

/// Whether the choices were saved.
type Save = Box<dyn Fn(&[u8]) -> bool>;

/// Where choices are kept, and what is there now.
#[derive(Default)]
pub(crate) struct Kept {
    pub(crate) stored: Option<Vec<u8>>,
    /// `None` keeps choices only until the app closes.
    pub(crate) save: Option<Save>,
}

#[cfg(feature = "pilot")]
impl Kept {
    /// The settings of a profile, in a file of their own that versions without settings ignore.
    pub(crate) fn load(profile: &crate::profile::Profile) -> Self {
        let kept = Self::read(profile);
        let profile = profile.clone();
        Self {
            save: Some(Box::new(move |bytes| {
                profile.replace(&profile.settings(), bytes).is_ok()
            })),
            ..kept
        }
    }

    /// The settings of a profile, for a window that must not write there.
    pub(crate) fn read(profile: &crate::profile::Profile) -> Self {
        Self {
            stored: std::fs::read(profile.settings()).ok(),
            save: None,
        }
    }
}

pub(crate) struct Settings {
    pub(crate) choices: Choices,
    stored: Map<String, Value>,
    save: Option<Save>,
    /// The last choice could not be saved.
    pub(crate) unsaved: bool,
    system_dark: bool,
    /// What GPUI last said about the desktop. On Linux it can be behind `system_dark`.
    reported: WindowAppearance,
}

impl Global for Settings {}

impl Settings {
    pub(crate) fn lasting(&self) -> bool {
        self.save.is_some()
    }
}

pub(crate) fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Draws everything as the stored choices say. Settings that can't be read are the defaults.
pub(crate) fn start(kept: Kept, system: WindowAppearance, cx: &mut App) {
    show(kept, is_dark(system), cx.window_appearance(), cx);
}

/// Draws everything again after something else wrote the settings of `profile`.
#[cfg(feature = "pilot")]
pub(crate) fn reload(profile: &crate::profile::Profile, cx: &mut App) {
    let now = cx.global::<Settings>();
    show(Kept::load(profile), now.system_dark, now.reported, cx);
}

fn show(kept: Kept, system_dark: bool, reported: WindowAppearance, cx: &mut App) {
    let stored = kept
        .stored
        .and_then(|bytes| serde_json::from_slice::<Map<String, Value>>(&bytes).ok())
        .unwrap_or_default();
    cx.set_global(Settings {
        choices: Choices::read(&stored),
        stored,
        save: kept.save,
        unsaved: false,
        system_dark,
        reported,
    });
    apply(cx);
}

/// Follows the desktop's own light or dark setting while `w` is open.
pub(crate) fn follow(w: &mut Window) {
    w.observe_window_appearance(|w, cx| {
        // A new window reports a change right away, on Linux before it knows the desktop's setting.
        let now = w.appearance();
        if std::mem::replace(&mut cx.global_mut::<Settings>().reported, now) != now {
            system_changed(now, cx)
        }
    })
    .detach();
}

fn system_changed(appearance: WindowAppearance, cx: &mut App) {
    let dark = is_dark(appearance);
    let settings = cx.global_mut::<Settings>();
    let changed = std::mem::replace(&mut settings.system_dark, dark) != dark;
    if changed && settings.choices.theme == Theme::System {
        apply(cx);
    }
}

/// Shows and saves a change.
pub(crate) fn change(cx: &mut App, change: impl FnOnce(&mut Choices)) {
    let settings = cx.global_mut::<Settings>();
    let before = settings.choices;
    change(&mut settings.choices);
    if settings.choices == before && !settings.unsaved {
        return;
    }
    settings.choices.write(before, &mut settings.stored);
    if let Some(save) = &settings.save {
        let bytes = serde_json::to_vec(&settings.stored);
        settings.unsaved = !bytes.is_ok_and(|bytes| save(&bytes));
    }
    apply(cx);
}

fn apply(cx: &mut App) {
    let settings = cx.global::<Settings>();
    let (choices, mut dark) = (settings.choices, settings.system_dark);
    let native = match choices.theme {
        Theme::System => None,
        Theme::Light => Some(WindowAppearance::Light),
        Theme::Dark => Some(WindowAppearance::Dark),
    };
    // On macOS this colors the title bar, and hides the system's setting while a theme is set.
    cx.set_window_appearance(native);
    match native {
        Some(appearance) => dark = is_dark(appearance),
        None if cfg!(all(target_os = "macos", not(test))) => {
            dark = is_dark(cx.window_appearance());
            cx.global_mut::<Settings>().system_dark = dark;
        }
        None => {}
    }
    Look::new(choices, dark).apply(cx);
}

/// A line under the settings about how long they last, if that isn't for good.
fn lasting(settings: &Settings) -> Option<(SharedString, bool)> {
    if settings.unsaved {
        Some((
            "Canopy couldn't save this change. It lasts until you quit.".into(),
            true,
        ))
    } else if !settings.lasting() {
        Some(("Changes here last until you close this window.".into(), false))
    } else {
        None
    }
}

#[cfg(all(test, feature = "pilot"))]
#[path = "settings_tests.rs"]
mod tests;
