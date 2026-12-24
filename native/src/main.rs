#[cfg(feature = "pilot")]
mod account_roots;
#[cfg(feature = "pilot")]
mod account_store;
#[cfg(feature = "pilot")]
pub mod account_window;
#[cfg(feature = "pilot")]
mod accounts;
#[cfg(feature = "pilot")]
mod app;
mod commands;
mod desk;
mod desktop;
#[cfg(feature = "pilot")]
mod electron;
mod github;
#[cfg(feature = "pilot")]
mod handoff;
#[cfg(feature = "pilot")]
mod instance;
mod jira;
#[cfg(feature = "pilot")]
mod limits;
#[cfg(feature = "pilot")]
mod live;
mod look;
pub mod model;
#[cfg(feature = "pilot")]
mod network;
mod over;
mod palette;
#[cfg(feature = "pilot")]
mod pilot;
#[cfg(feature = "pilot")]
mod placement;
#[cfg(feature = "pilot")]
mod profile;
#[cfg(feature = "pilot")]
mod refresh;
#[cfg(feature = "pilot")]
mod saved_trees;
mod settings;
#[cfg(feature = "pilot")]
mod system;
#[cfg(all(target_os = "linux", feature = "pilot"))]
mod x11;

#[cfg(feature = "pilot")]
fn main() -> std::process::ExitCode {
    app::open(std::env::args_os().skip(1).collect(), Default::default())
}

#[cfg(not(feature = "pilot"))]
fn main() -> std::process::ExitCode {
    desktop::launch(std::env::args_os().skip(1), std::io::stderr(), start)
}

#[cfg(not(feature = "pilot"))]
fn start() {
    use desk::Desk;
    use gpui_kit::*;
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            desktop::prepare(cx);
            settings::start(Default::default(), cx.window_appearance(), cx);
            gpui_kit::open_window(desktop::options(cx), cx, move |w, cx| {
                desktop::take_focus(w);
                settings::follow(w);
                #[cfg(feature = "review")]
                let create = Desk::review;
                #[cfg(not(feature = "review"))]
                let create = Desk::new;
                cx.new(|cx| create(w, cx))
            })
            .detach_and_log_err(cx);
        });
}
