//! What a window really painted, for tests: every letter, icon and box, with real text.

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, DevicePixels, HeadlessAppContext, Hsla, Pixels,
    PlatformAtlas, PlatformHeadlessRenderer, PlatformTextSystem, ScaledPixels, Scene, Size, TestAppContext,
    TestDispatcher, assets, platform, px, size,
};
use std::{cell::RefCell, sync::Arc};

#[derive(Clone, Copy, Debug)]
pub struct Box {
    pub order: u32,
    pub bounds: Bounds<Pixels>,
    pub fill: Hsla,
    pub line: Option<Hsla>,
}

/// A letter or an icon. `whole` is where it belongs, `seen` is the part inside its scrolling area.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub order: u32,
    pub whole: Bounds<Pixels>,
    pub seen: Bounds<Pixels>,
    /// The area that scrolls or cuts it.
    pub area: Bounds<Pixels>,
    pub color: Hsla,
}

#[derive(Clone, Default)]
pub struct Frame {
    pub boxes: Vec<Box>,
    pub marks: Vec<Mark>,
}

thread_local! {
    static LAST: RefCell<Frame> = RefCell::default();
}

const SCALE: f32 = 2.;

fn pixels(bounds: Bounds<ScaledPixels>) -> Bounds<Pixels> {
    bounds.map(|value| px(value.0 / SCALE))
}

impl Frame {
    fn of(scene: &Scene) -> Self {
        let boxes = scene.quads.iter().map(|quad| {
            let solid = serde_json::to_value(quad.background).unwrap()["solid"].clone();
            let widths = quad.border_widths;
            // A line on some sides only divides areas. So does the edge of a menu or a card.
            let lined = [widths.top, widths.right, widths.bottom, widths.left]
                .iter()
                .all(|width| width.0 > 0.)
                && quad.bounds.size.height.0 < 100. * SCALE;
            Box {
                order: quad.order,
                bounds: pixels(quad.bounds.intersect(&quad.content_mask.bounds)),
                fill: serde_json::from_value(solid).unwrap(),
                line: (lined && quad.border_color.a > 0.).then_some(quad.border_color),
            }
        });
        let gray = scene
            .monochrome_sprites
            .iter()
            .map(|s| (s.order, s.bounds, s.content_mask.bounds, s.color));
        let sharp = scene
            .subpixel_sprites
            .iter()
            .map(|s| (s.order, s.bounds, s.content_mask.bounds, s.color));
        let marks = gray.chain(sharp).map(|(order, bounds, mask, color)| Mark {
            order,
            whole: pixels(bounds),
            seen: pixels(bounds.intersect(&mask)),
            area: pixels(mask),
            color,
        });
        Self {
            boxes: boxes.collect(),
            marks: marks.collect(),
        }
    }

    /// The marks someone can see at least part of.
    pub fn visible(&self) -> impl Iterator<Item = &Mark> {
        self.marks.iter().filter(|mark| {
            let at = mark.seen.center();
            mark.seen.size.width > px(0.)
                && mark.seen.size.height > px(0.)
                && !self.boxes.iter().any(|b| {
                    b.order > mark.order && b.fill.a > 0.99 && b.bounds.contains(&at)
                })
        })
    }

    /// The color at `at` under everything of `order` and up.
    pub fn under(&self, at: gpui_kit::Point<Pixels>, order: u32) -> [f32; 3] {
        let mut below: Vec<_> = self
            .boxes
            .iter()
            .filter(|b| b.order <= order && b.fill.a > 0. && b.bounds.contains(&at))
            .collect();
        below.sort_by_key(|b| b.order);
        below.iter().fold([0.; 3], |color, b| over(b.fill, color))
    }
}

pub fn over(top: Hsla, below: [f32; 3]) -> [f32; 3] {
    let top = top.to_rgb();
    let mix = |a: f32, b: f32| a * top.a + b * (1. - top.a);
    [mix(top.r, below[0]), mix(top.g, below[1]), mix(top.b, below[2])]
}

/// The WCAG contrast ratio.
pub fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let light = |color: [f32; 3]| {
        let part = color.map(|c| match c {
            c if c <= 0.04045 => c / 12.92,
            c => ((c + 0.055) / 1.055).powf(2.4),
        });
        0.2126 * part[0] + 0.7152 * part[1] + 0.0722 * part[2]
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

struct Recorder(std::boxed::Box<dyn PlatformHeadlessRenderer>);

impl PlatformHeadlessRenderer for Recorder {
    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        size: Size<DevicePixels>,
    ) -> gpui_kit::Result<image::RgbaImage> {
        LAST.set(Frame::of(scene));
        self.0.render_scene_to_image(scene, size)
    }
    fn render_scene(&mut self, scene: &Scene, size: Size<DevicePixels>) -> gpui_kit::Result<()> {
        self.0.render_scene(scene, size)
    }
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.0.sprite_atlas()
    }
}

fn text() -> Arc<dyn PlatformTextSystem> {
    // The whole platform can only be made on the main thread, which tests don't run on.
    #[cfg(target_os = "macos")]
    return Arc::new(gpui_apple::AppleTextSystem::new());
    #[cfg(not(target_os = "macos"))]
    platform::current_platform(true).text_system()
}

/// Runs `test` in an app that shapes real text and can draw its windows.
pub fn run(test: impl FnOnce(&mut TestAppContext)) {
    let headless = HeadlessAppContext::with_platform(
        text(),
        Arc::new(assets::Assets),
        || {
            let real = platform::current_headless_renderer()?;
            Ok(real.map(|real| std::boxed::Box::new(Recorder(real)) as _))
        },
    );
    let mut cx = TestAppContext::build(TestDispatcher::new(0), None);
    cx.quit();
    cx.app = headless.app.clone();
    cx.background_executor = headless.background_executor.clone();
    cx.foreground_executor = headless.foreground_executor.clone();
    test(&mut cx);
}

/// Draws `window` with everything where it ends up after moving, and says what is in it. With `picture`, also saves it there.
pub fn frame(window: AnyWindowHandle, cx: &mut TestAppContext, picture: Option<&str>) -> Frame {
    let image = cx
        .update_window(window, |_, w, cx| {
            cx.set_reduce_motion(true);
            w.refresh();
            w.draw(cx).clear(cx);
            w.render_to_image()
        })
        .unwrap()
        .unwrap();
    if let Some(picture) = picture {
        image.save(picture).unwrap();
    }
    LAST.take()
}

pub const SMALLEST: Size<Pixels> = size(px(640.), px(380.));
pub const USUAL: Size<Pixels> = size(px(1000.), px(650.));
