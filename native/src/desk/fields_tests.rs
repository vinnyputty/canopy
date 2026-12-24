//! Changing fields in the offline sample.

use super::{super::edit::Fault, *};
use crate::fields::{Priority, Status};
use gpui_kit::{
    Entity, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext, base, px, size,
};
use std::prelude::v1::test;

fn person(id: &str) -> Person {
    Person { id: id.to_lowercase(), name: id.into() }
}

/// What someone else saves in the sample at the same moment.
pub(super) fn someone_elses(field: Facet) -> Current {
    match field {
        Facet::Status => Current::Status(Status {
            id: "waiting".into(),
            name: "Waiting".into(),
            done: false,
        }),
        Facet::Priority => Current::Priority(Some(Priority {
            id: "urgent".into(),
            name: "Urgent".into(),
        })),
        Facet::Assignee => Current::Assignees(vec![person("Zoe")]),
        Facet::Label => Current::Labels(vec!["theirs".into()]),
    }
}

pub(in crate::desk) struct Sample {
    desk: Entity<Desk>,
    pub(in crate::desk) v: VisualTestContext,
}

impl Sample {
    /// Opens one of the trials, with #419 selected.
    pub(in crate::desk) fn new(cx: &mut TestAppContext, provider: Provider) -> Self {
        cx.update(gpui_kit::init);
        let mut desk = None;
        let window = cx.open_window(size(px(640.), px(380.)), |w, cx| {
            let view = cx.new(|cx| Desk::new(w, cx));
            desk = Some(view.clone());
            base::Root::new(view, w, cx)
        });
        let mut v = VisualTestContext::from_window(window.into(), cx);
        v.simulate_accessibility_activation();
        v.update(|w, _| w.activate_window());
        let mut sample = Self { desk: desk.unwrap(), v };
        sample.press(match provider {
            Provider::Github => "secondary-shift-g enter",
            Provider::Jira => "secondary-shift-j enter",
        });
        sample
    }
    /// The same, after editing was turned on.
    pub(in crate::desk) fn enabled(cx: &mut TestAppContext, provider: Provider) -> Self {
        let mut sample = Self::new(cx, provider);
        sample.desk(|s, _, _| s.trial.edits.enabled = true);
        sample
    }
    pub(in crate::desk) fn desk<R>(
        &mut self,
        act: impl FnOnce(&mut Desk, &mut Window, &mut Context<Desk>) -> R,
    ) -> R {
        let desk = self.desk.clone();
        self.v.update(|w, cx| desk.update(cx, |s, cx| act(s, w, cx)))
    }
    pub(in crate::desk) fn press(&mut self, keys: &str) -> String {
        for key in keys.split(' ') {
            self.v.simulate_keystrokes(key);
            let keystroke = Keystroke { key: key.into(), ..Default::default() };
            self.v.simulate_event(KeyUpEvent { keystroke });
            self.said();
        }
        self.said()
    }
    /// Everything assistive technology is told.
    pub(in crate::desk) fn said(&mut self) -> String {
        self.v.run_until_parked();
        self.v.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            w.debug_a11y_tree_json().unwrap()
        })
    }
    fn ask(&mut self, ask: Ask) -> String {
        self.desk(|s, w, cx| s.edit_action(Action::Pick(ask), w, cx));
        self.said()
    }
    fn choose(&mut self, mark: &str) -> String {
        self.desk(|s, w, cx| s.choose_item(mark, w, cx));
        self.said()
    }
    pub(in crate::desk) fn act(&mut self, action: Action) -> String {
        self.desk(|s, w, cx| s.edit_action(action, w, cx));
        self.said()
    }
    pub(in crate::desk) fn issue(&mut self) -> Issue {
        self.desk(|s, _, _| s.page.issue(419))
    }
    fn assign(&mut self, people: Vec<Person>) {
        let key = (self.issue().identity, Facet::Assignee);
        self.desk(|s, _, _| s.trial.edits.fields.insert(key, Current::Assignees(people)));
    }
    pub(in crate::desk) fn fault(&mut self, fault: Fault) {
        self.desk(|s, _, _| s.trial.edits.fault = fault);
    }
    pub(in crate::desk) fn writes(&mut self) -> usize {
        self.desk(|s, _, _| std::mem::take(&mut s.trial.edits.writes))
    }
    pub(in crate::desk) fn is_open(&mut self) -> bool {
        self.desk(|s, _, _| s.editor.is_some())
    }
    pub(in crate::desk) fn offered(&mut self, command: Command) -> Option<Option<&'static str>> {
        self.desk(|s, _, _| s.plan(command).map(|plan| plan.blocked))
    }
}

const COMMANDS: [Command; 7] = [
    Command::ChangeStatus,
    Command::ChangePriority,
    Command::ChangeAssignee,
    Command::ChangeLabels,
    Command::AssignToMe,
    Command::CloseIssue,
    Command::ReopenIssue,
];

/// Every field, the row to choose, and what the issue shows then.
const CASES: [(Provider, Facet, &str, &str); 7] = [
    (Provider::Github, Facet::Status, "closed", "Closed"),
    (Provider::Github, Facet::Assignee, "sample-user", "sample-user"),
    (Provider::Github, Facet::Label, "docs", "docs"),
    (Provider::Jira, Facet::Status, "done/skip", "Done"),
    (Provider::Jira, Facet::Priority, "low", "Low"),
    (Provider::Jira, Facet::Assignee, "sample user", "Sample User"),
    (Provider::Jira, Facet::Label, "docs", "docs"),
];

#[gpui_kit::test]
fn each_field_is_saved_and_shown_everywhere(cx: &mut TestAppContext) {
    for (provider, field, mark, words) in CASES {
        let mut app = Sample::enabled(cx, provider);
        let before = shown(&app.issue(), field);
        // Back and Forward keep trees of their own.
        app.desk(|s, w, cx| {
            s.do_it(DeskAction::Tab(500), w, cx);
            s.do_it(DeskAction::Tab(400), w, cx);
        });
        app.desk(|s, w, cx| s.do_it(DeskAction::Move(419), w, cx));
        app.ask(Ask::Change(field));
        if field == Facet::Assignee {
            app.desk(|s, w, cx| s.find_choice(mark.to_owned(), w, cx));
        }
        assert!(app.is_open());
        app.choose(mark);
        if field == Facet::Label {
            assert_eq!(shown(&app.issue(), field), before, "{field:?}");
            app.act(Action::Save);
        }
        let said = app.said();
        assert!(!app.is_open(), "{provider:?} {field:?} {said}");
        assert!(said.contains("Saved in this sample"));
        assert_eq!(app.writes(), 1);
        let now = |app: &mut Sample| {
            let words = shown(&app.issue(), field);
            words.split(", ").last().unwrap().to_owned()
        };
        assert_eq!(now(&mut app), words, "{provider:?} {field:?}");
        app.desk(|s, _, _| {
            let views = s.history.iter().chain(&s.forward).chain(s.saved.values());
            for view in views {
                assert_eq!(shown(&view.page.issue(419), field), shown(&s.page.issue(419), field));
                assert!(view.page.shares_data(&s.page));
            }
            assert!(s.history.len() > 1);
        });
        // It outlives a refresh, but not the end of the trial.
        app.press("secondary-r");
        assert_eq!(now(&mut app), words, "{provider:?} {field:?}");
        // What the issue has already is not sent again.
        app.ask(Ask::Change(field));
        if field == Facet::Label {
            app.act(Action::Save);
        } else {
            let mark = app.desk(|s, w, cx| {
                s.find_choice(words.to_owned(), w, cx);
                let items = s.pick().unwrap().items();
                items.into_iter().find(|item| item.on).unwrap().mark
            });
            app.choose(&mark);
        }
        assert!(!app.is_open());
        assert_eq!(app.writes(), 0);
        app.desk(|s, w, cx| {
            s.do_it(DeskAction::Disconnect, w, cx);
            assert!(s.trial.edits.fields.is_empty());
        });
    }
}

#[gpui_kit::test]
fn failed_saves_say_so_and_can_be_repaired(cx: &mut TestAppContext) {
    for (provider, field, mark, _) in CASES {
        let open = |app: &mut Sample| {
            app.ask(Ask::Change(field));
            if field == Facet::Assignee {
                app.desk(|s, w, cx| s.find_choice(mark.to_owned(), w, cx));
            }
            app.choose(mark);
            if field == Facet::Label { app.act(Action::Save) } else { app.said() }
        };
        let case = format!("{provider:?} {field:?}");

        let mut app = Sample::enabled(cx, provider);
        let before = app.issue();
        app.fault(Fault::Denied);
        let said = open(&mut app);
        assert!(said.contains("Edit access unavailable. Cancel and reconnect."), "{case}");
        assert_eq!(app.writes(), 0, "{case}");
        app.act(Action::Cancel);
        app.act(Action::Discard);
        assert_eq!(app.issue(), before);

        app.fault(Fault::TimeoutBefore);
        let said = open(&mut app);
        assert!(said.contains("Change was not saved. You can retry."), "{case} {said}");
        assert!(said.contains("Retry"));
        assert_eq!((app.writes(), app.issue()), (1, before.clone()), "{case}");
        app.fault(Fault::None);
        assert!(app.press("enter").contains("Saved in this sample"), "{case}");
        assert_eq!(app.writes(), 1, "{case}");

        let mut app = Sample::enabled(cx, provider);
        app.fault(Fault::TimeoutAfter);
        assert!(open(&mut app).contains("Saved in this sample"), "{case}");
        assert_eq!(app.writes(), 1, "{case}");

        let mut app = Sample::enabled(cx, provider);
        app.fault(Fault::Concurrent);
        let said = open(&mut app);
        let theirs = someone_elses(field).words();
        assert!(said.contains(&format!("Current value: {theirs}")), "{case} {said}");
        assert!(said.contains(&format!("Now: {theirs}")), "{case}");
        // The tree catches up once the card closes.
        assert_eq!(app.issue(), before);
        app.act(Action::Cancel);
        app.act(Action::Discard);
        assert!(!app.is_open(), "{case}");
        assert_eq!(shown(&app.issue(), field), theirs, "{case}");

        let mut app = Sample::enabled(cx, provider);
        app.fault(Fault::Unreadable);
        let said = open(&mut app);
        assert!(said.contains("Save unconfirmed. Check before retrying."), "{case} {said}");
        assert_eq!((app.writes(), app.issue()), (1, before.clone()), "{case}");
        // Nothing is sent again before it was checked, and no other choice can be made.
        app.act(Action::Save);
        app.choose(mark);
        app.act(Action::Check);
        // Not even while the issue can't be edited is it taken for refused.
        app.fault(Fault::None);
        app.desk(|s, _, _| s.trial.stale = Some("Stale"));
        let said = app.act(Action::Check);
        let told = "Save unconfirmed, and Canopy can't check it right now. \
            Editing is off until this tree updates. Try Check again later, or look at the issue in";
        assert!(said.contains(told), "{case} {said}");
        app.desk(|s, _, _| s.trial.stale = None);
        app.fault(Fault::Unreadable);
        assert!(app.said().contains("Save unconfirmed. Check before retrying."), "{case}");
        assert!(app.is_open());
        assert_eq!(app.writes(), 0, "{case}");
        app.act(Action::Cancel);
        assert!(app.said().contains("so it may or may not have arrived."), "{case}");
        app.act(Action::Keep);
        app.fault(Fault::None);
        assert!(app.press("enter").contains("Saved in this sample"), "{case}");
        assert_eq!(app.writes(), 0, "{case}");
    }
}

#[gpui_kit::test]
fn a_list_that_fails_says_so_in_place(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Jira);
    app.fault(Fault::Unlisted);
    let said = app.ask(Ask::Change(Facet::Status));
    assert!(said.contains("Provider unavailable. Check your network and retry."));
    assert!(!said.contains("ListBoxOption") && said.contains("Now: Blocked"));
    app.fault(Fault::None);
    // Tab reaches the button that asks again.
    let said = app.press("tab enter");
    assert!(said.contains("ListBoxOption") && !said.contains("Provider unavailable."));
    assert!(app.press("escape").contains("Issue outline"));
}

#[gpui_kit::test]
fn a_jira_status_says_how_it_is_reached(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Jira);
    let said = app.ask(Ask::Change(Facet::Status));
    for row in [
        "\"Blocked, on\"",
        "\"Open\"",
        "\"Done, Finish\"",
        "\"Done, Skip\"",
        "\"Duplicate, unavailable. Needs more information. Open in Jira.\"",
    ] {
        assert!(said.contains(row), "{row} {said}");
    }
    let said = app.press("enter end enter");
    let told = "Duplicate isn’t available here. Needs more information. Open in Jira.";
    assert!(said.contains(told));
    assert!(app.is_open());
    assert_eq!(app.writes(), 0);
    // A step is found by its own name too.
    app.press("escape");
    app.ask(Ask::Change(Facet::Status));
    let said = app.press("s k i p");
    assert!(said.contains("1 result") && said.contains("Done, Skip"));
    let said = app.press("z");
    assert!(said.contains("Nothing matches “skipz”."));
    assert!(app.press("backspace enter enter").contains("Saved in this sample"));
    assert_eq!(app.issue().done, Some(true));
}

#[gpui_kit::test]
fn permission_comes_first_and_the_list_follows(cx: &mut TestAppContext) {
    let mut app = Sample::new(cx, Provider::Github);
    let asked = app.ask(Ask::Change(Facet::Label));
    assert!(asked.contains("Enable sample edits?"));
    app.press("escape");
    assert!(!app.is_open());
    app.ask(Ask::Change(Facet::Label));
    let said = app.press("enter");
    assert!(said.contains("Change labels   ·   team/relay#419   ·   Offline sample"), "{said}");
    app.press("escape");
    app.ask(Ask::Change(Facet::Status));
    assert_eq!(app.desk(|s, _, _| s.pick().unwrap().items().len()), 2);
    app.press("escape");
    // It is asked once.
    app.ask(Ask::Close);
    assert_eq!(app.issue().status, "Closed");
}

#[gpui_kit::test]
fn permission_says_what_it_does_at_once(cx: &mut TestAppContext) {
    use Provider::{Github, Jira};
    let mine = "is assigned to sample-user.";
    let hers = "is assigned to Sample User instead of Zoe.";
    for (provider, ask, assigned, button, next) in [
        (Github, Ask::Close, vec![], "Enable and close", "is closed."),
        (Github, Ask::Reopen, vec![], "Enable and reopen", "is reopened."),
        (Github, Ask::AssignToMe, vec![], "Enable and assign", mine),
        (Jira, Ask::AssignToMe, vec![person("Zoe")], "Enable and assign", hers),
    ] {
        let mut app = Sample::new(cx, provider);
        if ask == Ask::Reopen {
            app.desk(|s, _, _| s.trial.edits.enabled = true);
            app.ask(Ask::Close);
            app.desk(|s, _, _| s.trial.edits.enabled = false);
            app.writes();
        }
        let before = app.issue();
        app.assign(assigned);
        let said = app.ask(ask);
        assert!(said.contains(&format!("\"Then {} {next}\"", before.key)), "{ask:?} {said}");
        assert!(said.contains(&format!("\"{button}\"")), "{ask:?}");
        assert!(said.contains("Only this sample changes."));
        app.press("escape");
        assert_eq!((app.issue(), app.writes()), (before, 0));
        app.ask(ask);
        assert!(app.press("enter").contains("Saved in this sample"), "{ask:?}");
        assert_eq!(app.writes(), 1);
    }
    for action in [Action::Open, Action::Pick(Ask::Change(Facet::Assignee))] {
        let said = Sample::new(cx, Provider::Github).act(action);
        assert!(said.contains("\"Enable\"") && !said.contains("\"Then "));
    }
}

#[gpui_kit::test]
fn labels_are_saved_together(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Github);
    let before = app.issue().labels;
    app.ask(Ask::Change(Facet::Label));
    let first = app.desk(|s, _, _| s.pick().unwrap().items()[0].mark.clone());
    assert_eq!(first, before[0]);
    // Down and Space, without the mouse.
    let said = app.press("down space");
    assert!(said.contains("\"toggled\":\"False\"") || said.contains("False"));
    app.choose("customer");
    let said = app.said();
    assert!(said.contains("New: ") && said.contains("customer, on"));
    assert_eq!(app.writes(), 0);
    // Choosing it again takes it back.
    app.choose("customer");
    app.choose(&first);
    assert!(!app.said().contains("New: "));
    app.choose("customer");
    app.press("escape");
    assert!(app.said().contains("Your unsaved change will be lost."));
    app.press("escape");
    assert!(app.is_open());
    app.press("escape enter");
    assert!(!app.is_open());
    assert_eq!((app.issue().labels, app.writes()), (before.clone(), 0));

    app.ask(Ask::Change(Facet::Label));
    app.choose(&first);
    app.choose("customer");
    // Save is a button that Tab reaches.
    let said = app.press("shift-tab enter");
    assert!(said.contains("Saved in this sample"), "{said}");
    let mut wanted = before;
    wanted.remove(0);
    wanted.push("customer".into());
    assert_eq!((app.issue().labels, app.writes()), (wanted, 1));
}

#[gpui_kit::test]
fn a_long_list_comes_in_parts(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Jira);
    app.ask(Ask::Change(Facet::Label));
    let count = |app: &mut Sample| app.desk(|s, _, _| s.pick().unwrap().choices.len());
    assert_eq!(count(&mut app), 5);
    assert!(app.said().contains("Show more"));
    app.press("tab enter");
    let all = count(&mut app);
    assert!(all > 5 && all <= 10);
    // Down goes on with the first new one.
    app.press("down");
    app.desk(|s, w, _| {
        let pick = s.pick().unwrap();
        assert!(pick.list.is_focused(w));
        let items = pick.items();
        let at = items.iter().position(|item| Some(&item.mark) == pick.chosen.as_ref());
        assert_eq!(at, Some(items.len() - (all - 5)));
    });
    assert!(!app.said().contains("Show more"));
    // A new search starts over.
    app.desk(|s, w, cx| s.find_choice("DOC".into(), w, cx));
    assert_eq!(count(&mut app), 1);
    app.press("escape");
    app.ask(Ask::Change(Facet::Assignee));

    // So many rows at once would be slow to draw.
    app.desk(|s, _, _| {
        let pick = s.pick().unwrap();
        pick.choices = (0..ROOM * 2 + 1)
            .map(|n| Offered {
                id: n.to_string(),
                name: format!("Mira {n}"),
                done: None,
                transition: None,
            })
            .collect();
    });
    let rows = |app: &mut Sample| app.said().matches("ListBoxOption").count();
    assert_eq!(rows(&mut app), ROOM);
    app.press("down end");
    app.desk(|s, _, _| {
        let scroll = &s.pick().unwrap().scroll;
        assert!(scroll.max_offset().y > px(0.));
        assert_eq!(scroll.offset().y, -scroll.max_offset().y);
    });
    app.desk(|s, w, cx| s.show_more(w, cx));
    assert_eq!(rows(&mut app), ROOM * 2);
}

#[gpui_kit::test]
fn commands_fit_the_selected_issue(cx: &mut TestAppContext) {
    let free = Some(None);
    let offers = |app: &mut Sample| COMMANDS.map(|command| app.offered(command));
    let mut app = Sample::new(cx, Provider::Github);
    assert_eq!(offers(&mut app), [free, None, free, free, free, free, None]);
    app.desk(|s, _, _| s.trial.edits.enabled = true);
    app.ask(Ask::AssignToMe);
    app.ask(Ask::Close);
    assert_eq!(app.issue().who, "sample-user");
    assert_eq!(offers(&mut app), [free, None, free, free, None, None, free]);
    app.ask(Ask::Reopen);
    assert_eq!((app.issue().status.as_str(), app.writes()), ("Open", 3));

    // Nobody is removed from an issue with several people.
    let two = Current::Assignees(vec![person("Ada"), person("Bo")]);
    app.desk(|s, _, cx| {
        let identity = s.page.issue(419).identity;
        s.trial.edits.fields.insert((identity.clone(), Facet::Assignee), two.clone());
        s.show_change(&identity, &two, cx);
    });
    assert_eq!(app.offered(Command::AssignToMe), Some(Some(SEVERAL)));
    app.ask(Ask::AssignToMe);
    assert!(!app.is_open());
    let said = app.ask(Ask::Change(Facet::Assignee));
    assert!(said.contains(SEVERAL) && said.contains("Now: Ada, Bo"));
    assert!(!said.contains("ListBoxOption"));
    app.press("escape");
    assert!(!app.is_open());
    assert_eq!(app.writes(), 0);

    let stale = "Editing is off until this tree updates.";
    app.desk(|s, _, _| s.trial.stale = Some("Stale"));
    assert_eq!(app.offered(Command::ChangeStatus), Some(Some(stale)));
    app.ask(Ask::Change(Facet::Status));
    assert!(!app.is_open());
    // The same if that happens while the list is open.
    app.desk(|s, _, _| s.trial.stale = None);
    app.ask(Ask::Change(Facet::Status));
    app.desk(|s, _, _| s.trial.stale = Some("Stale"));
    assert!(app.choose("closed").contains("Edit access unavailable. Cancel and reconnect."));
    assert_eq!((app.issue().status.as_str(), app.writes()), ("Open", 0));
    app.act(Action::Cancel);
    app.desk(|s, w, cx| {
        s.trial.stale = None;
        let linked = s.page.links_for(419)[0].0;
        s.do_it(DeskAction::Move(linked), w, cx);
    });
    let elsewhere = "The selected issue can’t be edited here.";
    assert_eq!(app.offered(Command::ChangeLabels), Some(Some(elsewhere)));
    assert!(!app.said().contains("Change status"));

    let mut app = Sample::new(cx, Provider::Jira);
    assert_eq!(offers(&mut app), [free, free, free, free, free, None, None]);
    app.press("secondary-shift-j");
    assert_eq!(offers(&mut app), [None; 7]);
    assert!(!app.said().contains("Change status"));
}

#[gpui_kit::test]
fn the_details_have_a_button_for_each_field(cx: &mut TestAppContext) {
    for (provider, names) in [
        (Provider::Github, &["Change status", "Change assignee", "Change labels"][..]),
        (
            Provider::Jira,
            &["Change status", "Change priority", "Change assignee", "Change labels"],
        ),
    ] {
        let mut app = Sample::enabled(cx, provider);
        app.desk(|s, w, cx| {
            if s.page.opened != Some(419) {
                s.do_it(DeskAction::Toggle(419), w, cx)
            }
        });
        let said = app.said();
        assert_eq!(said.matches("Labels: ").count(), 1);
        for name in names {
            assert!(said.contains(&format!("\"{name}\"")), "{name}");
        }
        assert_eq!(said.contains("Change priority"), provider == Provider::Jira);
        app.desk(|s, w, cx| {
            let ask = Ask::Change(Facet::Status);
            s.do_it(DeskAction::Edit(Action::Pick(ask)), w, cx);
        });
        assert!(app.is_open());
    }
}

#[gpui_kit::test]
fn closing_asks_about_what_was_chosen_but_not_saved(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Github);
    app.ask(Ask::Change(Facet::Label));
    assert!(app.desk(|s, w, cx| s.request_close(w, cx)));
    app.choose("docs");
    app.act(Action::Discard);
    assert!(app.is_open());
    app.desk(|s, w, cx| {
        s.hold_saving(true);
        assert!(!s.request_close(w, cx));
        s.edit_action(Action::Cancel, w, cx);
        s.edit_action(Action::Save, w, cx);
        s.choose_item("bug", w, cx);
        s.hold_saving(false);
        assert!(!s.pick().unwrap().discard);
    });
    assert_eq!(app.writes(), 0);
    assert!(!app.desk(|s, w, cx| s.request_close(w, cx)));
    assert!(app.said().contains("Discard changes and close?"));
    // Nothing in the list works behind the question.
    app.choose("customer");
    app.act(Action::Save);
    assert_eq!(app.writes(), 0);
    app.desk(|s, _, _| assert!(!s.pick().unwrap().added.contains(&"customer".into())));
    app.press("escape");
    app.press("escape");
    assert!(app.said().contains("Discard changes?"));
    app.press("enter");
    assert!(!app.is_open());
}

#[gpui_kit::test]
fn the_focus_goes_back_to_where_it_was(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Github);
    let in_search = |app: &mut Sample| {
        app.desk(|s, w, cx| s.input.focus_handle(cx).is_focused(w))
    };
    app.press("/");
    for ask in [Ask::Change(Facet::Status), Ask::Close] {
        assert!(in_search(&mut app));
        app.ask(ask);
        if app.is_open() {
            assert!(!in_search(&mut app));
            app.press("escape");
        }
        assert!(in_search(&mut app));
    }
    app.press("escape");
    app.ask(Ask::Change(Facet::Status));
    app.press("escape");
    app.desk(|s, w, _| assert!(s.focus.is_focused(w)));
}

#[gpui_kit::test]
fn the_list_moves_like_the_list_of_commands(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Jira);
    app.ask(Ask::Change(Facet::Priority));
    let state = |app: &mut Sample, keys: &str| {
        app.press(keys);
        app.desk(|s, w, cx| {
            let pick = s.pick().unwrap();
            let place = match () {
                _ if pick.list.is_focused(w) => "list",
                _ if pick.find.focus_handle(cx).is_focused(w) => "find",
                _ => "elsewhere",
            };
            (place, pick.chosen.clone().unwrap_or_default(), pick.query.clone())
        })
    };
    let is = |place, chosen: &str, query: &str| (place, chosen.to_owned(), query.to_owned());
    assert_eq!(state(&mut app, "down"), is("list", "highest", ""));
    assert_eq!(state(&mut app, "down down"), is("list", "normal", ""));
    assert_eq!(state(&mut app, "up"), is("list", "high", ""));
    assert_eq!(state(&mut app, "end"), is("list", "low", ""));
    assert_eq!(state(&mut app, "down"), is("list", "low", ""));
    assert_eq!(state(&mut app, "home"), is("list", "highest", ""));
    assert_eq!(state(&mut app, "pagedown"), is("list", "low", ""));
    assert_eq!(state(&mut app, "pageup"), is("list", "highest", ""));
    assert_eq!(state(&mut app, "up"), is("find", "highest", ""));
    // Shortcuts and a key that is still held down from before do nothing here.
    assert_eq!(state(&mut app, "down down alt-down"), is("list", "high", ""));
    for key in ["enter", "escape"] {
        let keystroke = Keystroke { key: key.into(), ..Default::default() };
        let held = KeyDownEvent { keystroke, is_held: true, prefer_character_input: false };
        app.v.simulate_event(held);
        assert!(app.is_open());
    }
    // Only labels are marked with Space.
    assert_eq!(state(&mut app, "space"), is("find", "high", ""));
    assert_eq!(state(&mut app, "backspace"), is("find", "high", ""));
    // Typing in the list goes on in the search field.
    assert_eq!(state(&mut app, "down n"), is("find", "", "n"));
    assert_eq!(state(&mut app, "enter backspace"), is("find", "", ""));
    // The chosen row is in sight although the card is taller than the window.
    app.v.simulate_resize(size(px(640.), px(300.)));
    app.press("down");
    app.desk(|s, _, _| {
        let pick = s.pick().unwrap();
        let end = pick.card.max_offset().y;
        assert!(end > px(0.));
        assert_eq!(pick.card.offset().y, -end);
    });
    app.press("up");
    app.desk(|s, _, _| assert_eq!(s.pick().unwrap().card.offset().y, px(0.)));
    assert_eq!(app.writes(), 0);

    // It stays in sight when more is said above it, or when the window gets lower.
    app.press("escape");
    app.ask(Ask::Change(Facet::Label));
    app.press("down space");
    let end = |app: &mut Sample| {
        // The window learns how high the card is while it draws it.
        app.said();
        app.desk(|s, _, _| {
            let card = &s.pick().unwrap().card;
            assert_eq!(card.offset().y, -card.max_offset().y);
            card.max_offset().y
        })
    };
    let before = end(&mut app);
    app.v.simulate_resize(size(px(640.), px(260.)));
    assert!(end(&mut app) > before);
}
