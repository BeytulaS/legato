//! Legato: a small native YouTube Music player that follows the Omarchy theme.

mod api;
mod app;
mod art;
mod edit;
mod fixtures;
mod home;
mod lyrics;
mod meter;
mod model;
mod mpris;
mod player;
mod queue;
mod settings;
mod theme;
mod ui;

use rune::{AppSpec, ImageCache, Waker};

use app::{App, Services};

/// Runs once the window exists. A headless render stops after the image cache: it must not
/// start mpv, touch the network or claim the MPRIS name.
fn setup(s: &mut App, waker: Waker) {
    s.art.start(ImageCache::new(waker.clone()));
    if rune::tooling::headless_run().is_some() {
        return;
    }
    let wake = move || waker();
    s.settings = settings::Settings::load();
    s.services = Some(Services {
        api: api::Api::spawn(wake.clone()),
        player: player::Player::spawn(s.volume, s.settings.quality, wake.clone()),
        theme: theme::watch(wake.clone()),
        mpris: mpris::Mpris::spawn(wake),
    });
    if let Some(services) = &s.services {
        services.mpris.volume(s.volume);
    }
    // `legato some words` opens on a search for them.
    let query = rune::extra_args().join(" ");
    if !query.trim().is_empty() {
        s.query.replace_text(query.trim());
        s.run_search();
    }
}

fn main() {
    // Matches the .desktop file, so the launcher and Hyprland rules know the window.
    rune::set_app_id("legato");
    settings::move_old_config();
    // Drop the state on quit, which is what stops mpv.
    rune::orderly_exit();
    rune::run(AppSpec::<App> {
        min_size: Some((820.0, 520.0)),
        scenes: &[
            ("empty", fixtures::empty),
            ("home", fixtures::home),
            ("search", fixtures::search),
            ("album", fixtures::album),
            ("playlist", fixtures::playlist),
            ("add", fixtures::add),
            ("artist", fixtures::artist),
            ("library", fixtures::library),
            ("queue", fixtures::queue),
            ("sign-in", fixtures::sign_in),
            ("help", fixtures::help),
            ("sign-out", fixtures::sign_out),
            ("now", fixtures::now),
            ("now-queue", fixtures::now_queue),
            ("zen", fixtures::zen),
            ("light", fixtures::light),
            ("settings", fixtures::settings),
            ("plain", fixtures::plain),
        ],
        setup: Some(setup),
        poll: Some(app::poll),
        on_key: Some(app::on_key),
        ..AppSpec::new("Legato", (1180.0, 760.0), App::new, ui::view)
    });
}
