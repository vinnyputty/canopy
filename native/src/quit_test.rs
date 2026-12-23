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
    use super::system::mac::before_quit;
    use gpui_kit::WindowingRequest;
    use objc2::{class, msg_send, runtime::AnyObject};
    use std::{
        cell::Cell,
        io::Read,
        process::{Command, Stdio},
        rc::Rc,
        time::{Duration, Instant},
    };

    const CHILD: &str = "CANOPY_TEST_QUIT";
    const LONGEST: Duration = Duration::from_secs(20);
    /// `NSApplicationActivationPolicyProhibited`: not in the Dock, and never in front.
    const PROHIBITED: isize = 2;

    pub fn main() {
        if std::env::var_os(CHILD).is_some() {
            return app();
        }
        let mut child = Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            // GPUI saves this preference for good unless the app already has a value for it.
            .args(["-NSAutoFillHeuristicControllerEnabled", "NO"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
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
        let mut said = String::new();
        child.stdout.unwrap().read_to_string(&mut said).unwrap();
        assert_eq!(said, "asked\nstill open\nasked\nclosing\n");
        assert!(status.expect("the app did not quit").success());
        println!("test quitting_asks_the_app_first ... ok");
    }

    fn terminate() {
        // SAFETY: AppKit's own way to quit, called on the main thread with no sender.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, terminate: std::ptr::null_mut::<AnyObject>()];
        }
    }

    fn app() {
        gpui_kit::application()
            .with_windowing(WindowingRequest::Headless)
            .run(|cx| {
                // SAFETY: called on the main thread with a policy AppKit defines.
                let hidden: bool = unsafe {
                    let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                    msg_send![app, setActivationPolicy: PROHIBITED]
                };
                assert!(hidden);
                let allowed = Rc::new(Cell::new(false));
                let may = allowed.clone();
                assert!(before_quit(move || {
                    println!("asked");
                    may.get()
                }));
                cx.on_app_quit(|_| {
                    println!("closing");
                    async {}
                })
                .detach();
                cx.spawn(async move |cx| {
                    let pause = cx.background_executor().timer(Duration::from_millis(100));
                    pause.await;
                    terminate();
                    println!("still open");
                    allowed.set(true);
                    terminate();
                    println!("AppKit did not quit");
                })
                .detach();
            });
    }
}
