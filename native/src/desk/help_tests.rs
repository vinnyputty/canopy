use super::Desk;
use crate::{account_window::harness::App, commands::Command};
use gpui_kit::{Pixels, TestAppContext, px};

impl App {
    fn scrolled(&mut self) -> Pixels {
        self.desk(|desk: &mut Desk, _, _| -desk.help_scroll.offset().y)
    }
}

#[gpui_kit::test]
fn help_lists_the_shortcuts_of_this_app(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    let screen = app.press("h");
    let listed = screen.with_role("Paragraph");
    for command in [Command::Commands, Command::CloseTab, Command::Pin, Command::Quit, Command::Help] {
        let line = format!("{}: {}", command.definition().help, command.shortcut().unwrap().spoken);
        assert!(listed.contains(&line.as_str()), "{line}: {listed:?}");
    }
    // These belong to the sample.
    for command in [Command::LinkedIssues, Command::GithubTrial, Command::ConnectTrial] {
        let help = command.definition().help;
        assert!(!listed.iter().any(|line| line.starts_with(help)), "{help}");
    }
}

#[gpui_kit::test]
fn help_scrolls_by_keyboard_and_starts_at_the_top(cx: &mut TestAppContext) {
    let mut app = App::with_tree(cx);
    app.small();
    app.press("h");
    let bottom = app.desk(|desk, _, _| desk.help_scroll.max_offset().y);
    let page = app.desk(|desk, _, _| desk.help_scroll.bounds().size.height);
    assert!(bottom > page && page > px(100.));
    let mut goes = |keys: &str, to: Pixels| {
        app.press(keys);
        assert_eq!(app.scrolled(), to, "{keys}");
    };
    goes("up", px(0.));
    goes("down", px(40.));
    goes("down up up", px(0.));
    goes("pagedown", page * 0.9);
    goes("end", bottom);
    goes("down", bottom);
    goes("pagedown", bottom);
    goes("pageup", bottom - page * 0.9);
    goes("home", px(0.));
    goes("end", bottom);
    app.press("h h");
    assert_eq!(app.scrolled(), px(0.));
}
