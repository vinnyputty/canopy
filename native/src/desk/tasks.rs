use super::*;

pub(super) struct Tasks {
    pub(super) ids: Vec<Id>,
    pub(super) cursor: Option<usize>,
    list: ListState,
}

impl Tasks {
    pub(super) fn new(page: &Page) -> Self {
        let ids = page.tasks();
        let cursor = ids
            .iter()
            .position(|&id| id == page.selected)
            .or_else(|| (!ids.is_empty()).then_some(0));
        let list = ListState::new(ids.len(), ListAlignment::Top, px(250.));
        if let Some(ix) = cursor {
            list.scroll_to_reveal_item(ix)
        }
        Self { ids, cursor, list }
    }
    pub(super) fn reload(&mut self, old: &Page, fresh: &Page) {
        let selected = self.cursor.map(|ix| self.ids[ix]);
        let mut current = fresh.clone();
        current.root = old.root;
        self.ids = current.tasks();
        self.cursor = selected.and_then(|n| {
            self.ids
                .iter()
                .position(|&id| id == n && old.issue(n).identity == current.issue(n).identity)
        });
        self.list.reset(self.ids.len());
        if let Some(ix) = self.cursor {
            self.list.scroll_to_reveal_item(ix)
        }
    }
}

impl Desk {
    fn task_row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let tasks = self.tasks.as_ref().unwrap();
        let id = tasks.ids[ix];
        let active = tasks.cursor == Some(ix);
        let issue = self.page.issue(id);
        let parents = self.page.ancestors(id).unwrap_or_default();
        let path = if parents.is_empty() {
            "Root issue".into()
        } else {
            parents
                .into_iter()
                .map(|n| self.page.issue(n).title)
                .collect::<Vec<_>>()
                .join("  ›  ")
        };
        let mut owner = issue.who;
        if let Some(priority) = issue.priority {
            owner.push_str(&format!("   ·   {priority} priority"));
        }
        let evidence = if self.trial.is_live() && self.trial.provider() == Provider::Jira {
            "Check Jira link labels for blockers".to_string()
        } else {
            self.page.blockers(id)
        };
        let label = format!(
            "{} {}. {}. {}. {}. {}",
            issue.key, issue.title, path, issue.status, owner, evidence
        );
        let accent = if evidence.starts_with("Blocked by") {
            0xffac79
        } else {
            SOFT
        };
        let line = bar().w_full();
        #[cfg(test)]
        let line = {
            let columns = self.columns.clone();
            line.on_children_prepainted(move |bounds, _, _| {
                columns.borrow_mut().insert(id, bounds);
            })
        };
        div()
            .w_full()
            .id(("task", id))
            .role(Role::ListBoxOption)
            .aria_label(label)
            .aria_selected(active)
            .when(active, |d| d.aria_active_descendant())
            .flex()
            .flex_col()
            .justify_center()
            .h(px(78.))
            .px(px(18.))
            .border_l_2()
            .border_color(rgb(if active { TEAL } else { BG }))
            .bg(rgb(if active { 0x264448 } else { BG }))
            .hover(|d| d.bg(rgb(0x243740)))
            .cursor_pointer()
            .on_click(cx.listener(move |s, _, w, cx| s.do_it(DeskAction::RevealTask(id), w, cx)))
            .child(text(path, SOFT, 12.).truncate())
            .child(
                line.child(
                    text(issue.key, TEAL, 13.)
                        .w(px(if self.trial.connected() { 160. } else { 52. }))
                        .mr(px(8.))
                        .flex_none()
                        .truncate(),
                )
                .child(
                    text(issue.title, INK, 15.)
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(
                    text(issue.status.clone(), color(&issue.status), 13.)
                        .w(px(88.))
                        .flex_none()
                        .truncate(),
                ),
            )
            .child(
                bar()
                    .child(text(owner, SOFT, 12.).truncate())
                    .child(text("·", SOFT, 12.))
                    .child(text(evidence, accent, 12.).truncate()),
            )
            .into_any_element()
    }
    pub(super) fn task_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use DeskAction::*;
        let tasks = self.tasks.as_ref().unwrap();
        let root = self.page.issue(self.page.root);
        let count = tasks.ids.len();
        let partial = self.page.completeness() != Completeness::Complete;
        let mut panel = div()
            .id("tasks")
            .role(Role::Group)
            .aria_label("Next tasks")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_color(rgb(INK))
            .text_size(px(13.))
            .line_height(px(20.))
            .bg(rgb(BG))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let key = e.keystroke.key.as_str();
                let m = e.keystroke.modifiers;
                if m.platform && key == "r" {
                    s.do_it(Refresh, w, cx);
                    return;
                }
                if m.platform || m.control || m.alt {
                    return;
                }
                let Some(tasks) = &mut s.tasks else { return };
                match key {
                    "escape" | "n" => s.do_it(Tasks, w, cx),
                    "enter" => {
                        if let Some(ix) = tasks.cursor {
                            let id = tasks.ids[ix];
                            s.do_it(RevealTask(id), w, cx)
                        }
                    }
                    "up" | "down" | "home" | "end" if !tasks.ids.is_empty() => {
                        let last = tasks.ids.len() - 1;
                        let ix = match key {
                            "home" => 0,
                            "end" => last,
                            "up" => tasks.cursor.map_or(last, |i| i.saturating_sub(1)),
                            _ => tasks.cursor.map_or(0, |i| (i + 1).min(last)),
                        };
                        tasks.cursor = Some(ix);
                        tasks.list.scroll_to_reveal_item(ix);
                        cx.notify();
                    }
                    _ => {}
                }
            }))
            .child(
                bar()
                    .h(px(54.))
                    .px(px(18.))
                    .flex_none()
                    .bg(rgb(PANEL))
                    .child(text("Next tasks", INK, 17.).font_weight(FontWeight::BOLD))
                    .child(
                        text(
                            format!("{}   ·   {count} unfinished", root.title),
                            SOFT,
                            13.,
                        )
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                    )
                    .when(self.trial.connected(), |d| {
                        d.child(self.btn("refresh-tasks", "Refresh", Refresh, TEAL, cx))
                    })
                    .child(
                        self.btn("leave-tasks", "Back  ×", Tasks, INK, cx)
                            .aria_label("Return to previous view"),
                    ),
            );
        let warning = if let Some(reason) = self.trial.stale {
            Some(format!("Showing previous results. {reason}"))
        } else if partial {
            Some("Incomplete results. Some issues or blockers are unavailable.".into())
        } else if count > 0 && tasks.cursor.is_none() {
            Some("Task unavailable. Use the arrow keys to select another issue.".into())
        } else {
            None
        };
        if let Some(message) = warning {
            panel = panel.child(
                text(message.clone(), 0xffac79, 13.)
                    .id("task-warning")
                    .role(Role::Status)
                    .aria_label(message)
                    .px(px(18.))
                    .py(px(6.)),
            );
        }
        if count == 0 {
            let message = if partial {
                "No unfinished issues in the available data"
            } else {
                "No unfinished issues"
            };
            panel = panel.child(
                text(message, SOFT, 14.)
                    .id("no-tasks")
                    .role(Role::Status)
                    .aria_label(message)
                    .p_6()
                    .flex_1(),
            );
        } else {
            let view = cx.entity();
            panel = panel.child(
                div()
                    .w_full()
                    .id("task-list")
                    .role(Role::ListBox)
                    .aria_label("Next tasks")
                    .flex_1()
                    .min_h_0()
                    .child(
                        list(tasks.list.clone(), move |ix, _, cx| {
                            view.update(cx, |s, cx| s.task_row(ix, cx))
                        })
                        .size_full(),
                    ),
            );
        }
        panel.child(
            bar()
                .flex_none()
                .h(px(36.))
                .px(px(18.))
                .bg(rgb(PANEL))
                .child(text(
                    "↑ ↓  Select       ↵  Show in outline       Esc  Return",
                    SOFT,
                    12.,
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{ALL, Completeness, Issue, Page, Tasks};
    #[test]
    fn refreshing_preserves_only_the_same_task() {
        let page = Page::new(419);
        let mut tasks = Tasks::new(&page);
        let mut issues = ALL.to_vec();
        issues.iter_mut().find(|i| i.id == 417).unwrap().done = Some(false);
        let refreshed =
            |issues: &[Issue]| Page::from_issues(issues, &[], Completeness::Complete, 400).unwrap();
        tasks.reload(&page, &refreshed(&issues));
        assert_eq!(tasks.cursor, Some(3));
        assert_eq!(tasks.ids[3], 419);
        issues
            .iter_mut()
            .find(|i| i.id == 419)
            .unwrap()
            .identity
            .native_id = "replacement".into();
        tasks.reload(&page, &refreshed(&issues));
        assert_eq!(tasks.cursor, None);
        let mut tasks = Tasks::new(&page);
        issues.retain(|i| i.id != 419);
        tasks.reload(&page, &refreshed(&issues));
        assert_eq!(tasks.cursor, None);
        assert!(!tasks.ids.contains(&423));
    }
}
