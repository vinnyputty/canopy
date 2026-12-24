//! Who has the keyboard while Settings or the list of commands lies over the window.

use gpui_kit::{App, FocusHandle, Global, Window, component::WindowExt as _};

struct Over {
    /// Settings or the list as a whole.
    layer: FocusHandle,
    /// What has the focus in it.
    inside: FocusHandle,
    /// What gets it afterwards.
    back: Option<FocusHandle>,
}

impl Global for Over {}

pub(crate) fn is_open(cx: &App) -> bool {
    cx.has_global::<Over>()
}

/// Opens a sheet or dialog with `show` and gives `inside` the focus.
pub(crate) fn open(
    inside: FocusHandle,
    show: impl FnOnce(&mut Window, &mut App),
    w: &mut Window,
    cx: &mut App,
) {
    let back = w.focused(cx);
    show(w, cx);
    // The kit gives a new sheet or dialog the focus.
    let layer = w.focused(cx).unwrap_or_else(|| inside.clone());
    inside.focus(w, cx);
    cx.set_global(Over {
        layer,
        inside,
        back,
    });
}

/// Closes it with `hide`. The focus goes back at once, so that the caller can still move it.
pub(crate) fn close(hide: impl FnOnce(&mut Window, &mut App), w: &mut Window, cx: &mut App) {
    keep(w, cx);
    hide(w, cx);
    if let Some(back) = cx.global_mut::<Over>().back.take() {
        back.focus(w, cx);
    }
}

/// Keeps the focus in what lies over the window. The view under it calls this before it draws, so
/// that work which finishes there can ask for the focus as if nothing lay over it. The last to ask
/// gets it afterwards, or `home` if that is gone by then.
pub(crate) fn hold(home: &FocusHandle, w: &mut Window, cx: &mut App) {
    if !is_open(cx) {
        return;
    }
    if w.has_active_sheet(cx) || w.has_active_dialog(cx) {
        return keep(w, cx);
    }
    if let Some(back) = cx.remove_global::<Over>().back {
        back.focus(w, cx);
    }
    let home = home.clone();
    w.defer(cx, move |w, cx| {
        if !w.focused(cx).is_some_and(|now| now.is_rendered(w)) {
            home.focus(w, cx);
        }
    });
}

fn keep(w: &mut Window, cx: &mut App) {
    let over = cx.global::<Over>();
    let now = w.focused(cx);
    let held = now.as_ref().is_some_and(|now| {
        [&over.layer, &over.inside].contains(&now) || over.layer.contains(now, w)
    });
    if held {
        cx.global_mut::<Over>().inside = now.unwrap();
        return;
    }
    let inside = over.inside.clone();
    if now.is_some() {
        cx.global_mut::<Over>().back = now;
    }
    inside.focus(w, cx);
}
