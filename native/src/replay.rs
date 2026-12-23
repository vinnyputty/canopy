#[cfg(feature = "pilot")]
mod account_roots;
#[cfg(feature = "pilot")]
mod account_store;
#[cfg(feature = "pilot")]
pub mod account_window;
#[cfg(feature = "pilot")]
mod accounts;
mod desk;
pub mod desktop;
mod github;
mod jira;
#[cfg(feature = "pilot")]
mod live;
pub mod model;
#[cfg(feature = "pilot")]
pub mod pilot;
#[cfg(feature = "pilot")]
mod profile;

fn main() -> std::process::ExitCode {
    desktop::launch(
        std::env::args_os().skip(1),
        std::io::stderr(),
        desk::replay::run,
    )
}
