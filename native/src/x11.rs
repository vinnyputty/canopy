//! Finds out where a window is on X11, and puts a restored one back. Window managers choose the
//! place of a new window themselves and ignore a request to maximize one they do not show yet, so
//! both are asked for once the window is open.

use gpui_kit::{Bounds, Pixels, Point, Window, point, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::error::Error;
use x11rb::{
    connection::Connection,
    protocol::{
        randr::ConnectionExt as _,
        xproto::{AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask},
    },
};

const TOP_LEFT_OF_FRAME: u32 = 1;
const HAS_X_AND_Y: u32 = 0b11 << 8;
const FROM_APPLICATION: u32 = 1;
const ADD: u32 = 1;

type Answer<T> = Result<T, Box<dyn Error>>;

fn id(w: &Window) -> Option<u32> {
    match HasWindowHandle::window_handle(w).ok()?.as_raw() {
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

/// The top left corner of the frame the window manager draws around the window. `None` on Wayland.
pub fn corner(w: &Window) -> Option<Point<Pixels>> {
    let (x, y) = find(id(w)?).ok()?;
    let logical = |value: i32| px(value as f32 / w.scale_factor());
    Some(point(logical(x), logical(y)))
}

fn find(window: u32) -> Answer<(i32, i32)> {
    let (x11, screen) = x11rb::connect(None)?;
    let root = x11.setup().roots[screen].root;
    let inner = x11.translate_coordinates(window, root, 0, 0)?.reply()?;
    let extents = x11.intern_atom(false, b"_NET_FRAME_EXTENTS")?.reply()?.atom;
    let extents = x11
        .get_property(false, window, extents, AtomEnum::CARDINAL, 0, 4)?
        .reply()?;
    let extents: Vec<_> = extents.value32().into_iter().flatten().collect();
    let (left, top) = match extents[..] {
        [left, _, top, _] => (left as i32, top as i32),
        _ => (0, 0),
    };
    Ok((i32::from(inner.dst_x) - left, i32::from(inner.dst_y) - top))
}

/// Leaves the place to the window manager when no monitor shows all of `bounds`. Does nothing on
/// Wayland.
pub fn place(w: &Window, bounds: Bounds<Pixels>, maximized: bool) {
    if let Some(id) = id(w) {
        let _ = request(id, bounds.map(|value| value * w.scale_factor()), maximized);
    }
}

fn visible(bounds: Bounds<Pixels>, monitors: &[Bounds<Pixels>]) -> bool {
    monitors
        .iter()
        .any(|monitor| bounds.intersect(monitor) == bounds)
}

fn request(window: u32, bounds: Bounds<Pixels>, maximized: bool) -> Answer<()> {
    let (x11, screen) = x11rb::connect(None)?;
    let root = x11.setup().roots[screen].root;
    let send = |kind: &[u8], data: [u32; 5]| -> Answer<()> {
        let kind = x11.intern_atom(false, kind)?.reply()?.atom;
        x11.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
            ClientMessageEvent::new(32, window, kind, data),
        )?;
        Ok(())
    };
    let monitors = x11.randr_get_monitors(root, true)?.reply()?.monitors;
    let monitors: Vec<_> = monitors
        .iter()
        .map(|area| {
            Bounds::new(
                point(px(area.x.into()), px(area.y.into())),
                size(px(area.width.into()), px(area.height.into())),
            )
        })
        .collect();
    if visible(bounds, &monitors) {
        let pixels = |value: Pixels| f32::from(value).round() as i32 as u32;
        send(
            b"_NET_MOVERESIZE_WINDOW",
            [
                TOP_LEFT_OF_FRAME | HAS_X_AND_Y | FROM_APPLICATION << 12,
                pixels(bounds.origin.x),
                pixels(bounds.origin.y),
                0,
                0,
            ],
        )?;
    }
    if maximized {
        let vertical = x11.intern_atom(false, b"_NET_WM_STATE_MAXIMIZED_VERT")?;
        let horizontal = x11.intern_atom(false, b"_NET_WM_STATE_MAXIMIZED_HORZ")?;
        send(
            b"_NET_WM_STATE",
            [
                ADD,
                vertical.reply()?.atom,
                horizontal.reply()?.atom,
                FROM_APPLICATION,
                0,
            ],
        )?;
    }
    x11.get_input_focus()?.reply()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Bounds, point, px, size, visible};

    #[test]
    fn only_a_place_one_monitor_shows_whole_is_asked_for() {
        let area =
            |x, y, width, height| Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
        let monitors = [area(0., 0., 1920., 1080.), area(1920., 500., 1280., 720.)];
        for (saved, expected) in [
            (area(10., 20., 800., 600.), true),
            (area(1920., 500., 1280., 720.), true),
            (area(1800., 600., 800., 400.), false),
            (area(2000., 0., 800., 400.), false),
            (area(5000., 100., 800., 600.), false),
        ] {
            assert_eq!(visible(saved, &monitors), expected, "{saved:?}");
        }
        assert!(!visible(area(10., 20., 800., 600.), &[]));
    }
}
