use super::*;
use crate::accounts::Credentials;
use serde_json::Value;

fn shared() -> Value {
    serde_json::from_str(include_str!("../fixtures/handoff.json")).unwrap()
}

fn target(value: &Value) -> Target {
    let field = |name: &str| value[name].as_str().unwrap().to_owned();
    if value["kind"] == "view" {
        return Target::View(field("view"));
    }
    Target::Issue {
        connection: field("connection"),
        provider: field("provider"),
        host: field("host"),
        root: field("root"),
        key: field("key"),
    }
}

fn launched(arguments: &[&str]) -> Vec<String> {
    arguments.iter().map(|text| text.to_string()).collect()
}

fn view(name: &str) -> Vec<String> {
    launched(&[SWITCH, &format!("canopy://handoff/view?view={name}")])
}

#[test]
fn commands_match_electron() {
    let shared = shared();
    let list = |name: &str| shared[name].as_array().unwrap().clone();
    for case in list("accepted") {
        let text = case["payload"].as_str().unwrap();
        assert_eq!(payload(text), Some(target(&case["target"])), "{text}");
    }
    for case in list("refused") {
        let text = case.as_str().unwrap();
        assert_eq!(payload(text), None, "{text}");
        assert_eq!(command(&launched(&[SWITCH, text])), Some(Err(Refused)));
    }
    for case in list("refusedCommands") {
        let arguments: Vec<String> = serde_json::from_value(case).unwrap();
        assert_eq!(command(&arguments), Some(Err(Refused)));
    }
    assert_eq!(command(&[]), None);
}

#[test]
fn only_a_whole_command_line_is_a_command() {
    let start = |arguments: &[&str]| start(arguments.iter().map(Into::into).collect());
    let command = ["--canopy-open", "canopy://handoff/view?view=a"];
    let asked = Start::Workspace(launched(&command));
    let invalid = Start::Workspace(launched(&["--invalid-canopy-command"]));
    assert_eq!(start(&command), asked);
    let helper = "/out/native/pilot.runfiles/_main/jira_pilot_/jira_pilot";
    assert_eq!(start(&[helper, command[0], command[1]]), asked);
    // Anything else in front of the switch is a mistake, not the launcher's own path.
    for first in [
        "junk",
        "/helper",
        "jira_pilot",
        "/tmp/jira_pilot_/jira_pilot",
    ] {
        let refused = launched(&["--invalid-canopy-command"]);
        assert_eq!(
            start(&[first, command[0], command[1]]),
            Start::Workspace(refused),
            "{first}"
        );
    }
    assert_eq!(start(&["-psn_0_1", command[0], command[1]]), asked);
    assert_eq!(start(&[]), Start::Workspace(vec![]));
    assert_eq!(start(&[helper]), Start::Workspace(vec![]));
    assert_eq!(start(&["-psn_0_1"]), Start::Workspace(vec![]));
    assert_eq!(start(&[helper, "owner/repo", "42"]), Start::Tree);
    assert_eq!(start(&[helper, "jira", "site", "TEAM-1"]), Start::Tree);
    assert_eq!(start(&[helper, command[0], command[1], "more"]), invalid);
    let long = "a".repeat(2049);
    assert_eq!(start(&[command[0], &long]), invalid);
    // A command without the switch in front must not start a tree from the rest.
    assert_eq!(
        start(&[helper, "owner/repo", "--canopy-open=x"]),
        Start::Workspace(launched(&["owner/repo", "--canopy-open=x"]))
    );
}

#[test]
fn accounts_have_the_same_id_as_in_electron() {
    let account = |credentials| Account {
        credentials,
        id: "1234".into(),
        label: "Octo".into(),
        temporary: false,
        limit: Default::default(),
        stop: Default::default(),
    };
    // Computed with Electron's `createHash('sha256')` over the same text.
    assert_eq!(
        connection(&account(Credentials {
            provider: "github".into(),
            repositories: vec!["Team/repo".into()],
            ..Default::default()
        })),
        "github:a71246f5cfa3dd02fd1bfe1c"
    );
    assert_eq!(
        connection(&account(Credentials {
            provider: "jira".into(),
            site: "Example.atlassian.net".into(),
            ..Default::default()
        })),
        "token:56e27150b27459eaa058723c"
    );
}

#[test]
fn commands_wait_in_order_without_repeats() {
    let now = Instant::now();
    let mut queue = Queue::default();
    for name in ["a", "b", "a"] {
        queue.receive(&view(name), now).unwrap();
    }
    queue.receive(&[], now).unwrap();
    assert_eq!(queue.next(), Some(Target::View("a".into())));
    assert_eq!(queue.next(), None);
    queue.receive(&view("a"), now).unwrap();
    queue.finish();
    // A command that was opened can be sent again.
    queue.receive(&view("a"), now).unwrap();
    for name in ["b", "a"] {
        assert_eq!(queue.next(), Some(Target::View(name.into())));
        queue.finish();
    }
    assert_eq!(queue.next(), None);
    queue.finish();
}

#[test]
fn a_postponed_command_stays_first_and_keeps_its_time() {
    let now = Instant::now();
    let mut queue = Queue::default();
    for name in ["a", "b"] {
        queue.receive(&view(name), now).unwrap();
    }
    queue.next().unwrap();
    queue.postpone();
    // Nothing is being opened, so there is nothing to finish.
    queue.finish();
    assert_eq!(queue.next(), Some(Target::View("a".into())));
    queue.postpone();
    let late = now + LIFETIME;
    assert_eq!(queue.expire(late - Duration::from_millis(1)), (0, false));
    assert_eq!(queue.expire(late), (2, false));
}

#[test]
fn the_queue_holds_sixteen_commands_for_a_minute() {
    let now = Instant::now();
    let mut queue = Queue::default();
    for n in 0..16 {
        queue.receive(&view(&n.to_string()), now).unwrap();
    }
    assert_eq!(queue.receive(&view("more"), now), Err(Refused));
    assert_eq!(queue.receive(&view("3"), now), Ok(()));
    assert_eq!(queue.next(), Some(Target::View("0".into())));
    assert_eq!(queue.receive(&view("more"), now), Err(Refused));
    queue.finish();
    let later = now + Duration::from_secs(1);
    queue.receive(&view("later"), later).unwrap();

    let minute = Duration::from_secs(60);
    let last = now + minute - Duration::from_millis(1);
    assert_eq!(queue.expire(last), (0, false));
    assert_eq!(queue.next(), Some(Target::View("1".into())));
    assert_eq!(queue.expire(now + minute), (15, true));
    assert_eq!(queue.next(), Some(Target::View("later".into())));
    assert_eq!(queue.expire(now + minute), (0, false));
    queue.finish();
    assert_eq!(queue.next(), None);
}
