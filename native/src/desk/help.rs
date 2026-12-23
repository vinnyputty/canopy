use super::*;

const UPDATES: &str = "Updates unavailable in this offline study.";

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
    pub(super) fn help_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let updates = if self.trial.is_live() {
            "Updates unavailable in this pilot."
        } else {
            UPDATES
        };
        let session = if self.trial.is_live() {
            "Live pilot"
        } else if !self.trial.connected() {
            "Local sample"
        } else {
            match self.trial.provider() {
                Provider::Github => "GitHub trial",
                Provider::Jira => "Jira trial",
            }
        };
        let mut fields = div().flex().flex_col().gap(px(4.)).w_full();
        for (label, value) in diagnostics(session) {
            fields = fields.child(
                bar()
                    .id(label)
                    .role(Role::Paragraph)
                    .aria_label(format!("{label}: {value}"))
                    .child(text(label, SOFT, 13.).w(px(88.)))
                    .child(text(value, INK, 13.)),
            );
        }
        let setup = "Explore Relay and Storage without an account. Choose GitHub trial or Jira trial, then Connect. Disconnect restores the sample.";
        let retry = "If setup fails, choose the trial again and retry. Trial edits last until disconnect or quit.";
        let (setup, retry) = if self.trial.is_live() {
            (
                "Press / to search, F to filter, T to sort and D to hide done issues. R clears all but the sort. Escape returns to the tree. Enter toggles details. O follows a link or reveals a search result. Alt+Left goes back.",
                "P pins or unpins this root. B lists pinned and recent roots and the last closed tab. Refresh reads the active tree. Return to Accounts to switch accounts. Only saved accounts can resume a workspace.",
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
        div()
            .id("help-panel")
            .role(Role::Dialog)
            .aria_label("Canopy Study help")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .bg(rgb(BG))
            .text_color(rgb(INK))
            .text_size(px(14.))
            .line_height(px(19.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if matches!(e.keystroke.key.as_str(), "escape" | "f1" | "h") {
                    s.do_it(DeskAction::Help, w, cx)
                }
            }))
            .child(
                bar()
                    .w_full()
                    .h(px(48.))
                    .flex_none()
                    .px(px(18.))
                    .bg(rgb(PANEL))
                    .child(text("Canopy Study", INK, 16.).font_weight(FontWeight::BOLD))
                    .child(text("Help", TEAL, 14.))
                    .child(div().flex_1())
                    .child(
                        self.btn("close-help", "Close  ×", DeskAction::Help, INK, cx)
                            .aria_label("Close help"),
                    ),
            )
            .child(
                div()
                    .id("help-content")
                    .w_full()
                    .max_w(px(720.))
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .p(px(16.))
                            .gap(px(10.))
                            .child(
                                text("Getting started", TEAL, 15.)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                text(setup, INK, 14.)
                                    .id("setup")
                                    .role(Role::Paragraph)
                                    .aria_label(setup),
                            )
                            .child(
                                text(retry, SOFT, 13.)
                                    .id("setup-retry")
                                    .role(Role::Paragraph)
                                    .aria_label(retry),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .bg(rgb(PANEL))
                                    .rounded(px(7.))
                                    .p(px(12.))
                                    .child(
                                        text("Diagnostics preview", TEAL, 14.)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(fields),
                            )
                            .child(
                                text(updates, SOFT, 13.)
                                    .id("updates")
                                    .role(Role::Status)
                                    .aria_label(updates),
                            ),
                    ),
            )
    }
}
