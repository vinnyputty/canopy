//! Quits a real AppKit app. It needs the main thread, which `cargo test` keeps for itself.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "system.rs"]
mod system;

#[cfg(target_os = "macos")]
fn main() {
    mac::main()
}

#[cfg(target_os = "macos")]
mod mac {
    use super::system::{
        mac::{Answer, before_quit, reply, take_owed},
        on_signal,
    };
    use gpui_kit::WindowingRequest;
    use objc2::{class, msg_send, runtime::AnyObject, sel};
    use std::{
        cell::Cell,
        io::{BufRead, BufReader, Read},
        process::{Command, ExitStatus, Stdio},
        rc::Rc,
        time::{Duration, Instant},
    };

    const CHILD: &str = "CANOPY_TEST_QUIT";
    const LONGEST: Duration = Duration::from_secs(20);
    /// `NSApplicationActivationPolicyProhibited`: not in the Dock, and never in front.
    const PROHIBITED: isize = 2;

    pub fn main() {
        if let Some(told) = std::env::var_os(CHILD) {
            return app(told == "signal");
        }
        let (said, status) = run("ask", None);
        assert_eq!(
            said,
            "asked: Cancel\nstill open\nasked: Later\nstill waiting\nasked: Later\nstill open\nclosing\n"
        );
        assert!(status.expect("the app did not quit").success());
        println!("test quitting_asks_the_app_first ... ok");
        let (said, status) = run("signal", Some("still waiting"));
        assert_eq!(said, "asked: Later\nstill waiting\ntold to stop\nclosing\n");
        assert!(status.expect("the app did not quit").success());
        println!("test a_signal_ends_an_app_that_owes_an_answer ... ok");
    }

    /// Runs the app and sends it SIGTERM once it says `until`. Returns all it said and how it ended.
    fn run(told: &str, until: Option<&str>) -> (String, Option<ExitStatus>) {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .env(CHILD, told)
            // GPUI saves this preference for good unless the app already has a value for it.
            .args(["-NSAutoFillHeuristicControllerEnabled", "NO"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut said = String::new();
        if let Some(until) = until {
            // The app ends by itself if this never comes.
            while !said.contains(until) && output.read_line(&mut said).unwrap() > 0 {}
            if child.try_wait().unwrap().is_none() {
                // SAFETY: the child has not been waited for, so its ID cannot belong to another
                // process.
                assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGTERM) }, 0);
            }
        }
        let begun = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if begun.elapsed() > LONGEST {
                child.kill().unwrap();
                child.wait().unwrap();
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        output.read_to_string(&mut said).unwrap();
        (said, status)
    }

    /// Quits the way the Dock and a logout do, from the run loop. A GPUI task would hold the main
    /// queue, and with it everything that could end a wait.
    fn terminate() {
        // SAFETY: AppKit's own way to quit, called on the main thread with no sender.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let nobody = std::ptr::null_mut::<AnyObject>();
            let _: () = msg_send![app, performSelector: sel!(terminate:), withObject: nobody, afterDelay: 0.0f64];
        }
    }

    fn app(signalled: bool) {
        gpui_kit::application()
            .with_windowing(WindowingRequest::Headless)
            .run(move |cx| {
                // SAFETY: called on the main thread with a policy AppKit defines.
                let hidden: bool = unsafe {
                    let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                    msg_send![app, setActivationPolicy: PROHIBITED]
                };
                assert!(hidden);
                let answer = Rc::new(Cell::new(Answer::Cancel));
                let may = answer.clone();
                assert!(before_quit(move || {
                    println!("asked: {:?}", may.get());
                    may.get()
                }));
                cx.on_app_quit(|_| {
                    println!("closing");
                    async {}
                })
                .detach();
                cx.spawn(async move |cx| {
                    let pause = async || {
                        cx.background_executor().timer(Duration::from_millis(100)).await
                    };
                    pause().await;
                    if signalled {
                        let (send, stopped) = async_channel::bounded(1);
                        on_signal(move || send.try_send(()).unwrap()).unwrap();
                        answer.set(Answer::Later);
                        terminate();
                        pause().await;
                        println!("still waiting");
                        let late = cx.background_executor().timer(LONGEST / 2);
                        let told = futures_lite::future::or(
                            async { stopped.recv().await.is_ok() },
                            async {
                                late.await;
                                false
                            },
                        );
                        if !told.await {
                            std::process::exit(1)
                        }
                        println!("told to stop");
                        assert!(take_owed());
                        reply(true);
                        return;
                    }
                    terminate();
                    pause().await;
                    println!("still open");
                    answer.set(Answer::Later);
                    terminate();
                    pause().await;
                    // AppKit asks about this one after it was told about the first.
                    terminate();
                    pause().await;
                    println!("still waiting");
                    assert!(take_owed());
                    reply(false);
                    pause().await;
                    println!("still open");
                    assert!(take_owed());
                    reply(true);
                    pause().await;
                    println!("AppKit did not quit");
                })
                .detach();
            });
    }
}
