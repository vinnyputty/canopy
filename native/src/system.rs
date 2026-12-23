//! What the system asks of the app: to stop, and to look light or dark.

#[cfg(any(target_os = "linux", test))]
use gpui_kit::AppContext as _;
use gpui_kit::{AsyncApp, WindowAppearance};
use std::{
    io::{self, Read},
    os::{fd::IntoRawFd, unix::net::UnixStream},
    sync::atomic::{AtomicBool, AtomicI32, Ordering},
    thread,
    time::Duration,
};

/// How long the app may take to save and leave after a signal, even if its window has hung.
pub const LAST_CALL: Duration = Duration::from_secs(15);

static WAKE: AtomicI32 = AtomicI32::new(-1);
static ASKED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
use libc::__errno_location as errno;
#[cfg(target_os = "macos")]
use libc::__error as errno;

extern "C" fn wake(signal: libc::c_int) {
    // SAFETY: only calls that are safe inside a signal handler, and errno is put back.
    unsafe {
        let before = *errno();
        // A closing terminal or session sends SIGHUP on top of another signal, so SIGHUP doesn't
        // mean that someone is tired of waiting.
        if signal != libc::SIGHUP && ASKED.swap(true, Ordering::Relaxed) {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
        libc::write(WAKE.load(Ordering::Relaxed), [0u8].as_ptr().cast(), 1);
        *errno() = before;
    }
}

/// Calls `stop` once when the process is told to end, and ends it if that takes too long. A second
/// Ctrl-C or SIGTERM ends it at once.
pub fn on_signal(stop: impl FnOnce() + Send + 'static) -> io::Result<()> {
    let (mut woken, writer) = UnixStream::pair()?;
    writer.set_nonblocking(true)?;
    WAKE.store(writer.into_raw_fd(), Ordering::Relaxed);
    thread::Builder::new().spawn(move || {
        while matches!(woken.read(&mut [0]), Err(error) if error.kind() == io::ErrorKind::Interrupted)
        {}
        stop();
        thread::sleep(LAST_CALL);
        // SAFETY: ends the process without running code that could wait for the hung window.
        unsafe { libc::_exit(1) }
    })?;
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: `action` is fully initialized and `wake` is safe to run at any point.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            libc::sigaction(signal, std::ptr::null(), &mut action);
            // Whoever started the app chose to keep this signal from it, as `nohup` does.
            if action.sa_sigaction == libc::SIG_IGN {
                continue;
            }
            action.sa_sigaction = wake as extern "C" fn(libc::c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            if libc::sigaction(signal, &action, std::ptr::null_mut()) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub async fn appearance(cx: &mut AsyncApp) -> WindowAppearance {
    cx.update(|cx| cx.window_appearance())
}

/// Whether the desktop is light or dark. A desktop without a settings portal, or one that doesn't
/// answer in time, counts as light until GPUI hears otherwise.
#[cfg(target_os = "linux")]
pub async fn appearance(cx: &mut AsyncApp) -> WindowAppearance {
    soon(async { preference(portal::Settings::new().await).await }, cx).await
}

#[cfg(any(target_os = "linux", test))]
use ashpd::desktop::settings as portal;

/// How long the first window waits to learn whether the desktop is light or dark.
#[cfg(any(target_os = "linux", test))]
const PORTAL: Duration = Duration::from_millis(300);

#[cfg(any(target_os = "linux", test))]
async fn soon(
    answer: impl Future<Output = Option<WindowAppearance>> + Send + 'static,
    cx: &mut AsyncApp,
) -> WindowAppearance {
    let late = cx.background_executor().timer(PORTAL);
    let answer = futures_lite::future::or(cx.background_spawn(answer), async {
        late.await;
        None
    });
    match answer.await {
        Some(appearance) => appearance,
        None => cx.update(|cx| cx.window_appearance()),
    }
}

#[cfg(any(target_os = "linux", test))]
async fn preference(
    desktop: Result<portal::Settings, ashpd::Error>,
) -> Option<WindowAppearance> {
    use portal::ColorScheme::*;
    Some(match desktop.ok()?.color_scheme().await.ok()? {
        PreferDark => WindowAppearance::Dark,
        PreferLight | NoPreference => WindowAppearance::Light,
    })
}

#[cfg(target_os = "macos")]
pub mod mac {
    use objc2::{
        ffi,
        runtime::{AnyClass, AnyObject, Imp, Sel},
        sel,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    /// AppKit's `NSApplicationTerminateReply`.
    #[derive(Clone, Copy, Debug, PartialEq)]
    #[repr(usize)]
    pub enum Answer {
        /// This also cancels a logout.
        Cancel = 0,
        Now = 1,
        /// AppKit keeps the logout waiting until `reply`.
        Later = 2,
    }

    type May = Rc<dyn Fn() -> Answer>;
    thread_local! {
        static MAY_QUIT: RefCell<Option<May>> = const { RefCell::new(None) };
        /// Whether AppKit still waits for `reply`.
        static OWED: Cell<bool> = const { Cell::new(false) };
    }

    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        let may = MAY_QUIT.with(|may| may.borrow().clone());
        let answer = may.map_or(Answer::Now, |may| may());
        if answer == Answer::Later {
            OWED.set(true);
        }
        answer as usize
    }

    /// Whether AppKit waits for `reply`. The caller now owes it exactly one.
    #[must_use]
    pub fn take_owed() -> bool {
        OWED.replace(false)
    }

    /// Lets the app go or cancels, after `Answer::Later`.
    #[cfg(not(test))]
    pub fn reply(go: bool) {
        use objc2::{class, msg_send};
        // SAFETY: AppKit documents this method for this purpose, and only the main thread has a
        // question to answer.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, replyToApplicationShouldTerminate: go];
        }
    }
    #[cfg(test)]
    pub fn reply(go: bool) {
        REPLIES.with_borrow_mut(|replies| replies.push(go));
    }
    #[cfg(test)]
    thread_local! {
        /// What AppKit was told, because tests have no app that could quit.
        pub static REPLIES: RefCell<Vec<bool>> = const { RefCell::new(vec![]) };
    }

    /// Asks `may` before the Dock, the menu or a logout quits the app. GPUI's app delegate only
    /// hears about it afterwards. Returns whether AppKit will ask.
    #[must_use]
    pub fn before_quit(may: impl Fn() -> Answer + 'static) -> bool {
        MAY_QUIT.with(|cell| *cell.borrow_mut() = Some(Rc::new(may)));
        AnyClass::get(c"GPUIApplicationDelegate").is_some_and(add_question)
    }

    fn add_question(class: &AnyClass) -> bool {
        let question = sel!(applicationShouldTerminate:);
        let method: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize =
            should_terminate;
        // SAFETY: the function has the signature AppKit documents for this method, which returns
        // an unsigned integer and takes one object. A class that already has it is left alone.
        unsafe {
            ffi::class_addMethod(
                std::ptr::from_ref(class).cast_mut(),
                question,
                std::mem::transmute::<_, Imp>(method),
                c"Q@:@".as_ptr(),
            );
        }
        class
            .instance_method(question)
            .is_some_and(|known| known.implementation() as usize == method as usize)
    }

    /// Asks the way AppKit does.
    #[cfg(test)]
    pub fn ask() -> Answer {
        use objc2::msg_send;
        // SAFETY: the method ignores its receiver and argument.
        let answer: usize = unsafe {
            let class = AnyClass::get(c"GPUIApplicationDelegate").unwrap();
            let delegate: *mut AnyObject = msg_send![class, new];
            let nobody = std::ptr::null_mut::<AnyObject>();
            msg_send![delegate, applicationShouldTerminate: nobody]
        };
        let known = [Answer::Cancel, Answer::Now, Answer::Later];
        known.into_iter().find(|known| *known as usize == answer).unwrap()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use objc2::runtime::ClassBuilder;

        #[test]
        fn quitting_asks_first() {
            for (may, owed) in [
                (Answer::Cancel, false),
                (Answer::Later, true),
                (Answer::Now, false),
            ] {
                assert!(before_quit(move || may));
                assert_eq!(ask(), may);
                assert_eq!((take_owed(), take_owed()), (owed, false));
            }
        }

        extern "C-unwind" fn always(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
            Answer::Now as usize
        }

        #[test]
        fn a_question_that_cannot_be_added_is_reported() {
            let mut other =
                ClassBuilder::new(c"CanopyTestDelegate", objc2::class!(NSObject)).unwrap();
            // SAFETY: the function has the signature AppKit documents for this method.
            unsafe {
                other.add_method(
                    sel!(applicationShouldTerminate:),
                    always as extern "C-unwind" fn(_, _, _) -> _,
                )
            };
            assert!(!add_question(other.register()));
        }
    }
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
