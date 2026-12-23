use super::*;
use crate::profile::tests::Home;
use std::{
    io::{BufRead, BufReader},
    os::unix::fs::MetadataExt,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::mpsc,
};

const SHORT: Duration = Duration::from_millis(300);

fn launched(arguments: &[&str]) -> Vec<String> {
    arguments.iter().map(|text| text.to_string()).collect()
}

/// A separate process that launches the profile and says what became of it. If it is the running
/// copy, it shows its window to later launches until its input ends.
struct Copy {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Copy {
    fn start(profile: &Profile, argument: &str) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "instance::tests::a_copy",
                "--ignored",
                "--nocapture",
            ])
            .env("CANOPY_TEST_PROFILE", profile.isolated_name().unwrap())
            .env("CANOPY_TEST_ARGUMENT", argument)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        }
    }
    fn said(&mut self) -> String {
        loop {
            let mut line = String::new();
            assert_ne!(
                self.output.read_line(&mut line).unwrap(),
                0,
                "it said nothing"
            );
            if let Some((_, said)) = line.split_once("copy: ") {
                return said.trim().into();
            }
        }
    }
    /// Signals the one child process this value started and has not yet waited for.
    fn signal(&mut self, signal: libc::c_int) {
        assert!(self.child.try_wait().unwrap().is_none());
        // SAFETY: the child has not been waited for, so its ID cannot belong to another process.
        assert_eq!(unsafe { libc::kill(self.child.id() as i32, signal) }, 0);
    }
    /// Waits until every thread of the child has stopped, which can be a moment after the signal.
    fn stopped(&self) {
        let (id, mut status) = (self.child.id() as i32, 0);
        // SAFETY: `id` is this value's own child, and `status` outlives the call.
        assert_eq!(
            unsafe { libc::waitpid(id, &mut status, libc::WUNTRACED) },
            id
        );
        assert!(libc::WIFSTOPPED(status));
    }
}

#[test]
#[ignore = "Runs in processes the other tests start"]
fn a_copy() {
    let variable = |name: &str| std::env::var_os(name).expect("run by another test");
    let folder = variable("CANOPY_TEST_PROFILE");
    let profile = Profile::resolve(|name| match name {
        crate::profile::VARIABLE => Some(folder.clone()),
        "HOME" => Some("/nonexistent/home".into()),
        _ => None,
    })
    .unwrap();
    let arguments = vec![variable("CANOPY_TEST_ARGUMENT").into_string().unwrap()];
    match launch(&profile, &arguments, PATIENCE).unwrap() {
        Launch::First(_lock, listener) => {
            listener.unwrap().serve(|mut request| {
                let asked = request.arguments.join(" ");
                if request.waiting() {
                    println!("copy: asked {asked}");
                    request.answer(Answer::Shown);
                } else {
                    println!("copy: ignored {asked}");
                }
                true
            });
            println!("copy: first");
            let _ = io::stdin().read(&mut [0]);
        }
        Launch::Running(answer) => println!("copy: {answer:?}"),
        Launch::Unanswered(problem) => println!("copy: {problem}"),
    }
}

fn first(launch: Result<Launch, String>) -> (Lock, Listener) {
    match launch {
        Ok(Launch::First(lock, Some(listener))) => (lock, listener),
        Ok(Launch::First(_, None)) => panic!("no socket"),
        Ok(Launch::Running(answer)) => panic!("already running: {answer:?}"),
        Ok(Launch::Unanswered(problem)) => panic!("{problem}"),
        Err(problem) => panic!("{problem}"),
    }
}

fn answered(launch: Result<Launch, String>) -> Answer {
    match launch {
        Ok(Launch::Running(answer)) => answer,
        Ok(Launch::First(..)) => panic!("started a second copy"),
        Ok(Launch::Unanswered(problem)) => panic!("{problem}"),
        Err(problem) => panic!("{problem}"),
    }
}

fn unanswered(launch: Result<Launch, String>) -> &'static str {
    match launch {
        Ok(Launch::Unanswered(problem)) => problem,
        Ok(Launch::First(..)) => panic!("started a second copy"),
        Ok(Launch::Running(answer)) => panic!("{answer:?}"),
        Err(problem) => panic!("{problem}"),
    }
}

#[test]
fn launches_at_the_same_moment_leave_one_copy() {
    let home = Home::short();
    for round in 0..5 {
        let profile = home.isolated(&format!("round-{round}"));
        let mut copies: Vec<_> = (0..4)
            .map(|n| Copy::start(&profile, &n.to_string()))
            .collect();
        let mut asked = 0;
        let mut said: Vec<_> = copies.iter_mut().map(|copy| copy.said()).collect();
        // The first copy can be asked before it says that it is first.
        for (copy, said) in copies.iter_mut().zip(&mut said) {
            while said.starts_with("asked") {
                asked += 1;
                *said = copy.said();
            }
        }
        said.sort();
        assert_eq!(said, ["Shown", "Shown", "Shown", "first"]);
        assert!(asked <= 3);
    }
}

#[test]
fn a_second_launch_passes_its_arguments_on() {
    let home = Home::short();
    let profile = home.isolated("one");
    let mut copy = Copy::start(&profile, "");
    assert_eq!(copy.said(), "first");
    let arguments = launched(&["--canopy-open", "line\nbreak \u{1f332} \"quoted\""]);
    assert_eq!(
        answered(launch(&profile, &arguments, PATIENCE)),
        Answer::Shown
    );
    assert_eq!(copy.said(), "asked --canopy-open line");

    // Another profile is a different app.
    let other = home.isolated("two");
    let kept = first(launch(&other, &[], PATIENCE));
    assert_eq!(
        answered(launch(&profile, &launched(&["again"]), PATIENCE)),
        Answer::Shown
    );
    drop(kept);

    drop(copy.input.take());
    assert!(copy.child.wait().unwrap().success());
    first(launch(&profile, &[], PATIENCE));
}

#[test]
fn a_launch_waits_for_a_copy_that_is_starting() {
    let home = Home::short();
    let profile = home.isolated("one");
    let lock = profile.claim().unwrap();
    std::thread::scope(|scope| {
        let second = scope.spawn(|| answered(launch(&profile, &launched(&["go"]), PATIENCE)));
        thread::sleep(SHORT);
        let listener = Listener(listen(&profile.instance()).unwrap());
        let (send, received) = mpsc::channel();
        listener.serve(move |request| send.send(request).is_ok());
        // It is still starting: the request waits until the window can take it.
        thread::sleep(SHORT);
        assert!(!second.is_finished());
        let request = received.recv().unwrap();
        assert_eq!(request.arguments, ["go"]);
        request.answer(Answer::Refused);
        assert_eq!(second.join().unwrap(), Answer::Refused);
    });
    drop(lock);
}

#[test]
fn a_launch_takes_over_from_a_copy_that_is_closing() {
    let home = Home::short();
    let profile = home.isolated("one");
    let (lock, listener) = first(launch(&profile, &[], PATIENCE));
    listener.serve(|request| {
        request.answer(Answer::Closing);
        true
    });
    assert_eq!(unanswered(launch(&profile, &[], SHORT)), CLOSING);
    std::thread::scope(|scope| {
        let next = scope.spawn(|| first(launch(&profile, &[], PATIENCE)));
        thread::sleep(SHORT);
        assert!(!next.is_finished());
        drop(lock);
        next.join().unwrap();
    });
}

#[test]
fn a_stopped_copy_is_reported_and_ignores_the_late_request() {
    let home = Home::short();
    let profile = home.isolated("one");
    let mut copy = Copy::start(&profile, "");
    assert_eq!(copy.said(), "first");
    copy.signal(libc::SIGSTOP);
    copy.stopped();
    let begun = Instant::now();
    assert_eq!(
        unanswered(launch(&profile, &launched(&["late"]), SHORT)),
        SILENT
    );
    assert!(begun.elapsed() < SHORT * 5);
    assert!(matches!(profile.claim(), Err(Claim::Taken)));
    copy.signal(libc::SIGCONT);
    assert_eq!(
        answered(launch(&profile, &launched(&["now"]), PATIENCE)),
        Answer::Shown
    );
    assert_eq!(copy.said(), "ignored late");
    assert_eq!(copy.said(), "asked now");
}

#[test]
fn a_request_knows_when_its_launch_gave_up() {
    let (mut request, _launch) = Request::pair(&[]);
    assert!(request.waiting());

    let (running, launch) = UnixStream::pair().unwrap();
    // Another process may still hold the connection.
    let _shared = launch.try_clone().unwrap();
    assert_eq!(ask(launch, &launched(&["late"]), Instant::now() + SHORT), None);
    let mut request = Request::read(running).unwrap();
    assert!(!request.waiting());
    request.answer(Answer::Shown);
}

#[test]
fn an_answer_is_read_after_the_running_copy_hangs_up() {
    for (sent, expected) in [("shown\n", Some(&b"shown"[..])), ("sho", None), ("", None)] {
        let (mut running, mut launch) = UnixStream::pair().unwrap();
        running.write_all(sent.as_bytes()).unwrap();
        drop(running);
        let line = read_line(&mut launch, 64, Instant::now() + PATIENCE);
        assert_eq!(line.as_deref(), expected, "{sent:?}");
    }
}

#[test]
fn a_crash_leaves_nothing_in_the_way() {
    let home = Home::short();
    let profile = home.isolated("one");
    for _ in 0..2 {
        let mut copy = Copy::start(&profile, "");
        assert_eq!(copy.said(), "first");
        copy.child.kill().unwrap();
        copy.child.wait().unwrap();
        assert!(profile.instance().join(SOCKET).exists());
        let kept = first(launch(&profile, &[], Duration::ZERO));
        kept.1.serve(|request| {
            request.answer(Answer::Shown);
            true
        });
        assert_eq!(answered(launch(&profile, &[], PATIENCE)), Answer::Shown);
    }
}

#[test]
fn only_this_user_can_reach_the_socket() {
    let home = Home::short();
    let profile = home.isolated("one");
    let folder = profile.instance();
    fs::create_dir(&folder).unwrap();
    fs::set_permissions(&folder, Permissions::from_mode(0o777)).unwrap();
    let kept = first(launch(&profile, &[], PATIENCE));
    let mode = fs::metadata(&folder).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    drop(kept);

    // A folder that points elsewhere is not used, and nothing is removed from where it points.
    let elsewhere = home.path().join("elsewhere");
    fs::rename(&folder, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &folder).unwrap();
    fs::remove_file(elsewhere.join(SOCKET)).unwrap();
    fs::write(elsewhere.join(SOCKET), b"kept").unwrap();
    assert!(matches!(
        launch(&profile, &[], PATIENCE),
        Ok(Launch::First(_, None))
    ));
    assert_eq!(fs::read(elsewhere.join(SOCKET)).unwrap(), b"kept");
}

#[test]
fn a_copy_that_cannot_listen_is_reported() {
    let home = Home::short();
    let profile = home.isolated("one");
    fs::write(profile.instance(), b"in the way").unwrap();
    let Ok(Launch::First(lock, None)) = launch(&profile, &[], PATIENCE) else {
        panic!("expected a copy without a socket")
    };
    assert_eq!(unanswered(launch(&profile, &[], SHORT)), SILENT);
    drop(lock);
    assert_eq!(fs::read(profile.instance()).unwrap(), b"in the way");
}

#[test]
fn broken_requests_do_not_reach_the_window_or_block_others() {
    let home = Home::short();
    let profile = home.isolated("one");
    let (_lock, listener) = first(launch(&profile, &[], PATIENCE));
    let (send, received) = mpsc::channel();
    listener.serve(move |request| {
        send.send(request.arguments.clone()).unwrap();
        request.answer(Answer::Shown);
        true
    });
    let connect = || UnixStream::connect(profile.instance().join(SOCKET)).unwrap();
    let long = format!("[\"{}\"]\n", "a".repeat(LONGEST_REQUEST));
    let broken: [&[u8]; 6] = [
        b"",
        b"\n",
        b"{}\n",
        b"[1]\n",
        b"[\"\xff\"]\n",
        long.as_bytes(),
    ];
    for bytes in broken {
        let mut stream = connect();
        let _ = stream.write_all(bytes);
        let _ = stream.shutdown(std::net::Shutdown::Write);
        assert!(!matches!(stream.read(&mut [0; 8]), Ok(1..)));
    }
    // One that never finishes its request holds others up for a second at most.
    let mut slow = connect();
    slow.write_all(b"[\"slow").unwrap();
    let begun = Instant::now();
    assert_eq!(
        answered(launch(&profile, &launched(&["good"]), PATIENCE)),
        Answer::Shown
    );
    assert!(begun.elapsed() < Duration::from_secs(3));
    assert_eq!(received.recv().unwrap(), ["good"]);
    assert!(received.try_recv().is_err());
}

#[test]
#[ignore = "Changes the working directory, so it runs in its own process"]
fn long_path_in_a_separate_process() {
    let home = std::env::var_os("CANOPY_TEST_HOME").expect("run through isolated_run");
    let folder = Path::new(&home).join("d".repeat(150));
    let profile = Profile::resolve(|name| match name {
        crate::profile::VARIABLE => Some(folder.clone().into()),
        "HOME" => Some(home.clone()),
        _ => None,
    })
    .unwrap();
    let before = std::env::current_dir().unwrap();
    let (_lock, listener) = first(launch(&profile, &[], PATIENCE));
    assert!(profile.instance().join(SOCKET).exists());
    listener.serve(|request| {
        request.answer(Answer::Shown);
        true
    });
    assert_eq!(answered(launch(&profile, &[], PATIENCE)), Answer::Shown);
    assert_eq!(std::env::current_dir().unwrap(), before);
}

#[test]
#[ignore = "Changes the working directory, so it runs in its own process"]
fn no_way_back_in_a_separate_process() {
    let home = std::env::var_os("CANOPY_TEST_HOME").expect("run through isolated_run");
    let home = Path::new(&home);
    let started = home.join("started");
    let folder = home.join("d".repeat(150));
    for each in [&started, &folder] {
        fs::create_dir(each).unwrap();
    }
    let mode = |mode| fs::set_permissions(&started, Permissions::from_mode(mode)).unwrap();
    let here = || {
        let here = fs::metadata(".").unwrap();
        (here.dev(), here.ino())
    };
    std::env::set_current_dir(&started).unwrap();
    let before = here();

    // The folder can't be read, so it is never left.
    mode(0o300);
    let profile = Profile::resolve(|name| match name {
        crate::profile::VARIABLE => Some(folder.clone().into()),
        "HOME" => Some(home.into()),
        _ => None,
    })
    .unwrap();
    let refused = || match launch(&profile, &[], SHORT) {
        Err(reason) => assert_eq!(reason, STRANDED),
        Ok(_) => panic!("it should not have started"),
    };
    refused();
    assert_eq!(here(), before);
    // A launch that finds a running copy says the same.
    let lock = profile.claim().unwrap();
    refused();
    assert_eq!(here(), before);
    drop(lock);

    // The folder can't be entered again.
    mode(0o700);
    let result = at_socket(&profile.instance(), |path| {
        if path.is_absolute() {
            return Err(ErrorKind::InvalidInput.into());
        }
        mode(0o400);
        Ok(())
    });
    assert!(matches!(result, Err(Trouble::Stranded)));
    mode(0o700);
}

#[test]
fn a_path_too_long_for_a_socket_still_works() {
    for test in [
        "instance::tests::long_path_in_a_separate_process",
        "instance::tests::no_way_back_in_a_separate_process",
    ] {
        let output = crate::profile::tests::isolated_run(test, &Home::short(), "true");
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    }
}
