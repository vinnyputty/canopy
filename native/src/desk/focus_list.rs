use gpui_kit::{
    AnyElement, App, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Pixels, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Window,
    base::FocusTrapElement as _,
    div, px,
};

/// A scrolling column of controls. Tab and the arrow keys stay inside it, and the focused control
/// stays in view.
pub(crate) struct FocusList {
    pub(crate) focus: FocusHandle,
    items: Vec<FocusHandle>,
    shown: Option<usize>,
    room: (Pixels, Pixels),
    scroll: ScrollHandle,
    opening: bool,
    drawn: bool,
}

/// Moves the focus to the next control in `inside`, going round at the end.
fn step(
    inside: &FocusHandle,
    advance: fn(&mut Window, &mut App),
    w: &mut Window,
    cx: &mut App,
) {
    let start = w.focused(cx);
    let mut passed = vec![];
    advance(w, cx);
    while !inside.contains_focused(w, cx) {
        // The order of controls can repeat before it comes round to this list.
        let focused = w.focused(cx);
        if passed.contains(&focused) {
            if let Some(start) = start {
                start.focus(w, cx)
            }
            return;
        }
        passed.push(focused);
        advance(w, cx);
    }
}

impl FocusList {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle(),
            items: vec![],
            shown: None,
            room: Default::default(),
            scroll: ScrollHandle::new(),
            opening: false,
            drawn: false,
        }
    }
    /// Starts at the top again the next time it is drawn, with the focus on its first control.
    pub(crate) fn rewind(&mut self) {
        self.opening = true;
        self.drawn = false;
        self.shown = None;
        self.scroll = ScrollHandle::new();
    }
    /// `first` stays above the part that scrolls.
    pub(crate) fn draw(
        &mut self,
        id: &'static str,
        first: Option<AnyElement>,
        items: Vec<AnyElement>,
        height: Pixels,
        w: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        // The menu around the list focuses the list. Controls can be reached once they are drawn.
        if self.opening && self.focus.is_focused(w) {
            self.opening = !self.drawn;
            let (focus, drawn) = (self.focus.clone(), self.drawn);
            w.defer(cx, move |w, cx| match drawn {
                true if focus.is_focused(w) => w.focus_next(cx),
                true => {}
                false => w.refresh(),
            });
        }
        self.drawn = true;
        while self.items.len() < items.len() {
            self.items.push(cx.focus_handle());
        }
        let focused = self.items[..items.len()]
            .iter()
            .position(|item| item.contains_focused(w, cx));
        let room = (height, w.rem_size());
        if focused.is_some() && (focused != self.shown || room != self.room) {
            self.scroll.scroll_to_item(focused.unwrap_or_default());
        }
        self.shown = focused;
        self.room = room;
        let items = items
            .into_iter()
            .zip(&self.items)
            .map(|(item, focus)| div().flex_none().track_focus(focus).child(item));
        let list = div()
            .id("items")
            .flex()
            .flex_col()
            .gap(px(5.))
            .py(px(3.))
            .px(px(3.))
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(items);
        let inside = self.focus.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .max_h(height)
            .on_key_down(move |e: &KeyDownEvent, w, cx| match e.keystroke.key.as_str() {
                "down" => step(&inside, Window::focus_next, w, cx),
                "up" => step(&inside, Window::focus_prev, w, cx),
                _ => {}
            })
            .children(first)
            .child(list)
            .focus_trap(id, &self.focus)
    }
    /// Where the part that scrolls is, where its focused item is, and how far it can scroll.
    #[cfg(test)]
    pub(crate) fn measure(
        &self,
    ) -> (gpui_kit::Bounds<Pixels>, Option<gpui_kit::Bounds<Pixels>>, Pixels) {
        let item = self.shown.and_then(|ix| self.scroll.bounds_for_item(ix));
        (
            self.scroll.bounds(),
            item.map(|item| item + self.scroll.offset()),
            self.scroll.max_offset().y,
        )
    }
}
