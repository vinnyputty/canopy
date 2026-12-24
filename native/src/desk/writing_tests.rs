//! Comments and descriptions in the offline sample.

use super::{
    super::{edit::Fault, fields::tests::Sample},
    *,
};
use crate::texts::longest;
use gpui_kit::{ClipboardItem, KeyDownEvent, Keystroke, Modifiers, TestAppContext};
use std::prelude::v1::test;

const COMMENT: Action = Action::Write(Kind::Comment);
const DESCRIPTION: Action = Action::Write(Kind::Description);
const BOTH: [Provider; 2] = [Provider::Github, Provider::Jira];
const EVERY: [(Provider, Kind); 4] = [
    (Provider::Github, Kind::Comment),
    (Provider::Github, Kind::Description),
    (Provider::Jira, Kind::Comment),
    (Provider::Jira, Kind::Description),
];

impl Sample {
    /// Replaces everything in the text box as a person would, and lets the draft be saved.
    fn write(&mut self, text: &str) -> String {
        self.press("secondary-a backspace");
        self.v.simulate_input(text);
        self.wait()
    }
    fn wait(&mut self) -> String {
        self.v.executor().advance_clock(PAUSE);
        self.said()
    }
    fn text(&mut self) -> String {
        self.desk(|s, _, cx| s.sheet_mut().unwrap().input.read(cx).value().to_string())
    }
    fn body(&mut self) -> String {
        match self.issue().body {
            Description::Text(text) | Description::Rich(text) => text,
            _ => panic!("the sample has a description"),
        }
    }
    fn draft(&mut self, kind: Kind) -> Option<Kept> {
        let issue = self.issue();
        self.desk(|s, _, _| s.trial.edits.texts.draft(&issue, kind))
    }
}

/// Opens the card, with `text` in place of what was there.
fn written(cx: &mut TestAppContext, provider: Provider, kind: Kind, text: &str) -> Sample {
    let mut app = Sample::enabled(cx, provider);
    app.act(Action::Write(kind));
    app.write(text);
    app
}

#[gpui_kit::test]
fn a_text_is_sent_and_shown(cx: &mut TestAppContext) {
    for (provider, kind) in EVERY {
        let mut app = written(cx, provider, kind, "First line");
        // Enter alone is only a new line.
        app.press("enter");
        app.v.simulate_input("Second line");
        assert_eq!((app.text().as_str(), app.writes()), ("First line\nSecond line", 0));
        let said = app.press("secondary-enter");
        assert_eq!((app.is_open(), app.writes()), (false, 1));
        assert_eq!(app.draft(kind), None);
        let notice = match kind {
            Kind::Comment => "Comment added in this sample",
            Kind::Description => "Saved in this sample",
        };
        assert!(said.contains(notice), "{said}");
        let is_shown = |app: &mut Sample| match (kind, provider) {
            (Kind::Description, _) => app.body() == "First line\nSecond line",
            (_, Provider::Github) => {
                app.issue().comments.last().unwrap() == "@sample-user: First line\nSecond line"
            }
            (_, Provider::Jira) => {
                app.issue().comments.last().unwrap() == "Sample User: First line\nSecond line"
            }
        };
        assert!(is_shown(&mut app), "{provider:?} {kind:?}");
        let count = app.issue().comments.len();
        // The trial still has it when its tree is read again.
        app.press("secondary-r");
        app.wait();
        assert!(is_shown(&mut app) && app.issue().comments.len() == count);
    }
}

#[gpui_kit::test]
fn escape_keeps_the_draft_and_the_details_say_so(cx: &mut TestAppContext) {
    for provider in BOTH {
        let mut app = Sample::enabled(cx, provider);
        app.desk(|s, w, cx| {
            if s.page.opened != Some(419) {
                s.do_it(DeskAction::Toggle(419), w, cx)
            }
        });
        let before = app.body();
        for (kind, start, more) in [
            (Kind::Comment, "\"Add comment\"", "\"Continue comment\""),
            (Kind::Description, "\"Edit description\"", "\"Continue description\""),
        ] {
            let said = app.said();
            assert!(said.contains(start) && !said.contains(more), "{said}");
            app.act(Action::Write(kind));
            app.press("secondary-a backspace");
            app.v.simulate_input("Half typed");
            // Closing saves what was typed a moment ago.
            let said = app.press("escape");
            assert!(!app.is_open());
            assert!(said.contains(more) && !said.contains(start), "{said}");
            app.act(Action::Write(kind));
            assert_eq!(app.text(), "Half typed");
            assert!(app.said().contains("Draft kept until you disconnect or quit."));
            // Nothing worth keeping leaves no draft.
            app.write(if kind == Kind::Comment { "  " } else { &before });
            let said = app.press("escape");
            assert!(said.contains(start) && !said.contains(more), "{said}");
            assert_eq!(app.draft(kind), None);
        }
        assert_eq!((app.body(), app.writes()), (before, 0));
    }
}

#[gpui_kit::test]
fn an_unchanged_description_is_not_sent(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Jira);
    app.act(DESCRIPTION);
    let before = app.text();
    app.press("secondary-enter");
    assert_eq!((app.is_open(), app.writes()), (false, 0));
    app.act(DESCRIPTION);
    app.write("Other");
    app.write(&before);
    app.press("secondary-enter");
    assert_eq!((app.is_open(), app.writes(), app.draft(Kind::Description)), (false, 0, None));
}

#[gpui_kit::test]
fn discarding_asks_first(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Github);
    app.act(COMMENT);
    assert!(!app.said().contains("Discard draft"));
    app.act(Action::Discard);
    assert!(app.is_open() && !app.said().contains("Discard this draft?"));
    app.write("Half typed");
    assert!(app.said().contains("\"Discard draft\""));
    let said = app.act(Action::Discard);
    assert!(said.contains("Discard this draft?") && said.contains("Your text will be lost."));
    // Nothing is sent from behind the question.
    app.act(Action::Save);
    assert_eq!((app.is_open(), app.writes()), (true, 0));
    // Escape goes back to the text, with the focus in it.
    app.press("escape");
    app.v.simulate_input("!");
    assert_eq!(app.text(), "Half typed!");
    app.act(Action::Discard);
    app.press("enter");
    assert!(!app.is_open());
    assert_eq!((app.draft(Kind::Comment), app.writes()), (None, 0));
    app.act(COMMENT);
    assert_eq!(app.text(), "");
}

#[gpui_kit::test]
fn text_that_cannot_be_sent_says_why(cx: &mut TestAppContext) {
    for provider in BOTH {
        let mut app = Sample::enabled(cx, provider);
        app.act(COMMENT);
        assert!(app.press("secondary-enter").contains("Write something first."));
        // Typing takes the message away.
        app.v.simulate_input("x");
        assert!(!app.said().contains("Write something first."));

        let most = longest(provider);
        let paste = |app: &mut Sample, count: usize| {
            app.press("secondary-a backspace");
            let text = "x".repeat(count);
            app.v.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            app.press("secondary-v");
            app.wait()
        };
        let name = provider.name();
        let said = paste(&mut app, most / 2);
        assert!(!said.contains("characters left") && !said.contains("too long"));
        assert!(paste(&mut app, most - 12).contains("12 characters left"));
        assert!(paste(&mut app, most - 1).contains("1 character left"));
        let too_long = format!("2 characters too long. {name} takes {most} at most.");
        assert!(paste(&mut app, most + 2).contains(&too_long));
        assert!(app.press("secondary-enter").contains(&too_long));
        assert_eq!((app.is_open(), app.writes()), (true, 0));
        paste(&mut app, most);
        app.press("secondary-enter");
        assert_eq!((app.is_open(), app.writes()), (false, 1));
    }
}

#[gpui_kit::test]
fn failed_texts_say_so_and_can_be_sent_again(cx: &mut TestAppContext) {
    for (provider, kind) in EVERY {
        let (retry, unsure) = match kind {
            Kind::Comment => {
                ("Comment was not added. You can retry.", "This comment may have been added already.")
            }
            Kind::Description => {
                ("Change was not saved. You can retry.", "Save unconfirmed. Check before retrying.")
            }
        };
        let mut app = written(cx, provider, kind, "New");
        app.desk(|s, _, _| s.trial.edits.enabled = false);
        assert!(app.press("secondary-enter").contains("Edit access unavailable."));
        assert_eq!(app.writes(), 0);
        app.desk(|s, _, _| s.trial.edits.enabled = true);
        app.fault(Fault::Denied);
        let said = app.press("secondary-enter");
        let denied = "Edit access unavailable. Close this and reconnect. Your draft stays.";
        assert!(said.contains(denied), "{said}");
        assert_eq!((app.writes(), app.text().as_str()), (0, "New"));
        assert!(app.draft(kind).is_some_and(|draft| !draft.sent && draft.text == "New"));

        app.fault(Fault::TimeoutBefore);
        let mut said = app.press("secondary-enter");
        if kind == Kind::Comment {
            // Only a check can tell, and nothing else is sent meanwhile.
            assert!(said.contains(unsure), "{said}");
            assert!(app.draft(kind).unwrap().sent);
            app.act(Action::Save);
            app.act(Action::Overwrite);
            assert_eq!(app.writes(), 1);
            said = app.press("enter");
        }
        assert!(said.contains(retry), "{said}");
        app.writes();
        // It can be changed again right away.
        app.v.simulate_input("er");
        assert!(!app.said().contains(retry));
        let text = app.text();
        assert_eq!(text.len(), 5);
        app.fault(Fault::None);
        app.press("secondary-enter");
        assert_eq!((app.is_open(), app.writes()), (false, 1));
        assert!(match kind {
            Kind::Comment => app.issue().comments.last().unwrap().ends_with(&text),
            Kind::Description => app.body() == text,
        });
    }
}

#[gpui_kit::test]
fn an_unconfirmed_text_stays_locked_until_a_check(cx: &mut TestAppContext) {
    for (provider, kind) in EVERY {
        let mut app = written(cx, provider, kind, "New");
        app.fault(Fault::Unreadable);
        app.press("secondary-enter");
        assert_eq!(app.writes(), 1);
        for _ in 0..2 {
            let said = app.said();
            assert!(said.contains("\"Check\"") && said.contains("can’t be changed now"), "{said}");
            assert!(!said.contains("Retry"));
            app.v.simulate_input("x");
            app.press("secondary-v");
            assert_eq!((app.text().as_str(), app.writes()), ("New", 0));
            // The same after the card was closed.
            app.press("escape");
            assert!(!app.is_open());
            app.act(Action::Write(kind));
        }
        app.press("secondary-enter");
        assert!(app.said().contains("\"Check\""));
        let said = app.act(Action::Discard);
        let lost = match kind {
            Kind::Comment => "Without the draft, Canopy can’t check that.",
            Kind::Description => "it may or may not have arrived.",
        };
        assert!(said.contains(lost) && said.contains("Keep draft"), "{said}");
        app.press("escape");
        app.fault(Fault::None);
        app.press("enter");
        assert_eq!((app.is_open(), app.writes(), app.draft(kind)), (false, 0, None));
        let count = app.issue().comments.iter().filter(|c| c.ends_with(": New")).count();
        assert_eq!(count, usize::from(kind == Kind::Comment));
    }
}

#[gpui_kit::test]
fn a_description_that_changed_meanwhile_is_shown_beside_the_draft(cx: &mut TestAppContext) {
    for provider in BOTH {
        let conflict = |cx: &mut TestAppContext| {
            let mut app = written(cx, provider, Kind::Description, "Mine");
            app.fault(Fault::Concurrent);
            let said = app.press("secondary-enter");
            app.fault(Fault::None);
            app.writes();
            assert!(said.contains(&format!("Now in {}", provider.name())), "{said}");
            assert!(said.contains("Your draft") && said.contains("Another change"));
            assert!(said.contains("\"Use my draft anyway\"") && !said.contains("\"Save\""));
            assert_eq!((app.text().as_str(), app.body().as_str()), ("Mine", "Another change"));
            app
        };
        let mut app = conflict(cx);
        // One key is not enough to replace what someone else wrote.
        app.press("enter");
        app.act(Action::Save);
        assert_eq!((app.is_open(), app.writes()), (true, 0));
        // Neither is an answer about a text that changed again.
        let identity = app.issue().identity;
        app.desk(|s, _, _| {
            s.trial.edits.texts.descriptions.insert(identity, "A third change".into())
        });
        let said = app.press("secondary-enter");
        assert!(said.contains("A third change") && !said.contains("Another change"), "{said}");
        assert_eq!((app.body().as_str(), app.writes()), ("A third change", 0));
        app.act(Action::Overwrite);
        assert_eq!((app.is_open(), app.writes(), app.body().as_str()), (false, 1, "Mine"));

        let mut app = conflict(cx);
        app.act(Action::Discard);
        app.press("enter");
        assert_eq!((app.is_open(), app.body().as_str()), (false, "Another change"));
        assert_eq!((app.draft(Kind::Description), app.writes()), (None, 0));
        // A draft that was kept still compares with what it started from.
        let mut app = conflict(cx);
        app.press("escape");
        app.act(DESCRIPTION);
        assert!(app.press("secondary-enter").contains("Now in"));
    }
}

#[gpui_kit::test]
fn a_description_that_cannot_be_edited_says_why(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Jira);
    app.fault(Fault::Formatted);
    let said = app.act(DESCRIPTION);
    assert!(said.contains(
        "This description has formatting that Canopy can't keep. Edit it in Jira."
    ));
    assert!(!said.contains("\"Save\"") && !said.contains("MultilineTextInput"), "{said}");
    app.press("enter");
    app.press("escape");
    assert!(!app.is_open());

    app.fault(Fault::Unlisted);
    let said = app.act(DESCRIPTION);
    assert!(said.contains("Canopy has to read this description before you can edit it"));
    assert!(said.contains("Check your network and retry."));
    app.fault(Fault::None);
    app.press("enter");
    let body = app.body();
    assert_eq!(app.text(), body);
    // Formatting can also appear while a person writes.
    app.write("New");
    app.fault(Fault::Formatted);
    assert!(app.press("secondary-enter").contains("formatting that Canopy can't keep"));
    assert_eq!((app.text().as_str(), app.writes()), ("New", 0));
    app.press("escape");
    assert_eq!(app.draft(Kind::Description).unwrap().text, "New");
}

#[gpui_kit::test]
fn permission_comes_first(cx: &mut TestAppContext) {
    for kind in [Kind::Comment, Kind::Description] {
        let mut app = Sample::new(cx, Provider::Github);
        assert!(app.act(Action::Write(kind)).contains("Enable sample edits?"));
        // Only the answer turns editing on.
        app.act(COMMENT);
        app.act(DESCRIPTION);
        assert!(!app.desk(|s, _, _| s.trial.edits.enabled));
        app.press("escape");
        assert!(!app.is_open());
        app.act(Action::Write(kind));
        app.press("enter");
        assert!(app.desk(|s, _, _| s.trial.edits.enabled && s.writing().is_some()));
        app.v.simulate_input("x");
        assert!(app.text().starts_with('x'));
    }
}

#[gpui_kit::test]
fn commands_fit_the_selected_issue(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Github);
    let both = [Command::AddComment, Command::EditDescription];
    let plans = |app: &mut Sample| both.map(|command| app.offered(command));
    assert_eq!(plans(&mut app), [Some(None), Some(None)]);
    let name = |app: &mut Sample| {
        app.desk(|s, _, _| s.plan(Command::AddComment).unwrap().name.unwrap())
    };
    assert_eq!(name(&mut app), "Add comment…");
    app.act(COMMENT);
    assert_eq!(app.offered(Command::DiscardDraft), None);
    app.write("Half typed");
    assert_eq!(app.offered(Command::DiscardDraft), Some(None));
    app.press("escape");
    assert_eq!(app.offered(Command::DiscardDraft), None);
    assert_eq!(name(&mut app), "Continue comment…");

    app.desk(|s, w, cx| {
        let linked = s.page.links_for(419)[0].0;
        s.do_it(DeskAction::Move(linked), w, cx);
    });
    let elsewhere = Some(Some("The selected issue can’t be edited here."));
    assert_eq!(plans(&mut app), [elsewhere, elsewhere]);
    app.act(COMMENT);
    assert!(!app.is_open() && !app.said().contains("Add comment"));

    let mut app = Sample::enabled(cx, Provider::Jira);
    app.press("secondary-shift-j");
    assert_eq!(plans(&mut app), [None, None]);
}

#[gpui_kit::test]
fn closing_the_window_asks_about_a_draft(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Github);
    app.act(COMMENT);
    assert!(app.desk(|s, w, cx| s.request_close(w, cx)));
    app.write("Half typed");
    assert!(!app.desk(|s, w, cx| s.request_close(w, cx)));
    let said = app.said();
    assert!(said.contains("Discard this draft and close?") && said.contains("Keep editing"));
    app.press("escape");
    app.v.simulate_input("!");
    assert_eq!(app.text(), "Half typed!");
    // Asking to close once doesn't make the next question about closing.
    assert!(app.act(Action::Discard).contains("Discard this draft?"));
}

#[gpui_kit::test]
fn typing_can_be_undone(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Jira);
    app.act(DESCRIPTION);
    let before = app.text();
    app.press("secondary-a backspace");
    app.v.simulate_input("New");
    app.press("secondary-enter");
    app.act(DESCRIPTION);
    app.press("secondary-a backspace");
    assert_eq!(app.text(), "");
    for _ in 0..5 {
        app.press("secondary-z");
    }
    // The saved text comes back, and nothing from before the card opened.
    assert_eq!(app.text(), "New");
    assert_ne!(before, "New");
    // A failed try doesn't take the history away.
    app.press("secondary-a backspace");
    app.v.simulate_input("Newer");
    app.fault(Fault::TimeoutBefore);
    app.press("secondary-enter");
    for _ in 0..8 {
        app.press("secondary-z");
    }
    assert_eq!(app.text(), "New");
}

#[gpui_kit::test]
fn the_keyboard_reaches_every_button(cx: &mut TestAppContext) {
    let mut app = written(cx, Provider::Github, Kind::Comment, "  Hello");
    let mut seen = vec![];
    for _ in 0..4 {
        app.press("tab");
        let said: serde_json::Value = serde_json::from_str(&app.said()).unwrap();
        let id = said["gpui_focus"].as_str().unwrap();
        seen.push(said["nodes"][id]["aria"]["label"].as_str().unwrap().to_owned());
    }
    // Tab isn't text here.
    assert_eq!(app.text(), "  Hello");
    assert_eq!(seen[..3], ["Discard draft", "Close", "Add comment"], "{seen:?}");
    app.desk(|s, w, cx| s.focus_writing(w, cx));
    app.press("shift-tab");
    assert_eq!(app.text(), "  Hello");
    // Enter does what the button with the focus says.
    app.desk(|s, w, cx| s.focus_writing(w, cx));
    app.press("tab tab enter");
    assert_eq!((app.is_open(), app.writes()), (false, 0));
    app.act(COMMENT);
    app.press("tab");
    app.press("secondary-enter");
    assert_eq!((app.is_open(), app.writes()), (false, 1));
}

#[gpui_kit::test]
fn the_focus_goes_back_to_where_it_was(cx: &mut TestAppContext) {
    let mut app = Sample::enabled(cx, Provider::Github);
    let in_search = |app: &mut Sample| {
        app.desk(|s, w, cx| s.input.focus_handle(cx).is_focused(w))
    };
    app.press("/");
    app.act(COMMENT);
    assert!(!in_search(&mut app));
    app.press("escape");
    assert!(in_search(&mut app));
    app.press("escape");
    app.act(COMMENT);
    app.press("escape");
    app.desk(|s, w, _| assert!(s.focus.is_focused(w)));
}

#[gpui_kit::test]
fn an_input_method_keeps_its_keys(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    let mut app = Sample::enabled(cx, Provider::Github);
    app.act(COMMENT);
    app.desk(|s, w, cx| {
        let input = s.sheet_mut().unwrap().input.clone();
        input.update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(None, "か", None, w, cx);
            assert!(input.is_composing());
        });
    });
    app.press("secondary-enter");
    assert_eq!((app.is_open(), app.writes()), (true, 0));
    // Escape is for the input method first, and for the card after that.
    app.press("escape");
    assert_eq!((app.is_open(), app.text().as_str()), (true, "か"));
    app.press("escape");
    assert_eq!(app.is_open(), false);
    assert_eq!(app.draft(Kind::Comment).unwrap().text, "か");
}

#[gpui_kit::test]
fn a_held_key_sends_once(cx: &mut TestAppContext) {
    let mut app = written(cx, Provider::Github, Kind::Description, "New");
    app.fault(Fault::TimeoutBefore);
    let hold = |app: &mut Sample, is_held| {
        let modifiers = app.v.update(|_, cx| Modifiers::secondary_key(cx));
        let keystroke = Keystroke { key: "enter".into(), modifiers, ..Default::default() };
        app.v.simulate_event(KeyDownEvent { keystroke, is_held, prefer_character_input: false });
        app.said()
    };
    hold(&mut app, false);
    let said = hold(&mut app, true);
    assert!(said.contains("Change was not saved. You can retry."), "{said}");
    assert_eq!(app.writes(), 1);
}
