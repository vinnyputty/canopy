//! Everything a person can do, each under the one name and shortcut it has everywhere: on buttons,
//! in Help and in the list of commands.

use gpui_kit::{Action, App, KeyBinding, Keystroke};

/// Where a shortcut works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Area {
    /// In every part of the window, text fields included.
    Everywhere,
    Tree,
    NextTasks,
    Help,
    /// The question before a trial starts.
    Trial,
    /// The cards that change an issue, and the questions around it.
    #[cfg_attr(not(test), allow(dead_code))]
    Edit,
    /// The card for a comment or description, where Enter starts a new line.
    Writing,
    #[cfg_attr(not(feature = "pilot"), allow(dead_code))]
    Accounts,
}

/// The parts of the list of commands, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(not(feature = "pilot"), allow(dead_code))]
pub(crate) enum Group {
    Here,
    View,
    Find,
    Issue,
    Tabs,
    Pinned,
    Recent,
    SavedViews,
    Accounts,
    App,
    Appearance,
    Filters,
    Tasks,
}

impl Group {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Here => "This screen",
            Self::View => "Views",
            Self::Find => "Find and filter",
            Self::Issue => "Selected issue",
            Self::Tabs => "Tabs",
            Self::Pinned => "Pinned roots",
            Self::Recent => "Recent roots",
            Self::SavedViews => "Saved views",
            Self::Accounts => "Accounts",
            Self::App => "Canopy",
            Self::Appearance => "Appearance and reading",
            Self::Filters => "Filters",
            Self::Tasks => "Tasks",
        }
    }
}

pub(crate) struct Definition {
    /// The words on its button.
    pub(crate) name: &'static str,
    /// What its shortcut does, where the name alone doesn't say.
    pub(crate) help: &'static str,
    pub(crate) group: Group,
    pub(crate) places: &'static [Area],
    /// `secondary` is ⌘ on macOS and Ctrl elsewhere. A bare letter works with or without Shift.
    pub(crate) keys: &'static [&'static str],
}

macro_rules! commands {
    ($($(#[$cfg:meta])* $command:ident($group:ident, [$($place:ident),*], [$($key:literal),*], $name:literal $(, $help:literal)?);)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[cfg_attr(not(feature = "pilot"), allow(dead_code))]
        pub(crate) enum Command {
            $($command),*
        }
        impl Command {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$command),*];
            pub(crate) const fn definition(self) -> Definition {
                match self {
                    $(Self::$command => Definition {
                        name: $name,
                        help: {
                            #[allow(unused_mut, unused_assignments)]
                            let mut help = $name;
                            $(help = $help;)?
                            help
                        },
                        group: Group::$group,
                        places: &[$(Area::$place),*],
                        keys: &[$($key),*],
                    }),*
                }
            }
        }
    };
}

commands! {
    Outline(View, [], [], "Outline");
    Graph(View, [], [], "Graph");
    OtherView(View, [Tree], ["g"], "Switch between Outline and Graph");
    NextTasks(View, [Tree, NextTasks], ["n"], "Next tasks", "Open or close Next tasks");
    Back(View, [Tree], ["alt-left", "secondary-[", "backspace"], "Back", "Go back");
    Forward(View, [Tree], ["alt-right", "secondary-]"], "Forward", "Go forward");
    Refresh(View, [Tree, NextTasks], ["secondary-r"], "Refresh", "Refresh the current tree");

    Search(Find, [Tree], ["/"], "Find issues or people");
    Filters(Find, [Tree], ["f"], "Filters", "Open the filters");
    HideDone(Find, [Tree], ["d"], "Hide done", "Show or hide done issues");
    Sort(Find, [Tree], ["t"], "Sort", "Open the sort choices");
    ResetFilters(Find, [Tree], ["r"], "Reset filters", "Clear the search, filters and Hide done");

    Select(Issue, [Tree, NextTasks], ["up", "down"], "Select the issue above or below");
    SelectEnd(Issue, [Tree, NextTasks], ["home", "end"], "Select the first or last issue");
    OpenDetails(Issue, [Tree], ["enter"], "Open details", "Open or close details");
    CloseDetails(Issue, [Tree], ["escape"], "Close details");
    ScrollDetails(Issue, [Tree], ["pageup", "pagedown"], "Scroll a long description");
    Fold(Issue, [Tree], ["left"], "Fold children", "Fold children, or go to the parent");
    Unfold(Issue, [Tree], ["right"], "Unfold children", "Unfold children, or go to the first child");
    Follow(Issue, [Tree], ["o"], "Follow", "Follow the selected issue’s link");
    SameStatus(Issue, [Tree], ["s"], "Filter by status", "Filter by the selected issue’s status, or clear that filter");
    Edit(Issue, [Tree], ["e"], "Edit", "Edit a title or summary, or ask to turn editing on");
    ChangeStatus(Issue, [], [], "Change status…");
    ChangePriority(Issue, [], [], "Change priority…");
    ChangeAssignee(Issue, [], [], "Change assignee…");
    AssignToMe(Issue, [], [], "Assign to me");
    ChangeLabels(Issue, [], [], "Change labels…");
    CloseIssue(Issue, [], [], "Close issue");
    ReopenIssue(Issue, [], [], "Reopen issue");
    AddComment(Issue, [], [], "Add comment…");
    EditDescription(Issue, [], [], "Edit description…");
    ShowTask(Issue, [NextTasks], ["enter"], "Show in Outline", "Show the selected task in Outline");

    SwitchTab(Tabs, [Tree], ["secondary-1", "secondary-2", "secondary-3", "secondary-4", "secondary-5", "secondary-6", "secondary-7", "secondary-8", "secondary-9"], "Switch to a tab by its number");
    CloseTab(Tabs, [Tree], ["secondary-w"], "Close tab", "Close the current tab");
    ReopenTab(Tabs, [Tree], ["secondary-shift-t"], "Reopen closed tab", "Reopen the last closed tab");
    Pin(Tabs, [Tree], ["p"], "Pin", "Pin or unpin the current root");
    Roots(Tabs, [Tree], ["b"], "Roots", "Open the list of roots");
    SaveView(Tabs, [], [], "Save view");
    SaveName(Here, [], [], "Save");
    CancelName(Here, [], [], "Cancel");

    LinkedIssues(View, [Tree], ["l"], "Linked issues", "Show or hide linked issues in the sample");
    GithubTrial(Accounts, [Tree], ["secondary-shift-g"], "GitHub trial", "Open the GitHub trial of the sample, or disconnect");
    JiraTrial(Accounts, [Tree], ["secondary-shift-j"], "Jira trial", "Open the Jira trial of the sample, or disconnect");
    EndTrial(Accounts, [], [], "Disconnect");
    ConnectTrial(Here, [Trial], ["enter"], "Connect", "Start the trial");
    CancelTrial(Here, [Trial], ["escape"], "Cancel", "Don’t start the trial");

    Leave(Here, [NextTasks, Help], ["escape"], "Back to the tree", "Leave Next tasks or Help");
    MainAnswer(Here, [Edit], ["enter"], "Save", "Save a new title or summary");
    OtherAnswer(Here, [Edit, Writing], ["escape"], "Cancel", "Stop editing");
    SendText(Here, [Writing], ["secondary-enter"], "Save", "Add the comment or save the description");
    DiscardDraft(Here, [], [], "Discard draft…");

    OpenIssue(Accounts, [Accounts], ["enter"], "Open", "Open the issue typed on Accounts");
    Resume(Accounts, [], [], "Resume workspace");
    AddGithub(Accounts, [], [], "+ GitHub");
    AddJira(Accounts, [], [], "+ Jira Cloud");
    AllTasks(Accounts, [], [], "Next tasks");
    Import(Accounts, [], [], "Import from Canopy Electron…");
    UndoImport(Accounts, [], [], "Undo import…");
    LeaveTree(Accounts, [], [], "Accounts");
    LeaveUnsaved(Accounts, [], [], "Leave without saving");
    Reconnect(Accounts, [], [], "Reconnect");
    Disconnect(Accounts, [], [], "Disconnect");
    Retry(Accounts, [], [], "Retry");
    Connect(Here, [], [], "Connect");
    Temporary(Here, [], [], "Use for this session");
    TokenType(Here, [], [], "Switch the token type");
    ConfirmDisconnect(Here, [], [], "Disconnect");
    ChooseFile(Here, [], [], "Choose a file…");
    LookAgain(Here, [], [], "Look again");
    TryAgain(Here, [], [], "Try again");
    StartImport(Here, [], [], "Import");
    ChooseOther(Here, [], [], "Choose another file…");
    ConfirmUndo(Here, [], [], "Undo import");
    Cancel(Here, [Accounts], ["escape"], "Cancel", "Cancel, or go back to Accounts");

    Commands(App, [Everywhere], ["secondary-k"], "Commands", "Open or close Commands");
    Settings(App, [Everywhere], ["secondary-,"], "Settings", "Open Settings");
    Help(App, [Tree, Help], ["h", "f1"], "Help", "Open or close Help");
    Quit(App, [Everywhere], ["secondary-q"], "Quit Canopy Pilot");
}

impl Command {
    pub(crate) const fn name(self) -> &'static str {
        self.definition().name
    }

    /// Whether `key` is one of its shortcuts.
    fn answers(self, key: &Keystroke, cx: &App) -> bool {
        self.definition().keys.iter().any(|chord| Chord::read(chord).is(key, cx))
    }

    /// One of several shortcuts, for something that has a key of its own.
    pub(crate) fn nth_shortcut(self, ix: usize) -> Option<Shortcut> {
        let key = Chord::read(self.definition().keys.get(ix)?);
        let mac = cfg!(target_os = "macos");
        Some(Shortcut {
            shown: key.shown(mac),
            spoken: key.spoken(mac),
        })
    }

    /// Its shortcuts as this system writes them, and as a screen reader should say them.
    pub(crate) fn shortcut(self) -> Option<Shortcut> {
        let keys = self.definition().keys;
        (!keys.is_empty()).then(|| Shortcut {
            shown: shown(keys, cfg!(target_os = "macos")),
            spoken: spoken(keys, cfg!(target_os = "macos")),
        })
    }

    /// Makes `action` answer its shortcuts wherever the focus is.
    pub(crate) fn bind<A: Action + Clone>(self, action: A, cx: &mut App) {
        let load = |key: &&str| {
            KeyBinding::load(key, Box::new(action.clone()), None, false, None, cx)
                .expect("a shortcut can be read")
        };
        let keys: Vec<_> = self.definition().keys.iter().map(load).collect();
        cx.bind_keys(keys);
    }
}

/// The command `key` asks for in `place`.
pub(crate) fn pressed(key: &Keystroke, place: Area, cx: &App) -> Option<Command> {
    Command::ALL.iter().copied().find(|command| {
        command.definition().places.contains(&place) && command.answers(key, cx)
    })
}

#[derive(Clone)]
pub(crate) struct Shortcut {
    pub(crate) shown: String,
    pub(crate) spoken: String,
}

struct Chord {
    secondary: bool,
    alt: bool,
    shift: bool,
    key: &'static str,
}

impl Chord {
    fn read(chord: &'static str) -> Self {
        let parts: Vec<_> = chord.split('-').collect();
        let (key, held) = parts.split_last().expect("a shortcut has a key");
        Self {
            secondary: held.contains(&"secondary"),
            alt: held.contains(&"alt"),
            shift: held.contains(&"shift"),
            key,
        }
    }

    fn is(&self, key: &Keystroke, cx: &App) -> bool {
        let held = key.modifiers;
        // Of ⌘ and Ctrl, only the one this system uses for commands may be down.
        let main = held.secondary(cx) && (held.platform != held.control);
        let bare = !held.platform && !held.control;
        let plain = !self.secondary && !self.alt;
        key.key == self.key
            && (if self.secondary { main } else { bare })
            && held.alt == self.alt
            && (plain || held.shift == self.shift)
    }

    fn shown(&self, mac: bool) -> String {
        let letter = self.key.to_uppercase();
        let key = match (self.key, mac) {
            ("left", true) => "←",
            ("right", true) => "→",
            ("up", _) => "↑",
            ("down", _) => "↓",
            ("left", false) => "Left",
            ("right", false) => "Right",
            ("enter", _) => "Enter",
            ("escape", _) => "Esc",
            ("backspace", _) => "Backspace",
            ("home", _) => "Home",
            ("end", _) => "End",
            ("pageup", _) => "Page Up",
            ("pagedown", _) => "Page Down",
            _ => &letter,
        }
        .to_owned();
        let held = [(self.alt, "⌥", "Alt+"), (self.shift, "⇧", "Shift+"), (self.secondary, "⌘", "Ctrl+")];
        let sign = |(down, sign, word): (bool, &'static str, &'static str)| {
            down.then_some(if mac { sign } else { word })
        };
        let mut held = held.map(sign);
        if !mac {
            // Linux names Ctrl first.
            held.rotate_right(1);
        }
        held.into_iter().flatten().collect::<String>() + &key
    }

    fn spoken(&self, mac: bool) -> String {
        let key = match self.key {
            "[" => "left bracket".into(),
            "]" => "right bracket".into(),
            "," => "comma".into(),
            "/" => "slash".into(),
            "pageup" => "Page Up".into(),
            "pagedown" => "Page Down".into(),
            key => {
                let mut letters = key.chars();
                letters.next().map_or(String::new(), |first| {
                    first.to_uppercase().collect::<String>() + letters.as_str()
                })
            }
        };
        let held = [
            (self.secondary, if mac { "Command" } else { "Control" }),
            (self.alt, if mac { "Option" } else { "Alt" }),
            (self.shift, "Shift"),
        ];
        let mut said: Vec<_> = held
            .into_iter()
            .filter_map(|(down, name)| down.then(|| name.to_owned()))
            .collect();
        said.push(key);
        said.join(" ")
    }
}

/// Several keys, or only the first and last of a long row of them.
fn list(keys: &'static [&'static str], write: impl Fn(Chord) -> String, or: &str) -> String {
    let write = |key: &'static str| write(Chord::read(key));
    match keys {
        [first, .., last] if keys.len() > 4 => format!("{} to {}", write(first), write(last)),
        [keys @ .., last] if !keys.is_empty() => {
            let keys: Vec<_> = keys.iter().map(|key| write(key)).collect();
            format!("{}{or}{}", keys.join(", "), write(last))
        }
        _ => keys.iter().map(|key| write(key)).collect(),
    }
}

fn shown(keys: &'static [&'static str], mac: bool) -> String {
    list(keys, |key| key.shown(mac), " or ")
}

fn spoken(keys: &'static [&'static str], mac: bool) -> String {
    list(keys, |key| key.spoken(mac), " or ")
}

/// What an action would do on the screen as it is.
pub(crate) struct Plan<A> {
    /// The words on its button now, if they differ from the definition.
    pub(crate) name: Option<String>,
    /// More about it, such as what it would open.
    pub(crate) about: String,
    pub(crate) act: Option<A>,
    /// Why it can't run now.
    pub(crate) blocked: Option<&'static str>,
    /// Whether it's switched on, for something that can be.
    pub(crate) on: Option<bool>,
}

impl<A> Plan<A> {
    pub(crate) fn to(act: A) -> Self {
        Self {
            name: None,
            about: String::new(),
            act: Some(act),
            blocked: None,
            on: None,
        }
    }
    pub(crate) fn never(reason: &'static str) -> Self {
        Self {
            name: None,
            about: String::new(),
            act: None,
            blocked: Some(reason),
            on: None,
        }
    }
    pub(crate) fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
    pub(crate) fn about(mut self, about: impl Into<String>) -> Self {
        self.about = about.into();
        self
    }
    pub(crate) fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }
    /// Can't run while `blocked`. An earlier reason stays.
    pub(crate) fn unless(mut self, blocked: bool, reason: &'static str) -> Self {
        self.blocked = self.blocked.or(blocked.then_some(reason));
        self
    }
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
