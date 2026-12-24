//! Runs the whole app in its own process. Without a display GPUI opens a window that nobody sees,
//! which only works on Linux.

use super::open;
use crate::{
    account_window::{Accounts, harness},
    desk::edit::Problem,
    settings::{self, Palette, Settings},
};
use gpui_kit::{Context, Window};
use std::{ffi::OsString, io::Write, process::ExitCode, time::Duration};

const FINDS: &str = "TEAM-22";

/// Puts the new window in the state the parent test asked for, then says so.
pub fn opened(w: &mut Window, cx: &mut Context<Accounts>) {
    let state = std::env::var("CANOPY_TEST_STATE").unwrap_or_default();
    if state == "choose" {
        println!("app: ready with {:?}", cx.global::<Settings>().choices.palette);
        return settings::change(cx, |choices| choices.palette = Palette::Forest);
    }
    cx.spawn_in(w, async move |this, cx| {
        let mut ready = false;
        while !ready {
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
            ready = this
                .update_in(cx, |s, w, cx| harness::arrange(s, &state, FINDS, w, cx))
                .unwrap_or(true);
        }
        println!("app: ready");
        if state == "hung" {
            std::thread::sleep(Duration::from_secs(60));
        }
    })
    .detach();
}

#[test]
#[ignore = "Runs in processes the other tests start"]
fn the_app() {
    // The app outlives its input and output, so it must not outlive the test that started it.
    // SAFETY: only asks for a signal to this process.
    #[cfg(target_os = "linux")]
    assert_eq!(
        unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) },
        0
    );
    let arguments = std::env::var_os("CANOPY_TEST_ARGUMENTS").expect("run by another test");
    let arguments = serde_json::from_str::<Vec<String>>(arguments.to_str().unwrap()).unwrap();
    if std::env::var_os("CANOPY_TEST_SEED").is_some() {
        harness::seed(&super::Profile::from_environment().unwrap());
    }
    let mut services = harness::services();
    services.edits.title = |_, _, _, title, _| {
        let folder = std::env::var_os("CANOPY_USER_DATA").unwrap();
        let sent = std::path::Path::new(&folder).join("sent");
        let write = |text: &str| {
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&sent)?;
            writeln!(file, "{text}")
        };
        write(&format!("began {title}")).unwrap();
        let slow = std::env::var("CANOPY_TEST_STATE").as_deref() == Ok("slow save");
        std::thread::sleep(Duration::from_secs(if slow { 30 } else { 2 }));
        write("ended").unwrap();
        Err::<(), _>(Problem::Retry)
    };
    if std::env::var("CANOPY_TEST_STATE").as_deref() == Ok("loading") {
        services.load = |_| {
            println!("app: ready");
            std::thread::sleep(Duration::from_secs(3));
            Err("Accounts unavailable")
        };
    }
    let code = open(
        arguments.into_iter().map(OsString::from).collect(),
        services,
    );
    let code = (0..=2).find(|n| ExitCode::from(*n) == code).unwrap();
    std::process::exit(code.into());
}

#[cfg(target_os = "linux")]
mod headless {
    use super::super::{Profile, handoff};
    use super::{FINDS, harness};
    use crate::{
        instance::{self, Answer, Launch},
        profile::tests::Home,
    };
    use std::{
        io::{BufRead, BufReader, Read},
        os::unix::{
            net::{UnixListener, UnixStream},
            process::{CommandExt, ExitStatusExt},
        },
        process::{Child, Command, Stdio},
        time::{Duration, Instant},
    };

    /// Longer than any wait the app allows itself.
    const LONGEST: Duration = Duration::from_secs(25);

    /// No message bus is there, unless a test listens.
    const BUS: &str = "bus";

    struct App(Child);

    impl Drop for App {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct Ended {
        code: Option<i32>,
        shown: String,
        errors: String,
        after: Duration,
    }

    /// Starts the app away from the real session: no display, no message bus, no real home.
    fn start(profile: &Profile, home: &Home, state: &str, limits: &str, arguments: &[&str]) -> App {
        let mut command = Command::new("/bin/bash");
        command
            .args(["-c", &format!("{limits}; exec \"$0\" \"$@\"")])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "app::tests::the_app", "--ignored", "--nocapture"])
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env("HOME", home.path())
            .env("XDG_RUNTIME_DIR", home.path())
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", home.path().join(BUS).display()),
            )
            .env("CANOPY_USER_DATA", profile.isolated_name().unwrap())
            .env("CANOPY_TEST_STATE", state)
            .env(
                "CANOPY_TEST_ARGUMENTS",
                serde_json::to_string(arguments).unwrap(),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // A test run started in the background may ignore some of these, and children inherit that.
        // SAFETY: `signal` may be called between fork and exec.
        unsafe {
            command.pre_exec(|| {
                for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
                    libc::signal(signal, libc::SIG_DFL);
                }
                Ok(())
            });
        }
        App(command.spawn().unwrap())
    }

    fn profile(home: &Home) -> Profile {
        let profile = home.isolated("one");
        harness::seed(&profile);
        profile
    }

    impl App {
        fn ready(profile: &Profile, home: &Home, state: &str, arguments: &[&str]) -> Self {
            Self::with_limits(profile, home, state, "true", arguments)
        }
        fn with_limits(
            profile: &Profile,
            home: &Home,
            state: &str,
            limits: &str,
            arguments: &[&str],
        ) -> Self {
            let mut app = start(profile, home, state, limits, arguments);
            app.wait();
            app
        }
        /// Returns what the app says once it is ready.
        fn wait(&mut self) -> String {
            let mut output = BufReader::new(self.0.stdout.as_mut().unwrap());
            let mut line = String::new();
            while !line.contains("app: ready") {
                line.clear();
                if output.read_line(&mut line).unwrap() == 0 {
                    let mut errors = String::new();
                    self.0
                        .stderr
                        .take()
                        .unwrap()
                        .read_to_string(&mut errors)
                        .unwrap();
                    panic!("the app ended before it was ready: {errors}");
                }
            }
            line
        }
        /// Signals the one process this value started and has not yet waited for.
        fn signal(&mut self, signal: libc::c_int) {
            assert!(self.0.try_wait().unwrap().is_none(), "it already ended");
            // SAFETY: the child has not been waited for, so its ID cannot belong to another
            // process. The shell that started it was replaced by the app.
            assert_eq!(unsafe { libc::kill(self.0.id() as i32, signal) }, 0);
        }
        fn ended(mut self) -> Ended {
            let begun = Instant::now();
            let status = loop {
                if let Some(status) = self.0.try_wait().unwrap() {
                    break status;
                }
                assert!(begun.elapsed() < LONGEST, "the app did not end");
                std::thread::sleep(Duration::from_millis(5));
            };
            let after = begun.elapsed();
            let (mut shown, mut errors) = (String::new(), String::new());
            self.0
                .stdout
                .take()
                .unwrap()
                .read_to_string(&mut shown)
                .unwrap();
            self.0
                .stderr
                .take()
                .unwrap()
                .read_to_string(&mut errors)
                .unwrap();
            assert_eq!(status.signal(), None, "{errors}");
            Ended {
                code: status.code(),
                shown,
                errors,
                after,
            }
        }
        fn stopped(mut self, signal: libc::c_int) -> Ended {
            self.signal(signal);
            self.ended()
        }
    }

    fn saved(profile: &Profile) -> String {
        std::fs::read_to_string(profile.workspaces()).unwrap()
    }
    fn sent(profile: &Profile) -> String {
        let folder = profile.workspaces().with_file_name("sent");
        std::fs::read_to_string(folder).unwrap_or_default()
    }

    #[test]
    fn a_second_launch_switches_to_the_first() {
        let home = Home::new();
        let profile = profile(&home);
        let app = App::ready(&profile, &home, "", &[]);
        let files = || {
            let mut files: Vec<_> = std::fs::read_dir(profile.isolated_name().unwrap())
                .unwrap()
                .map(|entry| {
                    let entry = entry.unwrap();
                    (
                        entry.file_name(),
                        entry.metadata().unwrap().modified().unwrap(),
                    )
                })
                .collect();
            files.sort();
            files
        };
        std::thread::sleep(Duration::from_secs(1));
        let before = files();
        let second = start(&profile, &home, "", "true", &[]).ended();
        assert_eq!(second.code, Some(0), "{}", second.errors);
        assert!(
            second
                .shown
                .contains("Canopy Pilot is already open. Switched to its window.")
        );
        assert_eq!(second.errors, "");
        assert_eq!(files(), before);

        let refused = start(&profile, &home, "", "true", &[handoff::SWITCH, "private"]).ended();
        assert_eq!(refused.code, Some(2));
        assert_eq!(refused.errors.trim(), handoff::REFUSED);
        assert_eq!(files(), before);

        let payload = harness::issue("alpha", "TEAM-10", "TEAM-12");
        let opened = start(&profile, &home, "", "true", &[handoff::SWITCH, &payload]).ended();
        assert_eq!(opened.code, Some(0));
        let ended = app.stopped(libc::SIGTERM);
        assert_eq!((ended.code, ended.errors.as_str()), (Some(0), ""));
        assert!(saved(&profile).contains("TEAM-12"));
    }

    #[test]
    fn launches_at_the_same_moment_open_one_window() {
        let home = Home::new();
        let profile = profile(&home);
        let mut apps: Vec<_> = (0..3)
            .map(|_| start(&profile, &home, "", "true", &[]))
            .collect();
        std::thread::sleep(Duration::from_secs(4));
        let running = apps
            .iter_mut()
            .filter_map(|app| app.0.try_wait().unwrap().is_none().then_some(()))
            .count();
        assert_eq!(running, 1);
        let first = apps
            .iter_mut()
            .position(|app| app.0.try_wait().unwrap().is_none());
        let first = apps.swap_remove(first.unwrap());
        for app in apps {
            assert_eq!(app.ended().code, Some(0));
        }
        assert_eq!(first.stopped(libc::SIGTERM).code, Some(0));
    }

    #[test]
    fn a_first_launch_opens_what_it_was_given() {
        let home = Home::new();
        let profile = profile(&home);
        let payload = harness::issue("beta", "OPS-10", "OPS-12");
        let app = App::ready(&profile, &home, "command", &[handoff::SWITCH, &payload]);
        assert_eq!(app.stopped(libc::SIGTERM).code, Some(0));
        assert!(saved(&profile).contains("OPS-12"));

        let app = App::ready(&profile, &home, "", &[handoff::SWITCH, "private"]);
        let ended = app.stopped(libc::SIGTERM);
        assert_eq!(
            (ended.code, ended.errors.trim()),
            (Some(0), handoff::REFUSED)
        );
    }

    #[test]
    fn each_request_to_stop_saves_the_tabs() {
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            let home = Home::new();
            let profile = profile(&home);
            let app = App::ready(&profile, &home, "", &[]);
            assert!(!saved(&profile).contains(FINDS));
            let ended = app.stopped(signal);
            assert_eq!((ended.code, ended.errors.as_str()), (Some(0), ""));
            assert!(saved(&profile).contains(FINDS));
            assert!(profile.window().exists());
        }
    }

    #[test]
    fn a_draft_is_the_only_thing_lost() {
        let home = Home::new();
        let profile = profile(&home);
        let ended = App::ready(&profile, &home, "draft", &[]).stopped(libc::SIGTERM);
        assert_eq!(ended.code, Some(0));
        assert!(
            ended
                .errors
                .contains("Your unsaved change to an issue was lost.")
        );
        assert!(saved(&profile).contains(FINDS));
        assert_eq!(sent(&profile), "");
    }

    #[test]
    fn a_save_in_flight_is_given_time_and_sent_once() {
        let home = Home::new();
        let profile = profile(&home);
        let ended = App::ready(&profile, &home, "save", &[]).stopped(libc::SIGTERM);
        assert_eq!(ended.code, Some(0));
        assert_eq!(sent(&profile), "began Half typed\nended\n");
        assert!(saved(&profile).contains(FINDS));
    }

    #[test]
    fn a_save_that_does_not_finish_is_reported() {
        let home = Home::new();
        let profile = profile(&home);
        let ended = App::ready(&profile, &home, "slow save", &[]).stopped(libc::SIGTERM);
        assert_eq!(ended.code, Some(0));
        assert!(ended.errors.contains("before a save could be confirmed"));
        assert!(ended.after > Duration::from_secs(9) && ended.after < Duration::from_secs(14));
        assert_eq!(sent(&profile), "began Half typed\n");
        assert!(saved(&profile).contains(FINDS));
    }

    #[test]
    fn a_second_request_to_stop_ends_a_slow_save() {
        let home = Home::new();
        let profile = profile(&home);
        let mut app = App::ready(&profile, &home, "slow save", &[]);
        app.signal(libc::SIGTERM);
        std::thread::sleep(Duration::from_secs(1));
        app.signal(libc::SIGHUP);
        std::thread::sleep(Duration::from_secs(1));
        app.signal(libc::SIGINT);
        let begun = Instant::now();
        assert_eq!(app.0.wait().unwrap().signal(), Some(libc::SIGINT));
        assert!(begun.elapsed() < Duration::from_secs(2));
        let next = App::ready(&profile, &home, "", &[]);
        assert_eq!(next.stopped(libc::SIGTERM).code, Some(0));
    }

    #[test]
    fn a_window_without_a_socket_says_so() {
        let home = Home::new();
        let profile = profile(&home);
        std::fs::write(profile.instance(), "in the way").unwrap();
        let ended = App::ready(&profile, &home, "", &[]).stopped(libc::SIGTERM);
        assert_eq!(ended.code, Some(0));
        assert_eq!(
            ended.errors.trim(),
            format!(
                "Canopy Pilot can't use the folder {}, so opening it again won't switch to this window. Everything else works. To fix this, quit, move that folder somewhere else, then open Canopy Pilot again.",
                profile.instance().display()
            )
        );
        assert!(saved(&profile).contains(FINDS));
    }

    #[test]
    fn a_hung_window_is_reported_and_still_ends() {
        let home = Home::new();
        let profile = profile(&home);
        let app = App::ready(&profile, &home, "hung", &[]);
        let second = start(&profile, &home, "", "true", &[]).ended();
        assert_eq!(
            (second.code, second.errors.trim()),
            (Some(1), instance::SILENT)
        );
        assert!(second.after < instance::PATIENCE + Duration::from_secs(2));
        let ended = app.stopped(libc::SIGTERM);
        assert_eq!(ended.code, Some(1));
        assert!(ended.after < Duration::from_secs(18));
        let next = App::ready(&profile, &home, "", &[]);
        assert_eq!(next.stopped(libc::SIGTERM).code, Some(0));
    }

    #[test]
    fn a_launch_can_be_stopped_while_it_loads() {
        let home = Home::new();
        let profile = profile(&home);
        let before = saved(&profile);
        let ended = App::ready(&profile, &home, "loading", &[]).stopped(libc::SIGTERM);
        assert_eq!((ended.code, ended.errors.as_str()), (Some(0), ""));
        assert_eq!(saved(&profile), before);
    }

    /// Starts the app on a desktop that never says whether it is light or dark. The app waits for
    /// that before it opens its window, and for as long as the stream is kept.
    fn windowless(profile: &Profile, home: &Home, state: &str) -> (App, UnixStream) {
        let bus = UnixListener::bind(home.path().join(BUS)).unwrap();
        let app = start(profile, home, state, "true", &[]);
        (app, bus.accept().unwrap().0)
    }

    #[test]
    fn a_launch_can_be_stopped_before_its_window_opens() {
        let home = Home::new();
        let profile = profile(&home);
        let before = saved(&profile);
        let (app, _bus) = windowless(&profile, &home, "");
        let ended = app.stopped(libc::SIGTERM);
        assert_eq!((ended.code, ended.errors.as_str()), (Some(0), ""));
        assert_eq!(saved(&profile), before);
    }

    #[test]
    fn a_second_launch_reaches_an_app_without_a_window_yet() {
        let home = Home::new();
        let profile = profile(&home);
        let (mut app, _bus) = windowless(&profile, &home, "command");
        let command = [handoff::SWITCH.into(), harness::issue("alpha", "TEAM-10", "TEAM-12")];
        let launch = instance::launch(&profile, &command, instance::PATIENCE);
        assert!(matches!(launch, Ok(Launch::Running(Answer::Shown))));
        app.wait();
        assert_eq!(app.stopped(libc::SIGTERM).code, Some(0));
        assert!(saved(&profile).contains("TEAM-12"));
    }

    #[test]
    fn only_the_workspace_saves_a_new_look() {
        let home = Home::new();
        let profile = profile(&home);
        let ocean = r#"{"palette":"ocean"}"#;
        std::fs::write(profile.settings(), ocean).unwrap();
        let look = || std::fs::read_to_string(profile.settings()).unwrap();
        for (arguments, kept) in [
            (&["helper", "a tree"][..], ocean),
            (&[], r#"{"palette":"forest"}"#),
        ] {
            let mut app = start(&profile, &home, "choose", "true", arguments);
            assert!(app.wait().contains("with Ocean"));
            // It says so just before it changes the look.
            std::thread::sleep(Duration::from_secs(1));
            assert_eq!(look(), kept);
        }
    }

    #[test]
    fn a_signal_the_launcher_turned_off_stays_off() {
        let home = Home::new();
        let profile = profile(&home);
        let mut app = App::with_limits(&profile, &home, "", "trap '' HUP", &[]);
        app.signal(libc::SIGHUP);
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(app.stopped(libc::SIGTERM).code, Some(0));
    }

    #[test]
    fn a_folder_that_cannot_be_written_to_stops_the_launch() {
        use std::os::unix::fs::PermissionsExt;
        let home = Home::new();
        let profile = home.isolated("one");
        let folder = profile.isolated_name().unwrap();
        let mode = |mode| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode));
        mode(0o500).unwrap();
        let ended = start(&profile, &home, "", "true", &[]).ended();
        mode(0o700).unwrap();
        assert_eq!(ended.code, Some(2));
        assert!(
            ended
                .errors
                .starts_with("Canopy Pilot did not start. Cannot write to")
        );
    }

    #[test]
    fn a_killed_app_does_not_block_the_next_one() {
        let home = Home::new();
        let profile = profile(&home);
        let mut app = App::ready(&profile, &home, "", &[]);
        app.0.kill().unwrap();
        app.0.wait().unwrap();
        let next = App::ready(&profile, &home, "", &[]);
        assert_eq!(next.stopped(libc::SIGTERM).code, Some(0));
    }
}
