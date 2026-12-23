use super::*;
use crate::settings::Spacing;

pub(super) struct Tasks {
    pub(super) ids: Vec<Id>,
    pub(super) cursor: Option<usize>,
    pub(super) list: ListState,
    focus: FocusHandle,
}

impl Tasks {
    pub(super) fn new(page: &Page, focus: FocusHandle) -> Self {
        let ids = page.tasks();
        let cursor = ids
            .iter()
            .position(|&id| id == page.selected)
            .or_else(|| (!ids.is_empty()).then_some(0));
        let list = ListState::new(ids.len(), ListAlignment::Top, px(250.));
        let mut tasks = Self {
            ids,
            cursor: None,
            list,
            focus,
        };
        if let Some(ix) = cursor {
            tasks.select(ix)
        }
        tasks
    }
    /// The list keeps rendering an off-screen item that holds the focused handle,
    /// so the selected row carries the panel's.
    fn select(&mut self, ix: usize) {
        self.list.scroll_to_reveal_item(ix);
        let top = self.list.logical_scroll_top();
        if let Some(old) = self.cursor.replace(ix) {
            self.list.splice(old..old + 1, 1);
        }
        self.list
            .splice_focusable(ix..ix + 1, [Some(self.focus.clone())]);
        self.list.scroll_to(top);
    }
    pub(super) fn remeasure(&self) {
        self.list.remeasure();
    }
    pub(super) fn reload(&mut self, old: &Page, fresh: &Page) {
        let selected = self.cursor.map(|ix| self.ids[ix]);
        let mut current = fresh.clone();
        current.root = old.root;
        self.ids = current.tasks();
        self.cursor = None;
        let cursor = selected.and_then(|n| {
            self.ids
                .iter()
                .position(|&id| id == n && old.issue(n).identity == current.issue(n).identity)
        });
        self.list.reset(self.ids.len());
        if let Some(ix) = cursor {
            self.select(ix)
        }
    }
}

impl Desk {
    fn task_row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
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
            l.warning
        } else {
            l.soft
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
            .h(u(match l.spacing {
                Spacing::Compact => 66.,
                Spacing::Comfortable => 78.,
            }))
            .px(u(18.))
            .border_l_2()
            .border_color(rgb(if active { l.accent } else { l.bg }))
            .bg(rgb(if active { l.selected } else { l.bg }))
            .hover(|d| d.bg(rgb(l.hover)))
            .cursor_pointer()
            .on_click(cx.listener(move |s, _, w, cx| s.do_it(DeskAction::RevealTask(id), w, cx)))
            .child(text(path, l.soft, 12.).truncate())
            .child(
                line.child(
                    text(issue.key, l.accent, 13.)
                        .w(px(if self.trial.connected() { 160. } else { 52. }))
                        .mr(u(8.))
                        .flex_none()
                        .truncate(),
                )
                .child(
                    text(issue.title, l.ink, l.title() + 2.)
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(
                    text(issue.status.clone(), l.status(&issue.status), 13.)
                        .w(u(88.))
                        .flex_none()
                        .truncate(),
                ),
            )
            .child(
                bar()
                    .child(text(owner, l.soft, 12.).truncate())
                    .child(text("·", l.soft, 12.))
                    .child(text(evidence, accent, 12.).truncate()),
            )
            .into_any_element()
    }
    pub(super) fn task_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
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
            .text_color(rgb(l.ink))
            .text_size(u(13.))
            .line_height(u(20.))
            .bg(rgb(l.bg))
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
                        tasks.select(ix);
                        cx.notify();
                    }
                    _ => {}
                }
            }))
            .child(
                bar()
                    .min_h(u(54.))
                    .px(u(18.))
                    .flex_none()
                    .bg(rgb(l.panel))
                    .child(text("Next tasks", l.ink, 17.).font_weight(FontWeight::BOLD))
                    .child(
                        text(
                            format!("{}   ·   {count} unfinished", root.title),
                            l.soft,
                            13.,
                        )
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                    )
                    .when(self.trial.connected(), |d| {
                        d.child(self.btn("refresh-tasks", "Refresh", Refresh, l.accent, cx))
                    })
                    .child(
                        self.btn("leave-tasks", "Back  ×", Tasks, l.ink, cx)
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
                text(message.clone(), l.warning, 13.)
                    .id("task-warning")
                    .role(Role::Status)
                    .aria_label(message)
                    .px(u(18.))
                    .py(u(6.)),
            );
        }
        if count == 0 {
            let message = if partial {
                "No unfinished issues in the available data"
            } else {
                "No unfinished issues"
            };
            panel = panel.child(
                text(message, l.soft, 14.)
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
                    .aria_label("Unfinished issues")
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
                .min_h(u(36.))
                .px(u(18.))
                .bg(rgb(l.panel))
                .child(text(
                    "↑ ↓  Select       ↵  Show in outline       Esc  Return",
                    l.soft,
                    12.,
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{ALL, Completeness, Desk, Issue, Page, Tasks};
    use gpui_kit::{AppContext, TestAppContext, VisualTestContext, base, px, size};
    #[gpui_kit::test]
    fn selected_task_keeps_accessibility_focus_off_screen(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut desk = None;
        let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
            let view = cx.new(|cx| Desk::new(w, cx));
            desk = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let desk = desk.unwrap();
        let mut v = VisualTestContext::from_window(window.into(), cx);
        v.simulate_accessibility_activation();
        let focused = |v: &mut VisualTestContext| {
            v.run_until_parked();
            let tree: serde_json::Value = v.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
                serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap()
            });
            let id = tree["active_descendant_focus"]
                .as_str()
                .expect("the selected task lost focus");
            tree["nodes"][id]["aria"]["label"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        v.simulate_keystrokes("n home");
        let first = focused(&mut v);
        v.simulate_keystrokes("down");
        let second = focused(&mut v);
        assert_ne!(first, second);
        let scroll = |v: &mut VisualTestContext, by: f32| {
            v.update(|_, cx| {
                let list = &desk.read(cx).tasks.as_ref().unwrap().list;
                list.scroll_by(px(by));
                list.logical_scroll_top()
            })
        };
        let top = scroll(&mut v, 400.);
        assert!(top.item_ix > 2);
        assert_eq!(focused(&mut v), second);
        v.simulate_keystrokes("up");
        assert_eq!(focused(&mut v), first);
        v.update(|_, cx| {
            let top = desk.read(cx).tasks.as_ref().unwrap().list.logical_scroll_top();
            assert_eq!(top.item_ix, 0);
        });
        v.simulate_keystrokes("end");
        let last = focused(&mut v);
        assert!(![first, second].contains(&last));
        scroll(&mut v, -10_000.);
        assert_eq!(focused(&mut v), last);
        v.simulate_keystrokes("home down");
        let selected = focused(&mut v);
        scroll(&mut v, 78. + 30.);
        focused(&mut v);
        let before = scroll(&mut v, 0.);
        assert_eq!((before.item_ix, before.offset_in_item), (1, px(30.)));
        v.simulate_keystrokes("down");
        assert_ne!(focused(&mut v), selected);
        assert_eq!(scroll(&mut v, 0.), before);
    }
    #[gpui_kit::test]
    fn refreshing_preserves_only_the_same_task(cx: &mut TestAppContext) {
        let focus = cx.update(|cx| cx.focus_handle());
        let page = Page::new(419);
        let mut tasks = Tasks::new(&page, focus.clone());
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
        let mut tasks = Tasks::new(&page, focus);
        issues.retain(|i| i.id != 419);
        tasks.reload(&page, &refreshed(&issues));
        assert_eq!(tasks.cursor, None);
        assert!(!tasks.ids.contains(&423));
    }
}
