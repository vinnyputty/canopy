//! The list of commands: everything a person can do right now, and the issues, tabs and roots they
//! can go to. Choosing one does what its button or key does.

mod search;
#[cfg(all(test, feature = "pilot"))]
mod timing;

use crate::{
    commands::{Command, Group, Plan, Shortcut},
    look::{look, u},
    model::{Id, Page},
    over, settings,
};
use gpui_kit::component::{
    Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::{Dialog, DialogEntrance},
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use search::{Found, Index, start};
use std::{cell::OnceCell, rc::Rc};

actions!(canopy, [OpenCommands]);

pub(crate) type Run = Rc<dyn Fn(&mut Window, &mut App)>;

/// Something to choose.
#[derive(Clone)]
pub(crate) struct Entry {
    /// Tells it from others in its group that have the same name.
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) about: String,
    /// The issue key it leads to, if it's a tab or a root.
    pub(crate) key: String,
    pub(crate) group: Group,
    pub(crate) shortcut: Option<Shortcut>,
    pub(crate) blocked: Option<&'static str>,
    pub(crate) on: Option<bool>,
    /// Only shown once something is typed, because there can be many.
    pub(crate) quiet: bool,
    /// A menu that is open already. Choosing it only goes back there.
    pub(crate) shown: bool,
    pub(crate) run: Run,
}

impl Entry {
    pub(crate) fn new(group: Group, name: impl Into<String>, run: Run) -> Self {
        Self {
            id: String::new(),
            name: name.into(),
            about: String::new(),
            key: String::new(),
            group,
            shortcut: None,
            blocked: None,
            on: None,
            quiet: false,
            shown: false,
            run,
        }
    }
    /// `command` as `plan` has it now.
    pub(crate) fn command<A>(command: Command, plan: &Plan<A>, run: Run) -> Self {
        let definition = command.definition();
        Self {
            id: format!("{command:?}"),
            about: plan.about.clone(),
            shortcut: command.shortcut(),
            blocked: plan.blocked,
            on: plan.on,
            ..Self::new(
                definition.group,
                plan.name.as_deref().unwrap_or(definition.name),
                run,
            )
        }
    }
    pub(crate) fn id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }
    #[cfg(feature = "pilot")]
    pub(crate) fn about(mut self, about: impl Into<String>) -> Self {
        self.about = about.into();
        self
    }
    pub(crate) fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }
    pub(crate) fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }
    pub(crate) fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }
    pub(crate) fn shown(mut self, shown: bool) -> Self {
        self.shown = shown;
        self
    }
    pub(crate) fn blocked(mut self, reason: Option<&'static str>) -> Self {
        self.blocked = self.blocked.or(reason);
        self
    }
}

/// Everything there is to choose on one screen.
#[derive(Clone)]
pub(crate) struct Contents {
    pub(crate) entries: Vec<Entry>,
    /// The loaded trees whose issues can be found.
    pub(crate) trees: Vec<Page>,
    /// Goes to an issue of the tree with the given root.
    pub(crate) open: Rc<dyn Fn(Id, Id, &mut Window, &mut App)>,
    /// Why no issue can be opened now.
    pub(crate) held: Option<&'static str>,
    /// Closes an open menu before anything chosen here runs.
    pub(crate) close_menus: Run,
}

/// Says what there is to choose, or nothing while the window needs an answer first.
struct Source(Rc<dyn Fn(&mut Window, &mut App) -> Option<Contents>>);

impl Global for Source {}

struct Shown(WeakEntity<Palette>);

impl Global for Shown {}

/// Opens and closes the list from the keyboard.
pub(crate) fn offer(cx: &mut App) {
    Command::Commands.bind(OpenCommands, cx);
    cx.on_action(|_: &OpenCommands, cx| {
        // The window that sent the key is busy until it has handled it.
        cx.defer(|cx| {
            let window = cx.active_window().or_else(|| cx.windows().pop());
            if let Some(window) = window {
                let _ = window.update(cx, |_, w, cx| toggle(w, cx));
            }
        })
    });
}

/// Lets `view` say what there is to choose for as long as it's open.
pub(crate) fn serve<V: 'static>(
    contents: impl Fn(&mut V, &mut Window, &mut Context<V>) -> Option<Contents> + 'static,
    cx: &mut Context<V>,
) {
    let view = cx.weak_entity();
    cx.set_global(Source(Rc::new(move |w, cx| {
        view.update(cx, |view, cx| contents(view, w, cx)).ok()?
    })));
    cx.observe_self(|_, cx| changed(cx)).detach();
}

/// Tells an open list that there may be something else to choose now.
pub(crate) fn changed(cx: &mut App) {
    if let Some(palette) = current(cx) {
        palette.update(cx, |palette, cx| {
            palette.stale = true;
            cx.notify();
        });
    }
}

fn contents(w: &mut Window, cx: &mut App) -> Option<Contents> {
    let source = cx.try_global::<Source>()?.0.clone();
    source(w, cx)
}

fn current(cx: &App) -> Option<Entity<Palette>> {
    cx.try_global::<Shown>()?.0.upgrade()
}

/// Whether the list lies over the window.
pub(crate) fn is_open(cx: &App) -> bool {
    current(cx).is_some()
}

fn toggle(w: &mut Window, cx: &mut App) {
    if is_open(cx) {
        close(w, cx);
        return;
    }
    // Settings gives the focus back first, so that the list can return it there.
    settings::close(w, cx);
    let Some(contents) = contents(w, cx) else {
        return;
    };
    let palette = cx.new(|cx| Palette::new(contents, w, cx));
    cx.set_global(Shown(palette.downgrade()));
    let field = palette.focus_handle(cx);
    let dialog = move |dialog: Dialog, w: &mut Window, _: &mut App| {
        let room = w.viewport_size().height;
        let chosen = palette.clone();
        dialog
            .title(Command::Commands.name())
            .entrance(DialogEntrance::None)
            .close_button(false)
            .w(u(560.).to_pixels(w.rem_size()))
            .margin_top(if room < px(500.) { px(16.) } else { room / 10. })
            .on_ok(move |_, w, cx| {
                chosen.update(cx, |palette, cx| palette.choose(w, cx));
                false
            })
            // The dialog would leave the window without focus for a moment.
            .on_cancel(|_, w, cx| {
                close(w, cx);
                false
            })
            .child(palette.clone())
    };
    over::open(field, |w, cx| {
        w.open_dialog(cx, dialog);
    }, w, cx);
}

/// Closes the list. Whatever had the focus before gets it back, or what asked for it since.
pub(crate) fn close(w: &mut Window, cx: &mut App) {
    if is_open(cx) {
        cx.set_global(Shown(WeakEntity::new_invalid()));
        over::close(|w, cx| w.close_dialog(cx), w, cx);
    }
}

const ICON: &str = "icons/menu.svg";

/// The button that opens the list.
pub(crate) fn button(compact: bool) -> Button {
    let name = Command::Commands.name();
    Button::new("commands")
        .ghost()
        .xsmall()
        .flex_none()
        .h(u(26.))
        .accessibility_label(name)
        .map(|button| match compact {
            true => button
                .w(u(26.))
                .icon(Icon::empty().path(ICON)),
            false => button.px(u(8.)).label(name),
        })
        .on_click(|_, w, cx| toggle(w, cx))
}

struct Palette {
    contents: Contents,
    /// Something changed under the list since it was made.
    stale: bool,
    /// Made when the person starts to type, so that a large tree doesn't hold up opening the list.
    index: OnceCell<Index>,
    query: String,
    found: Vec<Found>,
    total: usize,
    /// What Enter would choose. Nothing, if it went away while the list was open.
    chosen: Option<usize>,
    /// Enter was pressed on something that can't run.
    refused: bool,
    input: Entity<InputState>,
    list: FocusHandle,
    scroll: ScrollHandle,
    _typed: Subscription,
}

const FIND: &str = "Find a command, issue or root";

/// How a chosen row reads.
struct Line {
    name: String,
    about: String,
    blocked: Option<&'static str>,
    shortcut: Option<Shortcut>,
    on: bool,
}

impl Line {
    fn spoken(&self) -> String {
        let mut said = self.name.clone();
        if self.on {
            said.push_str(", on");
        }
        if !self.about.is_empty() {
            said.push_str(&format!(", {}", self.about));
        }
        if let Some(shortcut) = &self.shortcut {
            said.push_str(&format!(", {}", shortcut.spoken));
        }
        if let Some(reason) = self.blocked {
            said.push_str(&format!(", unavailable. {reason}"));
        }
        said
    }
}

impl Palette {
    fn new(contents: Contents, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(w, cx).placeholder(FIND));
        let typed = cx.subscribe_in(&input, w, |s, input, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                let query = input.read(cx).value().to_string();
                s.search(query);
                cx.notify();
            }
        });
        let mut palette = Self {
            index: OnceCell::new(),
            contents,
            stale: false,
            query: String::new(),
            found: vec![],
            total: 0,
            chosen: None,
            refused: false,
            input,
            list: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            _typed: typed,
        };
        palette.search(String::new());
        palette
    }

    fn find(&mut self) {
        (self.found, self.total) = match self.query.trim() {
            "" => start(&self.contents),
            text => self.index.get_or_init(|| Index::new(&self.contents)).find(text, &self.contents),
        };
    }

    fn search(&mut self, query: String) {
        self.query = query;
        self.find();
        self.chosen = (!self.found.is_empty()).then_some(0);
        self.refused = false;
        self.scroll.set_offset(Point::default());
    }

    /// Lists what there is to choose now. The chosen row stays chosen if it's still there. If it
    /// isn't, nothing is, because nobody has seen yet what took its place.
    fn renew(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.stale = false;
        let Some(contents) = contents(w, cx) else {
            return;
        };
        let chosen = self.chosen_mark();
        self.contents = contents;
        self.index = OnceCell::new();
        self.find();
        self.chosen = chosen
            .and_then(|chosen| self.found.iter().position(|found| self.mark(*found) == chosen));
        self.refused &= self.chosen.is_some();
        if self.found.is_empty() && self.list.is_focused(w) {
            self.write(w, cx);
        }
    }

    /// What tells a result from the others, whatever else changes about it. Another name means that
    /// it does something else now.
    fn mark(&self, found: Found) -> String {
        match found {
            Found::Entry(ix) => {
                let Entry { group, id, name, .. } = &self.contents.entries[ix];
                format!("{group:?} {id:?} {name}")
            }
            Found::Issue { tree, id } => {
                let page = &self.contents.trees[tree];
                format!("{} {}", page.heading(page.root).0, page.heading(id).0)
            }
        }
    }

    fn chosen_mark(&self) -> Option<String> {
        Some(self.mark(*self.found.get(self.chosen?)?))
    }

    fn line(&self, found: Found) -> Line {
        match found {
            Found::Entry(ix) => {
                let entry = &self.contents.entries[ix];
                let mut about = entry.about.clone();
                if !self.query.trim().is_empty() {
                    let group = entry.group.name();
                    about = match about.is_empty() {
                        true => group.into(),
                        false => format!("{about}  ·  {group}"),
                    };
                }
                Line {
                    name: entry.name.clone(),
                    about,
                    blocked: entry.blocked,
                    shortcut: entry.shortcut.clone(),
                    on: entry.on == Some(true),
                }
            }
            Found::Issue { tree, id } => {
                let page = &self.contents.trees[tree];
                let (key, title) = page.heading(id);
                let mut about = page.status(id).to_owned();
                if self.contents.trees.len() > 1 {
                    about.push_str(&format!("  ·  in {}", page.heading(page.root).0));
                }
                Line {
                    name: format!("{key}  {title}"),
                    about,
                    blocked: self.contents.held,
                    shortcut: None,
                    on: false,
                }
            }
        }
    }

    /// How many there are, or why the chosen one can't run.
    fn summary(&self) -> String {
        if self.refused
            && let Some(line) = self.chosen.map(|ix| self.line(self.found[ix]))
            && let Some(reason) = line.blocked
        {
            return format!("{} isn’t available now. {reason}", line.name);
        }
        let (shown, total) = (self.found.len(), self.total);
        let query = self.query.trim();
        if total == 0 {
            return format!("Nothing matches “{query}”.");
        }
        let results = if total == 1 { "result" } else { "results" };
        match (shown < total, query.is_empty()) {
            (true, _) => format!("First {shown} of {total} {results}. Type more to narrow them down."),
            (false, true) if self.contents.trees.is_empty() => format!("{total} {results}"),
            (false, true) => format!("{total} {results}. Type to find issues and filters too."),
            (false, false) => format!("{total} {results}"),
        }
    }

    /// Runs the chosen result.
    fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.stale {
            self.renew(w, cx);
        }
        let Some(found) = self.chosen.map(|ix| self.found[ix]) else {
            return;
        };
        if self.line(found).blocked.is_some() {
            self.refused = true;
            cx.notify();
            return;
        }
        let run: Run = match found {
            Found::Entry(ix) if self.contents.entries[ix].shown => {
                return w.defer(cx, close);
            }
            Found::Entry(ix) => self.contents.entries[ix].run.clone(),
            Found::Issue { tree, id } => {
                let (open, root) = (self.contents.open.clone(), self.contents.trees[tree].root);
                Rc::new(move |w, cx| open(root, id, w, cx))
            }
        };
        let close_menus = self.contents.close_menus.clone();
        // It runs as if the list had never been there, with the focus back where it was.
        w.defer(cx, move |w, cx| {
            close(w, cx);
            close_menus(w, cx);
            run(w, cx);
        });
    }

    fn select(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.chosen = Some(ix);
        self.refused = false;
        self.scroll.scroll_to_item(self.row_of(ix));
        self.list.focus(w, cx);
        cx.notify();
    }

    /// Goes back to the text, which gets what was typed in the list.
    fn write(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(w, cx));
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let (key, held) = (&e.keystroke, e.keystroke.modifiers);
        if held.platform || held.control || held.alt {
            return;
        }
        let in_list = self.list.is_focused(w);
        let last = self.found.len().saturating_sub(1);
        let (at, page) = (self.chosen.unwrap_or(0), 8);
        match key.key.as_str() {
            "up" if in_list && self.chosen.is_none_or(|ix| ix == 0) => self.write(w, cx),
            _ if self.found.is_empty() => {
                return;
            }
            "up" if in_list => self.select(at - 1, w, cx),
            "up" => return,
            "down" | "pagedown" if self.chosen.is_none() => self.select(0, w, cx),
            "down" => self.select((at + 1).min(last), w, cx),
            "pageup" => self.select(at.saturating_sub(page), w, cx),
            "pagedown" => self.select((at + page).min(last), w, cx),
            "home" if in_list => self.select(0, w, cx),
            "end" if in_list => self.select(last, w, cx),
            "backspace" if in_list => {
                self.write(w, cx);
                w.dispatch_action(Box::new(input::Backspace), cx);
            }
            _ if in_list => {
                let text = key.key_char.clone();
                let Some(text) = text.filter(|text| !text.contains(char::is_control)) else {
                    return;
                };
                self.write(w, cx);
                self.input.update(cx, |input, cx| input.insert(text, w, cx));
            }
            _ => return,
        }
        cx.stop_propagation();
        w.prevent_default();
    }

    /// Whether a heading stands above result `ix`.
    fn heads(&self, ix: usize) -> Option<Group> {
        let group = |ix: usize| match self.found.get(ix)? {
            Found::Entry(ix) => Some(self.contents.entries[*ix].group),
            Found::Issue { .. } => None,
        };
        let here = group(ix).filter(|_| self.query.trim().is_empty())?;
        (ix == 0 || group(ix - 1) != Some(here)).then_some(here)
    }

    /// Where result `ix` is among everything in the list, headings included.
    fn row_of(&self, ix: usize) -> usize {
        // The first result brings its heading along.
        if ix == 0 {
            return 0;
        }
        ix + (0..=ix).filter(|ix| self.heads(*ix).is_some()).count()
    }

    fn row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let line = self.line(self.found[ix]);
        let active = self.chosen == Some(ix);
        let spoken = line.spoken();
        let color = if line.blocked.is_some() { l.soft } else { l.ink };
        let about = line.blocked.map_or(line.about, str::to_owned);
        div()
            .id(self.mark(self.found[ix]))
            .role(Role::ListBoxOption)
            .aria_label(spoken)
            .aria_selected(active)
            .aria_position_in_set(ix + 1)
            .aria_size_of_set(self.found.len())
            .when(active, |d| d.aria_active_descendant())
            .flex_none()
            .flex()
            .items_center()
            .gap(u(10.))
            .min_h(u(28.))
            .px(u(8.))
            .rounded(u(5.))
            .border_l_2()
            .border_color(rgb(if active { l.accent } else { l.bg }))
            .bg(rgb(if active { l.selected } else { l.bg }))
            .hover(|d| d.bg(rgb(l.hover)))
            .cursor_pointer()
            .on_click(cx.listener(move |s, _, w, cx| {
                s.chosen = Some(ix);
                s.choose(w, cx)
            }))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(color))
                    .child(if line.on { format!("✓  {}", line.name) } else { line.name }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(u(60.))
                    .truncate()
                    .text_size(u(12.))
                    .text_color(rgb(l.soft))
                    .child(about),
            )
            .children(line.shortcut.map(|shortcut| {
                div()
                    .flex_none()
                    .text_size(u(12.))
                    .text_color(rgb(l.soft))
                    .child(shortcut.shown)
            }))
            .into_any_element()
    }
}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Palette {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.stale {
            self.renew(w, cx);
        }
        let l = look(cx);
        let rem = w.rem_size();
        let summary = self.summary();
        let mut rows = vec![];
        for ix in 0..self.found.len() {
            if let Some(group) = self.heads(ix) {
                rows.push(
                    div()
                        .id(group.name())
                        .role(Role::Heading)
                        .aria_label(group.name())
                        .flex_none()
                        .px(u(10.))
                        .pt(u(6.))
                        .text_size(u(12.))
                        .text_color(rgb(l.soft))
                        .child(group.name())
                        .into_any_element(),
                );
            }
            rows.push(self.row(ix, cx));
        }
        let above = (w.viewport_size().height / 10.).max(px(16.));
        let room = w.viewport_size().height - above - u(140.).to_pixels(rem) - px(24.);
        div()
            .id("commands")
            .role(Role::Group)
            .aria_label(Command::Commands.name())
            .capture_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .gap(u(8.))
            .text_size(u(13.))
            .line_height(u(19.))
            .text_color(rgb(l.ink))
            .child(Input::new(&self.input).aria_label(FIND).bg(rgb(l.bg)))
            .child(
                div()
                    .id("command-count")
                    .role(if self.refused { Role::Alert } else { Role::Status })
                    .aria_label(summary.clone())
                    .text_size(u(12.))
                    .text_color(rgb(if self.refused { l.warning } else { l.soft }))
                    .child(summary),
            )
            .when(!self.found.is_empty(), |d| {
                d.child(
                    div()
                        .id("command-list")
                        .role(Role::ListBox)
                        .aria_label("Results")
                        .track_focus(&self.list)
                        .max_h(room.clamp(u(90.).to_pixels(rem), u(420.).to_pixels(rem)))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .flex()
                        .flex_col()
                        .children(rows),
                )
            })
    }
}

#[cfg(all(test, feature = "pilot"))]
#[path = "palette_tests.rs"]
mod tests;
