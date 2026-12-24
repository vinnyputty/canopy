//! The Settings screen.

use super::{
    Choice, Choices, Palette, Settings, Spacing, TextSize, Theme, change, lasting,
};
use crate::{
    commands::{Command, Group, Plan},
    desk::focus_list::FocusList,
    look::{look, u},
    over,
    palette::{self, Entry},
};
use gpui_kit::component::{
    Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    popover::Popover,
    radio::{Radio, RadioGroup},
    sheet::Sheet,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use std::rc::Rc;

actions!(canopy, [OpenSettings]);

/// Below this width the screen covers the whole window.
const BESIDE: Pixels = px(800.);

/// Opens Settings from the keyboard in whichever window is in front.
pub(crate) fn offer(cx: &mut App) {
    Command::Settings.bind(OpenSettings, cx);
    cx.on_action(|_: &OpenSettings, cx| {
        // The window that sent the key is busy until it has handled it.
        cx.defer(|cx| {
            let window = cx.active_window().or_else(|| cx.windows().pop());
            if let Some(window) = window {
                let _ = window.update(cx, |_, w, cx| open(w, cx));
            }
        })
    });
}

/// Puts an open menu away while Settings or the list of commands lies over the window. The menu keeps
/// its focus and place, and comes back afterwards.
pub(crate) fn above(menu: Popover, cx: &App) -> Popover {
    if !over::is_open(cx) {
        return menu;
    }
    // Menus are drawn over everything else, so only a place outside the window hides one.
    let outside = Bounds::new(point(px(1e5), px(1e5)), size(px(1e5), px(1e5)));
    menu.overlay_closable(false).boundary(outside)
}

/// Opens Settings beside whatever the window shows, which stays as it is.
fn open(w: &mut Window, cx: &mut App) {
    if w.has_active_sheet(cx) {
        return;
    }
    palette::close(w, cx);
    let screen = cx.new(|cx| {
        let mut list = FocusList::new(cx);
        list.rewind();
        Screen { list }
    });
    let inside = screen.read(cx).list.focus.clone();
    let sheet = move |sheet: Sheet, w: &mut Window, _: &mut App| {
        let size: DefiniteLength = if w.viewport_size().width < BESIDE {
            relative(1.)
        } else {
            u(400.).into()
        };
        sheet
            .title("Settings")
            .size(size)
            .resizable(false)
            .child(screen.clone())
    };
    over::open(inside, |w, cx| w.open_sheet(cx, sheet), w, cx);
}

/// Closes Settings for something that needs an answer or the whole window.
pub(crate) fn close(w: &mut Window, cx: &mut App) {
    if w.has_active_sheet(cx) {
        over::close(|w, cx| w.close_sheet(cx), w, cx);
    }
}

/// The button that opens Settings.
pub(crate) fn button(compact: bool) -> Button {
    Button::new("settings")
        .ghost()
        .xsmall()
        .flex_none()
        .h(u(26.))
        .accessibility_label(Command::Settings.name())
        .map(|button| match compact {
            true => button
                .w(u(26.))
                .icon(Icon::empty().path("icons/settings.svg")),
            false => button.px(u(8.)).label(Command::Settings.name()),
        })
        .on_click(|_, w, cx| open(w, cx))
}

/// One entry for each value of a setting.
fn values<T: Choice>(name: &str, now: T, set: fn(&mut Choices, T)) -> Vec<Entry> {
    let value = |(value, _, label): &(T, &str, &str)| {
        let value = *value;
        let run = move |_: &mut Window, cx: &mut App| change(cx, |c| set(c, value));
        Entry::new(Group::Appearance, format!("{name}: {label}"), Rc::new(run)).on(value == now)
    };
    T::ALL.iter().map(value).collect()
}

/// Settings and each of its values, for the list of commands.
pub(crate) fn offers(cx: &App) -> Vec<Entry> {
    let now = cx.global::<Settings>().choices;
    let open: Plan<()> = Plan::to(());
    let mut entries = vec![Entry::command(Command::Settings, &open, Rc::new(self::open))];
    entries.extend(values("Theme", now.theme, |c, to: Theme| c.theme = to));
    entries.extend(values("Palette", now.palette, |c, to: Palette| c.palette = to));
    entries.extend(values("Text size", now.text, |c, to: TextSize| c.text = to));
    entries.extend(values("Row spacing", now.spacing, |c, to: Spacing| c.spacing = to));
    entries
}

struct Screen {
    list: FocusList,
}

fn heading(name: &'static str, about: &'static str, cx: &App) -> AnyElement {
    let l = look(cx);
    div()
        .id(name)
        .role(Role::Heading)
        .aria_label(name)
        .aria_description(about)
        .pt(u(6.))
        .child(
            div()
                .text_size(u(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        )
        .child(div().text_color(rgb(l.soft)).text_size(u(12.)).child(about))
        .into_any_element()
}

/// One setting, with all its values in sight.
fn choices<T: Choice>(
    id: &'static str,
    name: &'static str,
    now: T,
    set: fn(&mut Choices, T),
    cx: &App,
) -> AnyElement {
    let l = look(cx);
    let radios = T::ALL
        .iter()
        .map(|(_, stored, label)| Radio::new(*stored).label(*label).small().pr(u(3.)));
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(name)
        .flex()
        .flex_col()
        .gap(u(6.))
        .child(div().text_color(rgb(l.soft)).text_size(u(12.)).child(name))
        .child(
            RadioGroup::horizontal(SharedString::from(format!("{id}-values")))
                .gap(u(15.))
                .children(radios)
                .selected_index(T::ALL.iter().position(|(value, ..)| *value == now))
                .on_change(move |ix: &usize, _, cx| change(cx, |c| set(c, T::ALL[*ix].0))),
        )
        .into_any_element()
}

fn reset(id: &'static str, label: &'static str, set: fn(&mut Choices)) -> AnyElement {
    div()
        .flex()
        .child(
            Button::new(id)
                .outline()
                .small()
                .label(label)
                .on_click(move |_, _, cx| change(cx, set)),
        )
        .into_any_element()
}

impl Render for Screen {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let settings = cx.global::<Settings>();
        let now = settings.choices;
        let note = lasting(settings).map(|(note, failed)| {
            div()
                .id("settings-note")
                .role(if failed { Role::Alert } else { Role::Status })
                .aria_label(note.clone())
                .flex_none()
                .text_size(u(12.))
                .text_color(rgb(if failed { l.warning } else { l.soft }))
                .child(note)
                .into_any_element()
        });
        let mut items = vec![
            heading("Appearance", "Colors for the whole app.", cx),
            choices("theme", "Theme", now.theme, |c: &mut Choices, to: Theme| c.theme = to, cx),
            choices("palette", "Palette", now.palette, |c, to: Palette| c.palette = to, cx),
            reset("reset-appearance", "Reset appearance", |c| {
                c.theme = Theme::default();
                c.palette = Palette::default();
            }),
            heading("Reading", "Applies to every tree, saved view and list.", cx),
            choices("text-size", "Text size", now.text, |c, to: TextSize| c.text = to, cx),
            choices("spacing", "Row spacing", now.spacing, |c, to: Spacing| c.spacing = to, cx),
            reset("reset-reading", "Reset reading", |c| {
                c.text = TextSize::default();
                c.spacing = Spacing::default();
            }),
        ];
        items.push(
            div()
                .flex()
                .pt(u(6.))
                .child(
                    Button::new("done")
                        .primary()
                        .small()
                        .label("Done")
                        .on_click(|_, w, cx| w.close_sheet(cx)),
                )
                .into_any_element(),
        );
        let height = (w.viewport_size().height - u(52.).to_pixels(w.rem_size())).max(px(120.));
        div()
            .id("settings-choices")
            .role(Role::Group)
            .aria_label("Settings")
            .text_color(rgb(l.ink))
            .when(w.viewport_size().width < BESIDE, |d| d.max_w(u(520.)))
            .child(
                self.list
                    .draw("settings-options", note, items, height, w, cx),
            )
    }
}
