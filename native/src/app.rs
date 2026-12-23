//! Starts Canopy Pilot, or passes the launch to the copy that is already open.

use crate::{
    account_window::{Accounts, Event, Services, offer_quit},
    desktop,
    handoff::{self, Start},
    instance::{self, Answer, Launch, Listener, PATIENCE},
    placement::Placement,
    profile::Profile,
    settings::{self, Kept},
    system,
};
use gpui_kit::*;
use std::{ffi::OsString, path::Path, process::ExitCode};

/// `arguments` are the ones after the program name.
pub(crate) fn open(arguments: Vec<OsString>, services: Services) -> ExitCode {
    match handoff::start(arguments) {
        Start::Tree => tree(services),
        Start::Workspace(arguments) => workspace(arguments, services),
    }
}

fn profile() -> Result<Profile, ExitCode> {
    Profile::from_environment().map_err(refuse)
}

fn refuse(reason: String) -> ExitCode {
    eprintln!("Canopy Pilot did not start. {reason}");
    ExitCode::from(2)
}

/// Opens the tree the command line describes. It only reads the settings of the profile and writes
/// nothing there, so it runs beside a copy that has the profile open.
fn tree(services: Services) -> ExitCode {
    let profile = match profile() {
        Ok(profile) => profile,
        Err(code) => return code,
    };
    let tree = match (services.tree)() {
        Ok(tree) => tree,
        Err(e) => {
            eprintln!("Live pilot failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    run(Kept::read(&profile), None, |_| {}, |w, cx| Accounts::tree(profile, tree, w, cx));
    ExitCode::SUCCESS
}

fn workspace(arguments: Vec<String>, services: Services) -> ExitCode {
    let profile = match profile() {
        Ok(profile) => profile,
        Err(code) => return code,
    };
    match instance::launch(&profile, &arguments, PATIENCE) {
        Err(reason) => refuse(reason),
        Ok(Launch::Unanswered(problem)) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
        Ok(Launch::Running(Answer::Refused)) => {
            eprintln!("{}", handoff::REFUSED);
            ExitCode::from(2)
        }
        Ok(Launch::Running(_)) => {
            println!("Canopy Pilot is already open. Switched to its window.");
            ExitCode::SUCCESS
        }
        Ok(Launch::First(_lock, listener)) => {
            let placement = Placement::load(&profile);
            let window = placement.clone();
            let folder = profile.instance();
            let (send, events) = async_channel::unbounded();
            run(
                Kept::load(&profile),
                Some(window),
                move |_| receive(listener, &folder, send),
                move |w, cx| {
                    #[cfg(target_os = "linux")]
                    placement.settle(w);
                    let mut accounts = Accounts::workspace(profile, placement, services, w, cx);
                    accounts.listen(arguments, events, w, cx);
                    accounts
                },
            );
            ExitCode::SUCCESS
        }
    }
}

/// Starts the threads that pass on what comes from outside the app.
fn receive(listener: Option<Listener>, folder: &Path, send: async_channel::Sender<Event>) {
    match listener {
        Some(listener) => {
            let send = send.clone();
            listener.serve(move |request| send.try_send(Event::Launch(request)).is_ok());
        }
        None => eprintln!(
            "Canopy Pilot can't use the folder {}, so opening it again won't switch to this window. Everything else works. To fix this, quit, move that folder somewhere else, then open Canopy Pilot again.",
            folder.display()
        ),
    }
    let stop = move || {
        let _ = send.try_send(Event::Stop);
    };
    if system::on_signal(stop).is_err() {
        eprintln!(
            "Stopping Canopy Pilot with Ctrl-C won't save your tabs this time. Close its window to quit instead."
        );
    }
}

fn run(
    kept: Kept,
    placement: Option<Placement>,
    ready: impl FnOnce(&mut App) + 'static,
    create: impl FnOnce(&mut Window, &mut Context<Accounts>) -> Accounts + 'static,
) {
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            desktop::prepare(cx);
            offer_quit(cx);
            ready(cx);
            cx.spawn(async move |cx| {
                // A window that opened sooner could start in the wrong theme.
                let system = system::appearance(cx).await;
                let open = cx.update(|cx| {
                    settings::start(kept, system, cx);
                    let mut options = desktop::options(cx);
                    if let Some(placement) = placement {
                        placement.apply(&mut options, cx);
                    }
                    gpui_kit::open_window(options, cx, move |w, cx| {
                        desktop::take_focus(w);
                        settings::follow(w);
                        cx.new(|cx| {
                            #[cfg(test)]
                            tests::opened(w, cx);
                            create(w, cx)
                        })
                    })
                });
                if open.await.is_err() {
                    eprintln!("Live pilot failed to open window");
                    std::process::exit(1)
                }
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
