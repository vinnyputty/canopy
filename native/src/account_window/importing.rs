//! Bringing the workspace of Canopy Electron along, from Accounts.

use super::{
    workspace::{
        import::{Plan, Section},
        undo::LastImport,
    },
    *,
};
use crate::{
    commands::Plan as CommandPlan,
    electron::{self, Problem},
    limits::age,
};
use gpui_kit::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    scroll::ScrollableElement as _,
};
use std::path::{Path, PathBuf};

const FOUND: &str = "Your workspace from Canopy Electron is on this computer.";
const READING: &str = "Reading the file…";
const CHOOSING: &str = "Choose a file in the window that just opened.";
const NOTHING: &str = "Nothing was imported.";
const NO_ACCOUNTS: &str = "Canopy can't read your accounts, so it can't tell what belongs to them. Go back to Accounts and choose Retry, then import again. Nothing was imported.";
const NO_CHOOSER: &str = if cfg!(target_os = "linux") {
    "Canopy couldn't open the window for choosing a file. It comes from your desktop's portal service (xdg-desktop-portal). Install that service or start it, then try again. Nothing was imported."
} else {
    "Canopy couldn't open the window for choosing a file. Try again. Nothing was imported."
};
const HOW_TO_EXPORT: &str = "If Canopy Electron is on another computer, open Settings there and choose Workspace backup and transfer to export a backup. Copy the backup to this computer, then choose it here.";
const SEPARATE: &str = "Canopy is using a separate profile, so it doesn't look for Canopy Electron's workspace by itself. Choose a workspace.json, or a backup that you exported from Canopy Electron.";
const SAFE: &str = "Nothing changes until you choose Import. Canopy Electron keeps everything it has.";
const TABS: &str = "The import is done. Select an account, then choose Resume workspace to open its tabs.";
const LOOKS: &str = "The import is done. Canopy now looks the way you set up Canopy Electron.";
const MORE: &str = "To bring the rest, connect the other accounts and import again.";
const UNDONE: &str = "The import is undone.";
/// How far an arrow key scrolls.
const LINES: f32 = 60.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Do {
    /// Looks at the workspace in its usual place.
    Look,
    Choose,
    /// Reads the same file again.
    Again,
    Import,
    AskUndo,
    Undo,
}

enum Step {
    /// There is no workspace in the usual place.
    Missing,
    Reading,
    Preview(Box<electron::Workspace>, Plan),
    Failed(String),
    Undo(LastImport),
}

pub(super) struct Importing {
    step: Step,
    source: PathBuf,
    /// Whether the file dialog is open.
    choosing: bool,
    scroll: ScrollHandle,
    /// The button that all of this starts from.
    opener: FocusHandle,
    /// Whether Canopy Electron has a workspace in its usual place.
    found: bool,
    last: Check<Option<LastImport>>,
}

impl Importing {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            step: Step::Missing,
            source: PathBuf::new(),
            choosing: false,
            scroll: ScrollHandle::new(),
            opener: cx.focus_handle(),
            found: false,
            last: Ok(None),
        }
    }

    fn show(&mut self, step: Step) {
        self.step = step;
        self.scroll = ScrollHandle::new();
    }
}

fn there(path: &Path) -> bool {
    // A folder that can't be opened is worth a try, because reading says why.
    path.try_exists().unwrap_or(true)
}

impl Accounts {
    /// Reads the saved workspaces again, and what can be imported or undone.
    pub(super) fn refresh_store(&mut self, cx: &mut Context<Self>) -> Check<()> {
        let result = self.store.refresh();
        self.look_for_import(cx);
        result
    }

    /// Shows the settings that an import or its end left in the profile.
    pub(super) fn restyle(&mut self, cx: &mut App) {
        if self.store.take_restyled() {
            settings::reload(&self.profile, cx);
        }
    }

    pub(super) fn look_for_import(&mut self, cx: &mut Context<Self>) {
        let usual = self.profile.electron().map(electron::usual);
        self.importing.found = usual.is_some_and(|path| there(&path));
        self.store.claim();
        // A list that can't be read looks like one without accounts.
        self.importing.last = if self.writable {
            self.store.forget_others(&self.book.entries);
            self.store.last_import(&self.book.entries)
        } else {
            Ok(None)
        };
        self.restyle(cx);
    }

    /// Keeps what is on screen true when Settings changes beside it.
    pub(super) fn settings_changed(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::Import {
            return;
        }
        self.store.claim();
        let accounts = &self.book.entries;
        match &mut self.importing.step {
            Step::Preview(file, plan) => {
                let chosen = cx.global::<settings::Settings>().unsaved();
                *plan = self.store.plan(accounts, file, chosen);
            }
            Step::Undo(last) => {
                if let Ok(Some(now)) = self.store.last_import(accounts) {
                    *last = now;
                }
            }
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn import_action(&mut self, what: Do, w: &mut Window, cx: &mut Context<Self>) {
        match what {
            Do::Look => {
                self.screen = Screen::Import;
                self.focus.focus(w, cx);
                if let Err(problem) = self.refresh_store(cx) {
                    self.importing.source = PathBuf::new();
                    self.importing.show(Step::Failed(format!("{problem} {NOTHING}")));
                    return;
                }
                match self.profile.electron().map(electron::usual) {
                    Some(path) if there(&path) => self.read_import(path, w, cx),
                    path => {
                        self.importing.source = path.unwrap_or_default();
                        self.importing.show(Step::Missing);
                    }
                }
            }
            Do::Choose => self.choose_import(w, cx),
            Do::Again if self.importing.source.as_os_str().is_empty() => {
                self.import_action(Do::Look, w, cx)
            }
            Do::Again => {
                if let Err(problem) = self.refresh_store(cx) {
                    self.importing.show(Step::Failed(format!("{problem} {NOTHING}")));
                    return;
                }
                self.read_import(self.importing.source.clone(), w, cx)
            }
            Do::Import => {
                let Step::Preview(_, plan) = &self.importing.step else {
                    return;
                };
                if plan.is_empty() {
                    return;
                }
                // Undo goes back to the settings file, so choices made before the import belong there.
                let unsaved = !cx.global::<settings::Settings>().unsaved().is_empty();
                if unsaved && self.store.can_restyle(plan) {
                    settings::reload(&self.profile, cx);
                    self.settings_changed(cx);
                }
                let Step::Preview(_, plan) = &self.importing.step else {
                    return;
                };
                let now = self.now(cx);
                let result = self.store.import(plan, &self.importing.source, now);
                let done = if plan.has_tabs() { TABS } else { LOOKS };
                let (waiting, first) = (plan.waiting, plan.first(&self.book.entries));
                self.restyle(cx);
                match result {
                    Err(problem) => self.problem = Some(problem),
                    Ok(()) => {
                        self.close_import(first, w, cx);
                        self.notice = Some(done);
                        if waiting {
                            self.notice = also(self.notice, MORE);
                        }
                    }
                }
            }
            Do::AskUndo => {
                if let Err(problem) = self.refresh_store(cx) {
                    self.problem = Some(problem);
                } else if let Ok(Some(last)) = &self.importing.last {
                    let last = last.clone();
                    self.importing.show(Step::Undo(last));
                    self.screen = Screen::Import;
                    self.focus.focus(w, cx);
                }
            }
            Do::Undo => {
                let Step::Undo(agreed) = &self.importing.step else {
                    return;
                };
                let result = self.store.undo_import(&self.book.entries, agreed);
                self.restyle(cx);
                match result {
                    Err(problem) => self.problem = Some(problem),
                    Ok(()) => {
                        self.close_import(None, w, cx);
                        self.notice = Some(UNDONE);
                    }
                }
            }
        }
    }

    /// Goes back to the list, with `account` selected.
    pub(super) fn close_import(
        &mut self,
        account: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if account.is_some() {
            self.select(account, w, cx);
        }
        self.screen = Screen::List;
        self.importing.choosing = false;
        self.importing.show(Step::Missing);
        self.look_for_import(cx);
        self.importing.opener.focus(w, cx);
    }

    fn read_import(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        self.importing.source = path.clone();
        if !self.writable {
            self.importing.show(Step::Failed(NO_ACCOUNTS.into()));
            return;
        }
        self.importing.show(Step::Reading);
        self.focus.focus(w, cx);
        let folder = self.profile.electron_private().map(Path::to_owned);
        let ask = self.services.workspace;
        self.run(
            w,
            cx,
            move || {
                let contents = electron::read(&path, folder.as_deref());
                Ok(contents.and_then(|contents| electron::parse(&contents, ask)))
            },
            |s, result, _, cx| {
                let step = match result.unwrap_or(Err(Problem::NoReader)) {
                    Ok(file) => {
                        let chosen = cx.global::<settings::Settings>().unsaved();
                        s.store.claim();
                        let plan = s.store.plan(&s.book.entries, &file, chosen);
                        Step::Preview(Box::new(file), plan)
                    }
                    Err(problem) => Step::Failed(problem.explain(&s.importing.source)),
                };
                s.importing.show(step);
            },
        );
    }

    fn choose_import(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        self.importing.choosing = true;
        self.pending = true;
        self.generation += 1;
        let generation = self.generation;
        self.focus.focus(w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |s, w, cx| {
                if s.generation != generation {
                    return;
                }
                s.chosen(answer.map_err(|_| ()).and_then(|a| a.map_err(|_| ())), w, cx);
            });
        })
        .detach();
    }

    /// Takes the answer of the file dialog: files, nothing, or an error if there was no dialog.
    fn chosen(
        &mut self,
        answer: Result<Option<Vec<PathBuf>>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending = false;
        self.importing.choosing = false;
        match answer {
            Ok(paths) => {
                if let Some(path) = paths.into_iter().flatten().next() {
                    self.read_import(path, w, cx);
                }
            }
            Err(()) => self.problem = Some(NO_CHOOSER),
        }
        cx.notify();
    }

    pub(super) fn can_undo_import(&self) -> bool {
        matches!(self.importing.last, Ok(Some(_)))
    }

    /// What `command` does on the import screen, if it has a button there now.
    pub(super) fn import_plan(&self, command: Command) -> Option<CommandPlan<Action>> {
        if command == Command::Cancel {
            let plan = CommandPlan::to(Action::Cancel);
            let nothing_to_do = !self.pending
                && matches!(&self.importing.step, Step::Preview(_, plan) if plan.is_empty());
            return Some(if nothing_to_do { plan.named("Close") } else { plan });
        }
        if self.pending {
            return None;
        }
        let what = match (&self.importing.step, command) {
            (Step::Missing, Command::ChooseFile) => Do::Choose,
            (Step::Missing, Command::LookAgain) if self.profile.electron().is_some() => Do::Look,
            (Step::Failed(_), Command::TryAgain) => Do::Again,
            (Step::Preview(_, plan), Command::StartImport) if !plan.is_empty() => Do::Import,
            (Step::Failed(_) | Step::Preview(..), Command::ChooseOther) => Do::Choose,
            (Step::Undo(_), Command::ConfirmUndo) => Do::Undo,
            _ => return None,
        };
        Some(CommandPlan::to(Action::Import(what)))
    }

    fn import_button(
        &self,
        id: &'static str,
        name: impl Into<SharedString>,
        action: Action,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .h(u(34.))
            .px(u(12.))
            .text_size(u(14.))
            .label(name)
            .on_click(cx.listener(move |s, _, w, cx| s.act(action, w, cx)))
    }

    fn other_button(
        &self,
        id: &'static str,
        name: impl Into<SharedString>,
        action: Action,
        cx: &mut Context<Self>,
    ) -> Button {
        let button = self.import_button(id, name, action, cx);
        button.outline().bg(rgb(look(cx).panel))
    }

    /// The line in Accounts that an import and its undo start from.
    pub(super) fn import_row(&self, cx: &mut Context<Self>) -> Div {
        let l = look(cx);
        let last = self.importing.last.as_ref();
        let text = match last {
            Err(problem) => Some((*problem).to_owned()),
            Ok(Some(last)) => {
                let when = age(self.now(cx), last.at);
                Some(format!("Imported from Canopy Electron {when}."))
            }
            Ok(None) => self.importing.found.then(|| FOUND.to_owned()),
        };
        let mut out = div().flex().flex_col().gap(u(8.));
        if let Some(text) = text {
            out = out.child(
                label(l, text.clone())
                    .id("import-offer")
                    .role(Role::Label)
                    .aria_label(text),
            );
        }
        out.child(
            row()
                .child(
                    self.other_button("import", Command::Import.name(), Action::Import(Do::Look), cx)
                        .track_focus(&self.importing.opener),
                )
                .when(self.can_undo_import(), |d| {
                    let undo = Command::UndoImport.name();
                    d.child(self.other_button("undo-import", undo, Action::Import(Do::AskUndo), cx))
                }),
        )
    }

    fn scroll_import(&self, key: &str, cx: &mut Context<Self>) {
        let scroll = &self.importing.scroll;
        let (most, page) = (scroll.max_offset().y, scroll.bounds().size.height);
        let now = -scroll.offset().y;
        let to = match key {
            "up" => now - px(LINES),
            "down" => now + px(LINES),
            "pageup" => now - page + px(LINES),
            "pagedown" => now + page - px(LINES),
            "home" => px(0.),
            "end" => most,
            _ => return,
        };
        scroll.set_offset(point(px(0.), -to));
        cx.notify();
    }

    /// What the screen is called, what it says first, and the lists under that.
    fn import_page(&self, cx: &App) -> (&'static str, Vec<String>, &[Section]) {
        const TITLE: &str = "Import from Canopy Electron";
        let source = self.importing.source.display();
        if self.importing.choosing {
            return (TITLE, vec![CHOOSING.into()], &[]);
        }
        match &self.importing.step {
            Step::Reading => (TITLE, vec![READING.into()], &[]),
            Step::Failed(problem) => (TITLE, vec![problem.clone()], &[]),
            Step::Missing if self.profile.electron().is_none() => {
                (TITLE, vec![SEPARATE.into()], &[])
            }
            Step::Missing => {
                let missing =
                    format!("Canopy found no workspace from Canopy Electron at {source}.");
                (TITLE, vec![missing, HOW_TO_EXPORT.into()], &[])
            }
            Step::Preview(_, plan) if plan.is_empty() => {
                let why = if plan.waiting {
                    "Nothing can come along yet, because the accounts below aren't ready."
                } else if plan.known {
                    "Everything that can come along from this file is already here."
                } else {
                    "This file has nothing that can come along."
                };
                ("Nothing to import", vec![format!("From {source}"), why.into()], &plan.sections)
            }
            Step::Preview(_, plan) => (
                "Import this workspace?",
                vec![format!("From {source}"), SAFE.into()],
                &plan.sections,
            ),
            Step::Undo(last) => {
                let when = age(self.now(cx), last.at);
                let what = format!(
                    "This takes back what you imported {when} from {}. Canopy Electron isn't affected.",
                    last.source
                );
                let mut about = vec![what];
                if !last.since.is_empty() {
                    about.push("Undo also takes back what you did since then:".into());
                }
                ("Undo the import?", about, &last.since)
            }
        }
    }

    fn import_buttons(&self, cx: &mut Context<Self>) -> Div {
        const MAIN: [Command; 3] =
            [Command::ChooseFile, Command::StartImport, Command::ConfirmUndo];
        const OTHERS: [(&str, Command); 4] = [
            ("again", Command::LookAgain),
            ("again", Command::TryAgain),
            ("choose", Command::ChooseOther),
            ("cancel", Command::Cancel),
        ];
        let find = |command: Command| {
            let plan = self.import_plan(command)?;
            Some((plan.name.unwrap_or_else(|| command.name().into()), plan.act?))
        };
        let mut buttons = row();
        for (name, action) in MAIN.into_iter().filter_map(find) {
            buttons = buttons.child(self.import_button("confirm", name, action, cx).primary());
        }
        for (id, command) in OTHERS {
            if let Some((name, action)) = find(command) {
                buttons = buttons.child(self.other_button(id, name, action, cx));
            }
        }
        buttons
    }

    pub(super) fn import_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let buttons = self.import_buttons(cx);
        let (heading, about, sections) = self.import_page(cx);
        let failed = matches!(self.importing.step, Step::Failed(_)) && !self.importing.choosing;
        let mut body = div().flex().flex_col().gap(u(6.)).pr(u(14.));
        for (n, text) in about.into_iter().enumerate() {
            body = body.child(
                label(l, text.clone())
                    .when(failed, |d| d.text_color(rgb(l.warning)))
                    .id(("about", n))
                    .role(match (failed, self.pending) {
                        (true, _) => Role::Alert,
                        (_, true) => Role::Status,
                        _ => Role::Label,
                    })
                    .aria_label(text),
            );
        }
        let buttons = match sections.is_empty() {
            true => buttons,
            false => buttons.border_t_1().border_color(rgb(l.edge)).pt(u(12.)),
        };
        let sections = sections.iter().enumerate();
        body = body.children(sections.map(|(n, section)| list(l, n, section)));
        let mut top = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(u(10.))
            .child(
                row()
                    .child(label(l, "CANOPY PILOT").flex_1().text_color(rgb(l.accent)))
                    .child(palette::button(false))
                    .child(settings::button(false)),
            )
            .child(
                div()
                    .text_size(u(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(heading),
            );
        if let Some(problem) = self.problem {
            top = top.child(
                label(l, problem)
                    .text_color(rgb(l.warning))
                    .id("error")
                    .role(Role::Alert)
                    .aria_label(problem),
            );
        }
        let scroll = &self.importing.scroll;
        let body = div()
            .relative()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("import-body")
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .child(body),
            )
            .vertical_scrollbar(scroll);
        div()
            .id("import-panel")
            .role(Role::Group)
            .aria_label(heading)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .text_size(u(14.))
            .bg(rgb(l.bg))
            .text_color(rgb(l.ink))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                match pressed(&e.keystroke, Area::Accounts, cx) {
                    Some(Command::Cancel) => s.act(Action::Cancel, w, cx),
                    _ => s.scroll_import(&e.keystroke.key, cx),
                }
            }))
            .child(
                div()
                    .size_full()
                    .max_w(u(670.))
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(u(10.))
                    .p(u(20.))
                    .child(top)
                    .child(body)
                    .child(buttons.flex_none()),
            )
            .into_any_element()
    }
}

/// One part of a preview, under its heading.
fn list(l: Look, n: usize, section: &Section) -> AnyElement {
    let mut out = div()
        .id(("section", n))
        .role(Role::List)
        .aria_label(section.heading.clone())
        .flex()
        .flex_col()
        .gap(u(l.gap()))
        .pt(u(10.))
        .child(
            div()
                .id("heading")
                .role(Role::Heading)
                .aria_label(section.heading.clone())
                .text_size(u(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(section.heading.clone()),
        );
    if let Some(about) = section.about {
        out = out.child(label(l, about).id("about").role(Role::Label).aria_label(about));
    }
    for (n, line) in section.lines.iter().enumerate() {
        let spoken = match &line.more {
            Some(more) => format!("{}. {more}", line.text),
            None => line.text.clone(),
        };
        out = out.child(
            div()
                .id(("line", n))
                .role(Role::ListItem)
                .aria_label(spoken)
                .pl(u(14.))
                .child(div().child(line.text.clone()))
                .children(line.more.clone().map(|more| label(l, more))),
        );
    }
    out.into_any_element()
}

#[cfg(test)]
#[path = "importing_tests.rs"]
pub(super) mod tests;
