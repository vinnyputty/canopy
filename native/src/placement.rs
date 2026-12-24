//! Remembers where the window was.

use crate::profile::Profile;
use gpui_kit::{App, Bounds, Pixels, Size, Window, WindowBounds, WindowOptions, point, px, size};
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Place {
    display: Option<String>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    maximized: bool,
    /// How much taller than its content the window was.
    #[serde(default)]
    title_bar: f32,
}

impl Place {
    fn bounds(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.x), px(self.y)),
            size(px(self.width), px(self.height)),
        )
    }
}

#[derive(Clone)]
pub struct Placement {
    profile: Profile,
    saved: Option<Place>,
    /// Where the window opened, for one that is maximized before its place is first saved.
    opened: Option<Bounds<Pixels>>,
    /// macOS measures a window with its title bar and opens one by the size of its content.
    title_bar: Pixels,
}

/// Moves and shrinks the window until all of it is inside `area`, with a title bar above `bounds`.
fn fit(
    bounds: Bounds<Pixels>,
    title_bar: Pixels,
    mut area: Bounds<Pixels>,
    least: Size<Pixels>,
) -> Bounds<Pixels> {
    area.size.height = (area.size.height - title_bar).max(px(0.));
    let size = bounds.size.max(&least).min(&area.size);
    let last = area.bottom_right() - point(size.width, size.height);
    Bounds::new(bounds.origin.max(&area.origin).min(&last), size)
}

impl Placement {
    /// A file that is missing or damaged is the same as no file.
    pub fn load(profile: &Profile) -> Self {
        let saved = fs::read(profile.window())
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Place>(&bytes).ok())
            .filter(|place| {
                [place.x, place.y, place.width, place.height, place.title_bar]
                    .iter()
                    .all(|value| value.is_finite())
                    && place.width > 0.
                    && place.height > 0.
                    && place.title_bar >= 0.
            });
        Self {
            profile: profile.clone(),
            saved,
            opened: None,
            title_bar: px(0.),
        }
    }

    pub fn apply(&self, options: &mut WindowOptions, cx: &App) {
        let Some(place) = &self.saved else { return };
        let known = cx.displays().into_iter().find(|display| {
            place.display.is_some() && display.uuid().ok().map(|id| id.to_string()) == place.display
        });
        let Some(display) = known.or_else(|| cx.primary_display()) else {
            return;
        };
        let least = options.window_min_size.unwrap_or_default();
        let bounds = fit(place.bounds(), px(place.title_bar), display.visible_bounds(), least);
        options.display_id = Some(display.id());
        options.window_min_size = Some(least.min(&bounds.size));
        options.window_bounds = Some(if place.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        });
    }

    /// Notes where a new window is, before anyone can maximize it.
    pub fn opened(&mut self, w: &Window) {
        if cfg!(target_os = "macos") {
            let outer = w.inner_window_bounds().get_bounds().size.height;
            self.title_bar = (outer - w.viewport_size().height).max(px(0.));
        }
        if let WindowBounds::Windowed(bounds) = w.inner_window_bounds()
            && !w.is_maximized()
        {
            self.opened = Some(self.content(bounds));
        }
    }

    fn content(&self, mut bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        bounds.size.height -= self.title_bar;
        bounds
    }

    /// Asks for what a new window could not be given yet.
    #[cfg(target_os = "linux")]
    pub fn settle(&self, w: &Window) {
        if let Some(place) = &self.saved {
            crate::x11::place(w, place.bounds(), place.maximized);
        }
    }

    /// The size the window has or returns to, and whether that is the maximized one.
    fn state(&self, bounds: WindowBounds, maximized: bool) -> (Bounds<Pixels>, bool) {
        match bounds {
            WindowBounds::Windowed(bounds) => (bounds, maximized),
            WindowBounds::Maximized(bounds) => (bounds, true),
            // Nothing says whether these are the bounds of a maximized window.
            WindowBounds::Fullscreen(bounds) => {
                (bounds, self.saved.as_ref().is_some_and(|place| place.maximized))
            }
        }
    }

    /// Saves where the window is now. A maximized window keeps the size it would return to. If the
    /// file cannot be written, the window opens where it last could.
    pub fn save(&mut self, w: &Window, cx: &App) {
        let display = w.display(cx);
        let (bounds, maximized) = self.state(w.inner_window_bounds(), w.is_maximized());
        #[cfg(target_os = "linux")]
        let bounds = Bounds::new(crate::x11::corner(w).unwrap_or(bounds.origin), bounds.size);
        self.record(
            display.and_then(|display| Some(display.uuid().ok()?.to_string())),
            bounds,
            maximized,
        );
    }

    fn record(&mut self, display: Option<String>, bounds: Bounds<Pixels>, maximized: bool) {
        let bounds = if maximized {
            match self.saved.as_ref().map(Place::bounds).or(self.opened) {
                Some(bounds) => bounds,
                None => return,
            }
        } else {
            self.content(bounds)
        };
        let place = Place {
            display,
            x: bounds.origin.x.into(),
            y: bounds.origin.y.into(),
            width: bounds.size.width.into(),
            height: bounds.size.height.into(),
            maximized,
            title_bar: self.title_bar.into(),
        };
        if self.saved.as_ref() == Some(&place) {
            return;
        }
        if let Ok(bytes) = serde_json::to_vec(&place)
            && self.profile.replace(&self.profile.window(), &bytes).is_ok()
        {
            self.saved = Some(place);
        }
    }
}

#[cfg(test)]
#[path = "placement_tests.rs"]
mod tests;
