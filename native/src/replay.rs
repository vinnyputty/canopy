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
pub mod desktop;
#[cfg(feature = "pilot")]
mod drafts;
#[cfg(feature = "pilot")]
mod electron;
mod fields;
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
#[cfg(all(test, feature = "pilot"))]
mod painted;
pub mod model;
#[cfg(feature = "pilot")]
mod network;
mod over;
mod palette;
#[cfg(feature = "pilot")]
pub mod pilot;
#[cfg(feature = "pilot")]
mod placement;
#[cfg(feature = "pilot")]
mod profile;
#[cfg(feature = "pilot")]
mod refresh;
#[cfg(feature = "pilot")]
mod saved_trees;
#[cfg(all(test, feature = "pilot"))]
mod name_tests;
mod settings;
#[cfg(feature = "pilot")]
mod system;
mod texts;
#[cfg(all(target_os = "linux", feature = "pilot"))]
mod x11;

fn main() -> std::process::ExitCode {
    desktop::launch(
        std::env::args_os().skip(1),
        std::io::stderr(),
        desk::replay::run,
    )
}
