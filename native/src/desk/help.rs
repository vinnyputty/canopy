use super::*;
use crate::commands::Shortcut;

const UPDATES: &str = "Updates unavailable in this offline sample.";

fn diagnostics(session: &'static str) -> [(&'static str, &'static str); 5] {
    [
        ("Build", env!("CARGO_PKG_VERSION")),
        ("OS", std::env::consts::OS),
        ("CPU", std::env::consts::ARCH),
        ("Session", session),
        ("Updates", "Unavailable"),
    ]
}

impl Desk {
    /// What each shortcut of this app does.
    fn shortcuts(&self) -> impl Iterator<Item = (&'static str, Shortcut)> {
        let live = self.trial.is_live();
        Command::ALL.iter().filter_map(move |command| {
            let there = match command {
                Command::LinkedIssues
                | Command::GithubTrial
                | Command::JiraTrial
                | Command::ConnectTrial
                | Command::CancelTrial => !live,
                Command::Pin
                | Command::Roots
                | Command::ReopenTab
                | Command::OpenIssue
                | Command::Cancel
                | Command::Quit => live,
                _ => true,
            };
            Some((command.definition().help, command.shortcut().filter(|_| there)?))
        })
    }

    pub(super) fn help_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let updates = if self.trial.is_live() {
            "Canopy can’t check for updates yet."
        } else {
            UPDATES
        };
        let session = if self.trial.is_live() {
            "Live account"
        } else if !self.trial.connected() {
            "Local sample"
        } else {
            match self.trial.provider() {
                Provider::Github => "GitHub sample",
                Provider::Jira => "Jira sample",
            }
        };
        let mut fields = div().flex().flex_col().gap(u(4.)).w_full();
        for (label, value) in diagnostics(session) {
            fields = fields.child(
                bar()
                    .id(label)
                    .role(Role::Paragraph)
                    .aria_label(format!("{label}: {value}"))
                    .child(text(label, l.soft, 13.).w(u(88.)))
                    .child(text(value, l.ink, 13.)),
            );
        }
        let setup = "Explore Relay and Storage without an account. Choose GitHub sample or Jira sample, then Connect. Disconnect brings back Relay and Storage.";
        let retry = "If setup fails, choose the sample again and retry. Edits last until you disconnect or quit.";
        let (setup, retry) = if self.trial.is_live() {
            (
                "Choose Commands to find everything you can do here, and any issue, tab or root by its key or title.",
                "Refresh reads the active tree. Return to Accounts to switch accounts. Only saved accounts can resume a workspace.",
            )
        } else if self.trial.review && option_env!("CANOPY_LARGE_TREE").is_some() {
            (
                "Explore 10,101 offline issues. Search for region 3 to see matching paths.",
                "Refresh updates #102. Closing the window discards this read-only session.",
            )
        } else if self.trial.review {
            (
                "Review Relay and Storage offline. Press O on #419 to follow the blocker, then Alt+Left to go back.",
                "Changes are disabled. Closing this window discards the session.",
            )
        } else {
            (setup, retry)
        };
        let mut keys = div().flex().flex_col().gap(u(4.)).w_full();
        for (help, shortcut) in self.shortcuts() {
            keys = keys.child(
                bar()
                    .id(help)
                    .role(Role::Paragraph)
                    .aria_label(format!("{help}: {}", shortcut.spoken))
                    .items_start()
                    .child(text(help, l.ink, 13.).flex_1().min_w_0())
                    .child(text(shortcut.shown, l.soft, 13.).flex_none().max_w(relative(0.5))),
            );
        }
        div()
            .id("help-panel")
            .role(Role::Dialog)
            .aria_label("Canopy help")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .bg(rgb(l.bg))
            .text_color(rgb(l.ink))
            .text_size(u(14.))
            .line_height(u(19.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if pressed(&e.keystroke, Area::Help, cx).is_some() {
                    return s.do_it(DeskAction::Help, w, cx);
                }
                let (now, page) = (s.help_scroll.offset(), s.help_scroll.bounds().size.height * 0.9);
                let by = match e.keystroke.key.as_str() {
                    "up" => px(40.),
                    "down" => px(-40.),
                    "pageup" => page,
                    "pagedown" => -page,
                    "home" => -now.y,
                    "end" => -s.help_scroll.max_offset().y - now.y,
                    _ => return,
                };
                s.help_scroll.set_offset(point(now.x, now.y + by));
                cx.notify();
            }))
            .child(
                bar()
                    .w_full()
                    .min_h(u(48.))
                    .flex_none()
                    .px(u(18.))
                    .bg(rgb(l.panel))
                    .child(text("Canopy", l.ink, 16.).font_weight(FontWeight::BOLD))
                    .child(text("Help", l.accent, 14.))
                    .child(div().flex_1())
                    .child(
                        self.btn("close-help", "Close  ×", DeskAction::Help, l.ink, cx)
                            .aria_label("Close help"),
                    ),
            )
            .child(
                div()
                    .id("help-content")
                    .w_full()
                    .max_w(u(720.))
                    .overflow_y_scroll()
                    .track_scroll(&self.help_scroll)
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .p(u(16.))
                            .gap(u(10.))
                            .child(
                                text("Getting started", l.accent, 15.)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                text(setup, l.ink, 14.)
                                    .id("setup")
                                    .role(Role::Paragraph)
                                    .aria_label(setup),
                            )
                            .child(
                                text(retry, l.soft, 13.)
                                    .id("setup-retry")
                                    .role(Role::Paragraph)
                                    .aria_label(retry),
                            )
                            .child(
                                text("Shortcuts", l.accent, 15.)
                                    .id("shortcuts")
                                    .role(Role::Heading)
                                    .aria_label("Shortcuts")
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(keys)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(u(8.))
                                    .bg(rgb(l.panel))
                                    .rounded(u(7.))
                                    .p(u(12.))
                                    .child(
                                        text("Diagnostics preview", l.accent, 14.)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(fields),
                            )
                            .child(
                                text(updates, l.soft, 13.)
                                    .id("updates")
                                    .role(Role::Status)
                                    .aria_label(updates),
                            ),
                    ),
            )
    }
}

#[cfg(all(test, feature = "pilot"))]
#[path = "help_tests.rs"]
mod tests;
