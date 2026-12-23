//! The colors and sizes everything is drawn with.

use crate::settings::{Choices, Palette, Spacing, TextSize};
use gpui_kit::{
    App, Global, Rems, SharedString,
    component::{Theme, ThemeConfig, ThemeMode},
    px, rems,
};
use std::rc::Rc;

/// `size` at medium text, larger or smaller with the text size people chose.
pub fn u(size: f32) -> Rems {
    rems(size / 16.)
}

/// Colors are `0xRRGGBB`. Text and icons in any of them stay readable on `bg`, `panel`, `raised`,
/// `hover` and `selected`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub dark: bool,
    pub text: TextSize,
    pub spacing: Spacing,
    pub bg: u32,
    pub panel: u32,
    /// Behind menus.
    pub raised: u32,
    pub hover: u32,
    pub selected: u32,
    /// Between areas. It marks no control.
    pub edge: u32,
    /// Around controls, and the lines of the graph.
    pub outline: u32,
    pub ink: u32,
    pub soft: u32,
    pub accent: u32,
    /// Behind the main button, with `on_fill` for its text.
    pub fill: u32,
    pub on_fill: u32,
    pub warning: u32,
    pub link: u32,
    pub blocked: u32,
    pub active: u32,
    pub done: u32,
}

/// Four parts of `a` and one of `b`.
fn mix(a: u32, b: u32) -> u32 {
    let part = |shift: u32| ((a >> shift & 0xff) * 4 + (b >> shift & 0xff)) / 5 << shift;
    part(16) | part(8) | part(0)
}

impl Global for Look {}

impl Default for Look {
    fn default() -> Self {
        Self::new(Choices::default(), false)
    }
}

impl Look {
    pub fn new(choices: Choices, dark: bool) -> Self {
        let [bg, panel, raised, hover, selected, edge, ink, soft, fill, accent, on_fill, warning] =
            match (choices.palette, dark) {
                (Palette::Default, false) => [
                    0xf8f9fb, 0xf1f3f6, 0xffffff, 0xe8ebf0, 0xdfe9f9, 0xd9dde4, 0x1e2430,
                    0x576171, 0x2d6db5, 0x245b99, 0xffffff, 0x865c13,
                ],
                (Palette::Default, true) => [
                    0x17191d, 0x202328, 0x282b31, 0x2b2f36, 0x263c55, 0x353941, 0xe4e7eb,
                    0xa1a8b3, 0x67a0df, 0x79afe8, 0x17191d, 0xe8bd76,
                ],
                (Palette::Ocean, false) => [
                    0xf2f8f9, 0xe5f0f2, 0xffffff, 0xd5e8ec, 0xcce9ee, 0xbfd4d9, 0x17303b,
                    0x49616c, 0x096b83, 0x07566b, 0xffffff, 0x865809,
                ],
                (Palette::Ocean, true) => [
                    0x10252e, 0x19323d, 0x23404b, 0x2b4a56, 0x214d60, 0x3b5965, 0xe6f3f5,
                    0xaac3cb, 0x8cdaed, 0xade9f5, 0x10252e, 0xecc078,
                ],
                (Palette::Forest, false) => [
                    0xf6f8f2, 0xedf1e6, 0xffffff, 0xe1e9d7, 0xdeebd5, 0xccd7c3, 0x263329,
                    0x58695a, 0x3d7133, 0x315d29, 0xffffff, 0x80560c,
                ],
                (Palette::Forest, true) => [
                    0x1b261f, 0x27342a, 0x324137, 0x3b4c3f, 0x34513a, 0x4a5d4d, 0xedf4e9,
                    0xbdceba, 0xb0e19d, 0xcdf0c0, 0x1b261f, 0xeac17b,
                ],
            };
        let [link, blocked, active, done] = if dark {
            [0xc4affb, 0xffac79, 0x7cc7fd, 0x75d1a7]
        } else {
            [0x6b45a0, 0x9b4a12, 0x1f5fa6, 0x2c6a43]
        };
        Self {
            dark,
            text: choices.text,
            spacing: choices.spacing,
            bg,
            panel,
            raised,
            hover,
            selected,
            edge,
            outline: mix(soft, raised),
            ink,
            soft,
            accent,
            fill,
            on_fill,
            warning,
            link,
            blocked,
            active,
            done,
        }
    }

    pub fn status(&self, status: &str) -> u32 {
        match status {
            "Blocked" => self.blocked,
            "Active" => self.active,
            "Closed" | "Done" => self.done,
            _ => self.soft,
        }
    }

    /// How much larger than medium everything is. The smallest text is 11 pixels.
    pub fn scale(&self) -> f32 {
        match self.text {
            TextSize::Small => 11. / 12.,
            TextSize::Medium => 1.,
            TextSize::Large => 15. / 13.,
        }
    }

    /// The size of an issue's title in a list, for `u`. The result is 11, 13 or 15 pixels.
    pub fn title(&self) -> f32 {
        match self.text {
            TextSize::Small => 12.,
            _ => 13.,
        }
    }

    /// How tall a row of a tree is, in pixels at any text size.
    pub fn row(&self) -> f32 {
        match self.spacing {
            Spacing::Compact => 30.,
            Spacing::Comfortable => 40.,
        }
    }

    /// The space between things in a list, before scaling.
    #[cfg(feature = "pilot")]
    pub fn gap(&self) -> f32 {
        match self.spacing {
            Spacing::Compact => 4.,
            Spacing::Comfortable => 8.,
        }
    }

    fn config(&self) -> ThemeConfig {
        let hex = |color: u32| Some(SharedString::from(format!("#{color:06x}")));
        let mut config = ThemeConfig::default();
        config.name = "Canopy".into();
        config.mode = if self.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        config.font_size = Some(16. * self.scale());
        let colors = &mut config.colors;
        colors.background = hex(self.bg);
        colors.foreground = hex(self.ink);
        colors.border = hex(self.edge);
        colors.input = hex(self.outline);
        colors.ring = hex(self.accent);
        colors.muted = hex(self.panel);
        colors.muted_foreground = hex(self.soft);
        colors.primary = hex(self.fill);
        colors.primary_hover = hex(self.accent);
        colors.primary_active = hex(self.accent);
        colors.primary_foreground = hex(self.on_fill);
        colors.secondary = hex(self.panel);
        colors.secondary_hover = hex(self.hover);
        colors.secondary_active = hex(self.selected);
        colors.secondary_foreground = hex(self.ink);
        colors.accent = hex(self.hover);
        colors.accent_foreground = hex(self.ink);
        colors.popover = hex(self.raised);
        colors.popover_foreground = hex(self.ink);
        colors.selection = hex(self.selected);
        colors.caret = hex(self.ink);
        colors.scrollbar_thumb = hex(self.outline);
        colors.scrollbar_thumb_hover = hex(self.outline);
        // Settings opens over a tree that shows each change.
        colors.overlay = Some("#00000000".into());
        config
    }

    pub fn apply(self, cx: &mut App) {
        cx.set_global(self);
        let config = Rc::new(self.config());
        Theme::update(cx, |theme| {
            theme.apply_config(&config);
            // The wider ring is half transparent, and a scrolling area cuts it off.
            theme.focus_ring = false;
            theme.sheet.margin_top = px(0.);
        });
        cx.refresh_windows();
    }
}

pub fn look(cx: &App) -> Look {
    cx.try_global::<Look>().copied().unwrap_or_default()
}
