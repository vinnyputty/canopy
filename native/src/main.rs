#[cfg(feature = "pilot")]
mod account_roots;
#[cfg(feature = "pilot")]
mod account_store;
#[cfg(feature = "pilot")]
pub mod account_window;
#[cfg(feature = "pilot")]
mod accounts;
mod desk;
mod desktop;
mod github;
mod jira;
#[cfg(feature = "pilot")]
mod live;
pub mod model;
#[cfg(feature = "pilot")]
mod pilot;
#[cfg(feature = "pilot")]
mod profile;

#[cfg(not(feature = "pilot"))]
use desk::Desk;
use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};

fn main() -> std::process::ExitCode {
    #[cfg(feature = "pilot")]
    {
        let routing = desktop::launch(std::env::args_os().skip(1), std::io::stderr(), || {});
        if routing != std::process::ExitCode::SUCCESS {
            return routing;
        }
        let profile = match profile::Profile::from_environment() {
            Ok(profile) => profile,
            Err(e) => {
                eprintln!("Canopy Pilot did not start. {e}");
                return std::process::ExitCode::from(2);
            }
        };
        let initial = if std::env::args_os().len() <= 2 {
            None
        } else {
            match pilot::connect() {
                Ok(initial) => Some(initial),
                Err(e) => {
                    eprintln!("Live pilot failed: {e}");
                    return std::process::ExitCode::FAILURE;
                }
            }
        };
        start(profile, initial);
        std::process::ExitCode::SUCCESS
    }
    #[cfg(not(feature = "pilot"))]
    desktop::launch(std::env::args_os().skip(1), std::io::stderr(), start)
}

fn start(
    #[cfg(feature = "pilot")] profile: profile::Profile,
    #[cfg(feature = "pilot")] initial: Option<account_window::Tree>,
) {
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let open = gpui_kit::open_window(desktop::options(cx), cx, move |w, cx| {
                #[cfg(feature = "pilot")]
                let create = move |w: &mut Window, cx: &mut Context<account_window::Accounts>| {
                    account_window::Accounts::new(profile, w, cx, initial)
                };
                #[cfg(all(feature = "review", not(feature = "pilot")))]
                let create = Desk::review;
                #[cfg(not(any(feature = "review", feature = "pilot")))]
                let create = Desk::new;
                cx.new(|cx| create(w, cx))
            });
            #[cfg(not(feature = "pilot"))]
            open.detach_and_log_err(cx);
            #[cfg(feature = "pilot")]
            cx.spawn(async move |cx| {
                if open.await.is_err() {
                    eprintln!("Live pilot failed to open window");
                    std::process::exit(1)
                }
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
}
