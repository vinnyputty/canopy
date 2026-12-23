use super::on_signal;
use std::{
    io::{BufRead, BufReader},
    os::unix::process::{CommandExt, ExitStatusExt},
    process::{Child, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

/// Longer than a machine under load takes to deliver a signal, and shorter than `LAST_CALL`.
const SOON: Duration = Duration::from_secs(5);

#[test]
#[ignore = "Runs in processes the other tests start"]
fn a_busy_app() {
    assert!(std::env::var_os("CANOPY_TEST_BUSY").is_some());
    on_signal(|| println!("app: asked")).unwrap();
    println!("app: ready");
    std::thread::sleep(Duration::from_secs(30));
}

struct App {
    child: Child,
    output: BufReader<ChildStdout>,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl App {
    fn start() -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "system::tests::a_busy_app", "--ignored"])
            .arg("--nocapture")
            .env("CANOPY_TEST_BUSY", "1")
            .stdout(Stdio::piped());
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
        let mut child = command.spawn().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut app = Self { child, output };
        app.says("app: ready");
        app
    }
    fn says(&mut self, expected: &str) {
        let mut line = String::new();
        while !line.contains(expected) {
            line.clear();
            assert_ne!(self.output.read_line(&mut line).unwrap(), 0, "{expected}");
        }
    }
    /// Signals the one process this value started and has not yet waited for.
    fn signal(&mut self, signal: libc::c_int) {
        assert!(self.child.try_wait().unwrap().is_none(), "it already ended");
        // SAFETY: the child has not been waited for, so its ID cannot belong to another process.
        assert_eq!(unsafe { libc::kill(self.child.id() as i32, signal) }, 0);
    }
    /// The signal that ended the app.
    fn ended_by(&mut self) -> Option<i32> {
        let begun = Instant::now();
        while begun.elapsed() < SOON {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.signal();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the app is still running")
    }
}

#[test]
fn a_second_request_to_stop_ends_the_app_at_once() {
    for (first, second) in [
        (libc::SIGINT, libc::SIGINT),
        (libc::SIGTERM, libc::SIGTERM),
        (libc::SIGINT, libc::SIGTERM),
        (libc::SIGTERM, libc::SIGINT),
    ] {
        let mut app = App::start();
        app.signal(first);
        app.says("app: asked");
        app.signal(second);
        assert_eq!(app.ended_by(), Some(second));
    }
}

#[test]
fn a_closing_session_does_not_count_as_a_second_request() {
    for (first, second) in [
        (libc::SIGTERM, libc::SIGHUP),
        (libc::SIGHUP, libc::SIGHUP),
        (libc::SIGHUP, libc::SIGTERM),
    ] {
        let mut app = App::start();
        app.signal(first);
        app.says("app: asked");
        app.signal(second);
        std::thread::sleep(Duration::from_millis(300));
        assert!(app.child.try_wait().unwrap().is_none());
    }
}
