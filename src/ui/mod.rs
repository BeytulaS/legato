//! The window: a sidebar, the page for the current route, an optional queue, and the
//! now-playing bar under all three.

mod bar;
mod home;
mod icons;
mod now;
mod zen;
mod pages;
mod parts;
mod settings;

use rune::{Cursor, Cx, El, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, spacer, text, text_input};

use crate::app::{App, Route, Source};
use crate::model::{Kind, LIKED};
use parts::{BODY, CAPS, Effects, FIGURE, H2, SMALL, track_list};

/// The gap between the sheets, like the gaps between tiled windows.
const GAP: f32 = 6.0;

/// A pane of tinted glass over the ambient wash: the page and the queue sit on these. The
/// rim is lit from above, as glass catches light on its top edge. With glass turned off it is
/// a plain pane in the theme's background, which is one flat fill for the GPU where the glass
/// is three translucent layers the size of the pane.
fn sheet(s: &App) -> El {
    let p = &s.pal();
    let pane = col().h_full().radius(p.r(12.0)).clip_rounded(p.r(12.0)).shade(s, 8.0, 32.0, rune::Color::BLACK.alpha(0.22));
    if !s.settings.glass {
        return pane.fill(p.bg).border(1.0, p.line);
    }
    pane.fill(p.bg.alpha(0.7))
        .gradient(p.text.alpha(0.03), rune::Color::TRANSPARENT)
        .border_gradient(1.0, p.text.alpha(0.13), p.text.alpha(0.03))
}

/// What the glass sits on: the playing song's cover, blurred into a wash across the whole
/// window, or a soft glow of the theme's accent while nothing plays.
fn ambient(s: &App, cx: &Cx<App>) -> El {
    let p = &s.pal();
    let (grain, lost) = grain(p.panel, cx);
    let wash = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let thumb = s.queue.current().and_then(|t| t.thumb.as_deref());
    match thumb.and_then(|u| Some((s.art.blurred(u)?, s.art.brightness(u)))) {
        Some((blurred, brightness)) => {
            let dark = p.bg.luminance() < p.text.luminance();
            // The now-playing view sits straight on the wash, so it takes a little more colour.
            let target = if s.show_now || s.zen { 0.04 } else { 0.025 };
            let strength = if dark { crate::art::wash(brightness, target, 0.6) } else { 0.25 };
            // The window's own ground comes back through the colour, more of it in light themes,
            // where faint text would sink into the cover. It is the cover's opacity that holds
            // it back: a veil of the ground drawn over the wash comes to the same colours and
            // costs the GPU a second pass over the whole window.
            let ground = if dark { 0.35 } else { 0.55 };
            // The cover is blurred already (`Art::blurred`), so this is one picture to draw.
            // The grain over it takes back a little of its strength, which this makes up.
            let shown = strength * (1.0 - ground) / (1.0 - lost);
            // Two copies, the second larger, drift and breathe on loops of their own whose lengths
            // share no beat, so the colours keep crossing without the motion seeming to repeat.
            // Each takes a little over half the strength, and together they come to about one.
            let t = s.drift as f32;
            let wave = |period: f32, phase: f32| (t * std::f32::consts::TAU / period + phase).sin();
            // Each grows by moving its edges out rather than by `scale`: Rune redraws a scale
            // that keeps changing at the display's full rate until it holds still, which a drift
            // never does. The drift sets each step itself, so it lands at once, unsprung.
            let [w, h] = cx.layout_size("ground").unwrap_or([1600.0, 1000.0]);
            let layer = |dx: f32, dy: f32, grow: f32| {
                let (x, y) = (240.0 + (w + 480.0) * (grow - 1.0) / 2.0, 240.0 + (h + 480.0) * (grow - 1.0) / 2.0);
                el().pin(Some(dx - x), Some(dy - y), Some(-dx - x), Some(-dy - y)).pixels_fit(blurred, SurfaceFit::Fill).instant_changes()
            };
            wash.child(layer(140.0 * wave(47.0, 0.0), 90.0 * wave(59.0, 1.3), 1.08 + 0.05 * wave(37.0, 0.5)).opacity(shown * 0.55))
                .child(layer(-200.0 * wave(53.0, 3.1), -130.0 * wave(41.0, 0.7), 1.7 + 0.15 * wave(43.0, 2.0)).opacity(shown * 0.55))
                .child(grain)
        }
        None => wash
            .radial_gradient([0.1, 0.0], [900.0, 700.0], [(0.0, p.accent.alpha(0.16 / (1.0 - lost))), (1.0, p.accent.alpha(0.0))])
            .child(grain),
    }
}

thread_local! {
    /// The grain for the last ground it was made for.
    static GRAIN: std::cell::RefCell<Option<([u32; 3], rune::Pixels, f32)>> = const { std::cell::RefCell::new(None) };
}

/// Grain across the window, dithering the wash under it (`art::grain`), and how much of the
/// wash's strength it takes. It is tiled one texel to a device pixel: stretched, it would blur
/// into soft blotches that band as the wash does.
fn grain(ground: rune::Color, cx: &Cx<App>) -> (El, f32) {
    let key = [ground.r, ground.g, ground.b].map(f32::to_bits);
    let (pixels, opacity) = GRAIN.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.as_ref().is_none_or(|(k, ..)| *k != key) {
            let (rgba, opacity) = crate::art::grain([ground.r, ground.g, ground.b]);
            let pixels = rune::Pixels::new();
            pixels.set(crate::art::GRAIN, crate::art::GRAIN, rgba);
            *cell = Some((key, pixels, opacity));
        }
        let (_, pixels, opacity) = cell.as_ref().unwrap();
        (pixels.clone(), *opacity)
    });
    let tile = crate::art::GRAIN as f32 / cx.env().scale.max(0.5);
    let [w, h] = cx.layout_size("ground").unwrap_or([1600.0, 1000.0]);
    let mut layer = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    for y in 0..(h / tile).ceil().max(1.0) as usize {
        for x in 0..(w / tile).ceil().max(1.0) as usize {
            layer = layer.child(el().absolute(x as f32 * tile, y as f32 * tile).size(tile, tile).pixels_fit(&pixels, SurfaceFit::Fill).opacity(opacity));
        }
    }
    (layer, opacity)
}

pub fn view(s: &App, cx: &mut Cx<App>) -> El {
    s.settle_palette(cx.system_dark(), cx.accent());
    s.settle_scale(cx.env().scale);
    s.art.begin_pass();
    let p = &s.pal();
    cx.help_look(parts::tooltip(p, s.settings.shadows));
    if !s.settings.motion {
        // Every change lands at once, as it does when the system asks for less motion.
        cx.reduced_motion(true);
    }
    let mut ground = col().key("ground").w_full().h_full().fill(p.panel);
    if s.settings.wash {
        ground = ground.child(ambient(s, cx));
    }
    if s.zen {
        let mut root = ground.child(zen::view(s, cx));
        if s.show_help {
            root = root.child(help(s));
        }
        return root;
    }
    let mut body = row().w_full().grow(1.0).min_h(0.0).gap(GAP).pr(GAP).pt(GAP);
    if s.show_now {
        // The view shows the queue as a tab of its own.
        body = body.child(now::view(s, cx));
    } else {
        body = body.child(sidebar(s, cx)).child(sheet(s).grow(1.0).min_w(0.0).child(pages::main(s)));
        if s.show_queue {
            body = body.child(queue(s));
        }
    }
    let mut root = ground.child(body);
    if let Some((message, _)) = &s.notice {
        root = root.child(
            row().key("notice").w_full().px(20.0).py(10.0).gap(10.0).center_y().fill(p.raised.alpha(0.7))
                .child(el().size(6.0, 6.0).radius(3.0).fill(p.red))
                .child(text(message.clone()).font(BODY).color(p.text).grow(1.0))
                .child(text("Dismiss").key("dismiss").font(SMALL).color(p.dim).cursor(Cursor::Pointer)
                    .on_press(|s: &mut App| s.notice = None)),
        );
    }
    root = root.child(bar::view(s));
    if s.show_help {
        root = root.child(help(s));
    }
    if s.confirm_sign_out {
        root = root.child(confirm_sign_out(s));
    }
    if s.adding.is_some() {
        root = root.child(add_sheet(s));
    }
    root
}

/// Room at the top for the macOS window buttons, which Rune draws over the content: nothing on
/// Linux or in full screen, where `titlebar_inset` is 0.
fn traffic_lights(cx: &Cx<App>) -> f32 {
    if cx.titlebar_inset() > 0.0 { 20.0 } else { 0.0 }
}

fn nav_row(s: &App, key: &'static str, label: &str, glyph: &'static rune::Icon, on: bool) -> El {
    let p = &s.pal();
    row().key(key).h(36.0).px(10.0).gap(12.0).center_y().radius(p.r(8.0)).cursor(Cursor::Pointer)
        .fill(if on { p.text.alpha(0.09) } else { rune::Color::TRANSPARENT })
        .hover(p.text.alpha(0.06))
        .child(icon(glyph, 17.0).color(if on { p.accent } else { p.dim }))
        .child(text(label.to_string()).font(BODY).color(if on { p.text } else { p.dim }))
}

fn sidebar(s: &App, cx: &Cx<App>) -> El {
    let p = &s.pal();
    let liked = Route::Collection(Kind::Playlist, LIKED.into());
    let mut nav = col().gap(2.0)
        .child(nav_row(s, "nav-home", "Home", &icons::HOME, s.route == Route::Home)
            .on_press(|s: &mut App| s.go(Route::Home)))
        .child(nav_row(s, "nav-search", "Search", &icons::SEARCH, s.route == Route::Search)
            .on_press(|s: &mut App| s.go(Route::Search)));
    if s.signed_in {
        nav = nav
            .child(nav_row(s, "nav-library", "Library", &icons::LIBRARY, s.route == Route::Library)
                .on_press(|s: &mut App| s.go(Route::Library)))
            .child(nav_row(s, "nav-liked", "Liked songs", &icons::HEART, s.route == liked)
                .on_press(|s: &mut App| s.go(Route::Collection(Kind::Playlist, LIKED.into()))));
    }

    let mut playlists = col().key("sidebar-playlists").gap(1.0);
    for (i, item) in s.library.ready().map_or(&[][..], |l| &l.playlists).iter().enumerate() {
        let on = s.route == Route::Collection(Kind::Playlist, item.id.clone());
        let open = item.clone();
        playlists = playlists.child(
            row().key(format!("sidebar-playlist-{i}")).h(40.0).px(6.0).gap(10.0).center_y().radius(p.r(8.0)).cursor(Cursor::Pointer)
                .fill(if on { p.text.alpha(0.07) } else { rune::Color::TRANSPARENT })
                .hover(p.text.alpha(0.05))
                .child(parts::art(s, &item.thumb, 30.0, p.r(5.0)))
                .child(text(item.title.clone()).font(BODY).color(if on { p.text } else { p.dim }).truncate().grow(1.0).min_w(0.0))
                .on_press(move |s: &mut App| s.open(&open)),
        );
    }

    // Signing out deletes the cookie, and getting it back means copying a new one from a
    // browser, so it sits behind a small button and a question rather than a big row.
    let account = if s.signed_in {
        row().key("account").h(40.0).pl(10.0).pr(2.0).gap(12.0).center_y()
            .child(icon(&icons::USER, 17.0).color(p.dim))
            .child(text("Signed in").font(BODY).color(p.dim).grow(1.0))
            .child(parts::icon_button(s, "sign-out", "Sign out…", &icons::SIGN_OUT, 15.0, p.faint)
                .on_press(|s: &mut App| s.confirm_sign_out = true))
    } else {
        nav_row(s, "sign-in", "Sign in", &icons::USER, s.route == Route::SignIn).on_press(|s: &mut App| s.go(Route::SignIn))
    };

    let foot = col().gap(2.0)
        .child(nav_row(s, "nav-settings", "Settings", &icons::SETTINGS, s.route == Route::Settings)
            .on_press(|s: &mut App| s.go(Route::Settings)))
        .child(account);

    let mark = col().size(26.0, 26.0).radius(p.r(7.0)).center().fill(p.accent)
        .child(icon(&icons::LEGATO, 17.0).color(p.on_accent));
    let mut side = col().key("sidebar").w(232.0).h_full().padding(10.0).pt(8.0 + traffic_lights(cx)).gap(16.0)
        .child(row().h(40.0).px(8.0).gap(10.0).center_y()
            .child(mark)
            .child(text("Legato").font(H2).color(p.text)))
        .child(nav);
    if s.signed_in {
        side = side
            .child(text("PLAYLISTS").font(CAPS).color(p.faint).px(10.0).pt(4.0))
            .child(col().key("sidebar-scroll").grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(playlists));
    } else {
        side = side.child(spacer());
    }
    side.child(foot)
}

fn queue(s: &App) -> El {
    let p = &s.pal();
    let count = s.queue.tracks.len();
    let body = if count == 0 {
        col().grow(1.0).center().child(text("Nothing queued").font(BODY).color(p.faint))
    } else {
        track_list(s, Source::Queue, "queue".into(), None)
    };
    sheet(s).key("queue").w(340.0)
        .child(row().h(60.0).px(20.0).center_y().gap(8.0)
            .child(text("Queue").font(H2).color(p.text))
            .child(spacer())
            .child(text(format!("{count} SONGS")).font(CAPS).color(p.faint)))
        .child(body)
}

const KEYS: [(&str, &str); 17] = [
    ("Space", "Play or pause"),
    ("N  /  P", "Next or previous track"),
    ("←  /  →", "Seek 5 seconds"),
    ("+  /  -", "Volume"),
    ("L", "Like the current song"),
    ("A", "Add the current song to a playlist"),
    ("S", "Shuffle what's queued"),
    ("R", "Repeat: off, all, one"),
    ("Q", "Show or hide the queue"),
    ("F", "Now playing, with lyrics"),
    ("Z", "Zen: the cover and a wave that moves with the sound"),
    ("/  or  Ctrl+K", "Search"),
    ("Backspace", "Back"),
    ("Esc", "Leave the search field"),
    ("Ctrl+,", "Settings"),
    ("?", "This list"),
    ("Ctrl+Q", "Quit"),
];

/// A frosted card over a dimmed, blurred window, closed by pressing outside it or Esc. With
/// glass off the window is only dimmed, a little more to set the card apart.
fn overlay(s: &App, key: &'static str, card: El, close: fn(&mut App)) -> El {
    col().key(key).absolute(0.0, 0.0).w_full().h_full().center()
        .frost(s, 12.0, rune::Color::BLACK.alpha(0.4), rune::Color::BLACK.alpha(0.55))
        .on_press(move |s: &mut App| close(s))
        .child(card)
}

fn card(s: &App, key: &'static str) -> El {
    let p = &s.pal();
    col().key(key).padding(28.0).gap(20.0).radius(p.r(14.0))
        .frost(s, 30.0, p.raised.alpha(0.72), p.raised).border_gradient(1.0, p.text.alpha(0.18), p.text.alpha(0.04))
        .shade(s, 24.0, 64.0, rune::Color::BLACK.alpha(0.45))
        // Presses inside the card stay in it rather than closing the overlay.
        .on_press(|_: &mut App| {})
}

fn confirm_sign_out(s: &App) -> El {
    let p = &s.pal();
    let card = card(s, "sign-out-card").w(420.0)
        .child(text("Sign out?").font(H2).color(p.text))
        .child(text("Legato forgets the cookie it signed in with. To sign in again you'll copy a new one from your browser.")
            .font(BODY).color(p.dim).wrap())
        .child(row().gap(10.0).justify_end().w_full()
            .child(parts::button(s, "sign-out-cancel", "Cancel", None, false)
                .on_press(|s: &mut App| s.confirm_sign_out = false))
            .child(parts::button(s, "sign-out-confirm", "Sign out", Some(&icons::SIGN_OUT), true)
                .on_press(|s: &mut App| s.sign_out())));
    overlay(s, "sign-out-dialog", card, |s| s.confirm_sign_out = false)
}

/// Picks one of the account's playlists for a song, or names a new one to make with it.
fn add_sheet(s: &App) -> El {
    let p = &s.pal();
    let Some(track) = &s.adding else { return el() };
    let mut list = col().gap(2.0);
    let own: Vec<&crate::model::Item> = s.library.ready().map_or(Vec::new(), |l| l.own_playlists().collect());
    for (i, playlist) in own.iter().enumerate() {
        let pick = (*playlist).clone();
        list = list.child(row().key(format!("add-to-{i}")).role("button").label(playlist.title.clone())
            .h(52.0).px(8.0).gap(12.0).center_y().radius(p.r(8.0)).cursor(Cursor::Pointer).hover(p.text.alpha(0.07))
            .child(parts::art(s, &playlist.thumb, 38.0, p.r(6.0)))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(playlist.title.clone()).font(parts::STRONG).color(p.text).truncate())
                .child(text(playlist.subtitle.clone()).font(SMALL).color(p.dim).truncate()))
            .on_press(move |s: &mut App| s.add_to_playlist(&pick)));
    }
    let empty = match &s.library {
        crate::app::Load::Ready(_) if own.is_empty() => Some("You have no playlists yet. Name one below."),
        crate::app::Load::Ready(_) => None,
        crate::app::Load::Failed(_) => Some("Couldn't load your playlists. You can still make a new one."),
        _ => Some("Loading your playlists…"),
    };
    let field = text_input(&s.new_playlist, BODY).key("new-playlist-field").label("New playlist name").single_line().grow(1.0).min_w(0.0)
        .color(p.text).placeholder("New playlist name", p.faint)
        .on_edit(|s: &mut App| &mut s.new_playlist)
        .on_submit(|s: &mut App, _: &mut Tx| s.create_playlist());
    let mut card = card(s, "add-card").w(440.0).gap(16.0)
        .child(col().gap(4.0)
            .child(text("Add to playlist").font(H2).color(p.text))
            .child(text(format!("{} · {}", track.title, track.artist)).font(SMALL).color(p.dim).truncate()));
    card = match empty {
        Some(note) => card.child(text(note).font(BODY).color(p.faint).wrap()),
        None => card.child(col().key("add-list").w_full().max_h(330.0).scroll(ScrollSpec { stick_bottom: false }).child(list)),
    };
    card = card.child(row().w_full().gap(10.0).center_y()
        .child(row().h(40.0).px(12.0).center_y().grow(1.0).min_w(0.0).radius(p.r(10.0)).fill(p.text.alpha(0.06))
            .border_gradient(1.0, p.text.alpha(0.14), p.text.alpha(0.05))
            .child(icon(&icons::PLUS, 15.0).color(p.faint).mr(8.0))
            .child(field))
        .child(parts::button(s, "create-playlist", "Create", None, !s.new_playlist.text.trim().is_empty())
            .on_press(|s: &mut App| s.create_playlist())));
    overlay(s, "add-dialog", card, |s| s.adding = None)
}

fn help(s: &App) -> El {
    let p = &s.pal();
    let mut list = col().gap(10.0);
    for (keys, what) in KEYS {
        list = list.child(row().gap(16.0).center_y()
            .child(text(keys).font(FIGURE).color(p.accent).w(120.0))
            .child(text(what).font(BODY).color(p.text)));
    }
    let card = card(s, "help-card").w(400.0)
        .child(text("Keyboard").font(H2).color(p.text))
        .child(list);
    overlay(s, "help", card, |s| s.show_help = false)
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::view;
    use crate::app::{App, Playback, Route};
    use crate::fixtures;
    use crate::model::Kind;
    use crate::settings::{Quality, Settings};

    fn runtime(scene: fn(&mut App)) -> Runtime<App> {
        let mut app = App::new();
        scene(&mut app);
        let mut rt = Runtime::new(app, view, (1180.0, 1400.0), Env { system_dark: true, scale: 1.0 });
        rt.on_key = Some(crate::app::on_key);
        rt.frame(0.0);
        rt
    }

    fn click(rt: &mut Runtime<App>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn home_plays_picks_with_their_shelf_and_covers_alone_and_opens_pages() {
        let mut rt = runtime(fixtures::home);
        // Quick picks: the second column's first song, with the rest of the shelf after it.
        click(&mut rt, "home-0-4");
        assert_eq!(rt.state.queue.tracks.len(), 10);
        assert_eq!(rt.state.queue.current().unwrap().title, "Half a Summer");
        // A song's cover plays it alone, and its radio follows.
        click(&mut rt, "home-1-4");
        assert_eq!(rt.state.queue.tracks.len(), 1);
        assert_eq!(rt.state.queue.current().unwrap().title, "Night Bus North");
        click(&mut rt, "home-1-0");
        assert_eq!(rt.state.route, Route::Collection(Kind::Album, "Album-0".into()));
        click(&mut rt, "back");
        assert_eq!(rt.state.route, Route::Home);
    }

    #[test]
    fn a_chip_filters_home_and_pressing_it_again_clears_it() {
        let mut rt = runtime(fixtures::home);
        click(&mut rt, "chip-1");
        assert_eq!(rt.state.home_chip.as_deref(), Some("energize"));
        assert!(matches!(rt.state.home, crate::app::Load::Loading));
        click(&mut rt, "chip-1");
        assert_eq!(rt.state.home_chip, None, "the chips stay while the filtered page loads");
    }

    #[test]
    fn pressing_a_search_result_plays_it_alone() {
        let mut rt = runtime(fixtures::search);
        click(&mut rt, "song-3");
        assert_eq!(rt.state.queue.tracks.len(), 1);
        assert_eq!(rt.state.queue.current().unwrap().title, "Goldenrod");
        assert_eq!(rt.state.playback, Playback::Loading);
    }

    #[test]
    fn play_on_an_album_queues_it_from_the_top_and_next_moves_on() {
        let mut rt = runtime(fixtures::album);
        click(&mut rt, "play-all");
        assert_eq!(rt.state.queue.tracks.len(), 10);
        assert_eq!(rt.state.queue.current, Some(0));
        click(&mut rt, "next");
        assert_eq!(rt.state.queue.current, Some(1));
        click(&mut rt, "repeat");
        assert_eq!(rt.state.queue.repeat, crate::queue::Repeat::All);
    }

    #[test]
    fn a_card_opens_its_page_and_back_returns() {
        let mut rt = runtime(fixtures::search);
        click(&mut rt, "artist-0");
        assert_eq!(rt.state.route, Route::Artist("Artist-0".into()));
        click(&mut rt, "back");
        assert_eq!(rt.state.route, Route::Search);
        click(&mut rt, "nav-liked");
        assert_eq!(rt.state.route, Route::Collection(Kind::Playlist, "LM".into()));
    }

    #[test]
    fn the_queue_button_and_the_heart_work_from_the_bar() {
        let mut rt = runtime(fixtures::album);
        click(&mut rt, "queue-button");
        assert!(rt.state.show_queue);
        let liked = rt.state.queue.current().unwrap().liked;
        click(&mut rt, "like");
        assert_eq!(rt.state.queue.current().unwrap().liked, !liked);
    }

    #[test]
    fn signing_out_asks_first() {
        let mut rt = runtime(fixtures::library);
        click(&mut rt, "sign-out");
        assert!(rt.state.confirm_sign_out);
        click(&mut rt, "sign-out-cancel");
        assert!(!rt.state.confirm_sign_out);
        assert!(rt.state.signed_in);
        click(&mut rt, "sign-out");
        click(&mut rt, "sign-out-card");
        assert!(rt.state.confirm_sign_out, "a press inside the card leaves it open");
    }

    fn titles(rt: &Runtime<App>) -> Vec<String> {
        rt.state.collection.ready().unwrap().tracks.iter().map(|t| t.title.clone()).collect()
    }

    #[test]
    fn the_add_sheet_offers_only_owned_playlists_and_closes_on_a_pick() {
        let mut rt = runtime(fixtures::album);
        click(&mut rt, "add-3");
        assert_eq!(rt.state.adding.as_ref().unwrap().title, "Goldenrod");
        assert!(rt.find("add-to-2").is_some() && rt.find("add-to-3").is_none(), "three of five playlists are the account's");
        let ([x, y, _, _], _) = rt.presented("add-card").unwrap();
        rt.pointer_down(x + 8.0, y + 8.0);
        rt.pointer_up(x + 8.0, y + 8.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.adding.is_some(), "a press inside the sheet leaves it open");
        click(&mut rt, "create-playlist");
        assert!(rt.state.adding.is_some(), "a new playlist needs a name");
        click(&mut rt, "add-to-1");
        assert!(rt.state.adding.is_none());
        click(&mut rt, "add-current");
        assert_eq!(rt.state.adding.as_ref().unwrap().title, "Slow Orbit", "the bar adds the playing song");
    }

    #[test]
    fn only_an_owned_playlist_has_handles_and_crosses() {
        let rt = runtime(fixtures::album);
        assert!(rt.find("grip-0").is_none() && rt.find("remove-0").is_none());
        let mut rt = runtime(fixtures::playlist);
        click(&mut rt, "remove-1");
        assert_eq!(titles(&rt)[..2], ["Paper Lanterns", "Kitchen Radio"]);
        let own = rt.state.collection.ready().unwrap().own.clone().unwrap();
        assert_eq!(own[..2], ["entry-0", "entry-2"], "the entries follow their songs");
        assert!(rt.state.queue.current().is_some_and(|t| t.title == "Slow Orbit"), "the press didn't play the row");
    }

    #[test]
    fn dragging_a_handle_moves_the_song_where_it_is_dropped() {
        let mut rt = runtime(fixtures::playlist);
        let (x, y) = rt.find("grip-0").unwrap();
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        // Two and a bit rows down: over the third place.
        for step in 1..=10 {
            rt.pointer_move(x, y + 11.5 * step as f32);
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.dragging.map(|d| (d.from, d.to)), Some((0, 2)));
        let drawn = |rt: &Runtime<App>| ["entry-0", "entry-1", "entry-2", "entry-3"].map(|k| rt.presented(k).expect(k).0[1]);
        let held = drawn(&rt);
        rt.pointer_up(x, y + 115.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.dragging, None);
        // The drop doesn't jolt the list: each row starts from where it was drawn.
        for (before, after) in held.iter().zip(drawn(&rt)) {
            assert!((before - after).abs() < 4.0, "{held:?} became {:?}", drawn(&rt));
        }
        assert_eq!(titles(&rt)[..3], ["Slow Orbit", "Kitchen Radio", "Paper Lanterns"]);
        assert_eq!(rt.state.collection.ready().unwrap().own.as_ref().unwrap()[..3], ["entry-1", "entry-2", "entry-0"]);
        assert_eq!(rt.state.queue.tracks.len(), 10, "the drop didn't play anything");
    }

    #[test]
    fn resting_on_an_icon_button_names_it_and_its_key() {
        let mut rt = runtime(fixtures::album);
        let (x, y) = rt.find("shuffle").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
        let (tip, _) = rt.help_tooltip().expect("a tooltip after a rest");
        assert!(tip.starts_with("Shuffle the queue") && tip.contains('S'), "{tip:?}");
        let help = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.help);
        assert_eq!(help("repeat").as_deref().map(|h| h.starts_with("Repeat: ")), Some(true));
        assert!(help("like").is_some() && help("next").is_some() && help("play").is_some());
    }

    fn press(rt: &mut Runtime<App>, key: rune::Key) {
        rt.key(rune::KeyEvent { key, mods: Default::default() });
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn zen_shows_only_the_song_and_its_wave() {
        let mut rt = runtime(fixtures::album);
        press(&mut rt, rune::Key::Text("z".into()));
        assert!(rt.state.zen);
        for gone in ["play", "seek", "nav-home", "tracks-rows"] {
            assert!(rt.find(gone).is_none(), "{gone} shows in zen");
        }
        assert!(rt.find("zen-cover").is_some() && rt.find("zen-title").is_some());
        assert!(rt.presented("zen-wave").is_some());
        press(&mut rt, rune::Key::Escape);
        assert!(!rt.state.zen && rt.find("play").is_some());
    }

    #[test]
    fn zen_needs_something_playing() {
        let mut rt = runtime(fixtures::empty);
        press(&mut rt, rune::Key::Text("z".into()));
        assert!(!rt.state.zen);
    }

    #[test]
    fn settings_open_from_the_sidebar_and_a_press_changes_one() {
        let mut rt = runtime(fixtures::album);
        click(&mut rt, "nav-settings");
        assert_eq!(rt.state.route, Route::Settings);
        let defaults = rt.state.settings;
        click(&mut rt, "set-glass");
        assert_eq!(rt.state.settings, Settings { glass: false, ..defaults });
        click(&mut rt, "set-autoplay");
        click(&mut rt, "quality-saver");
        assert_eq!(rt.state.settings, Settings { glass: false, autoplay: false, quality: Quality::Saver, ..defaults });
        // One press turns off what is only for show, and the next brings all of it back.
        click(&mut rt, "set-effects");
        assert!(!rt.state.settings.any_effect());
        assert_eq!((rt.state.settings.autoplay, rt.state.settings.timed_lyrics), (false, true), "the rest is left alone");
        click(&mut rt, "set-effects");
        assert_eq!(rt.state.settings, Settings { autoplay: false, quality: Quality::Saver, ..defaults });
        click(&mut rt, "back");
        assert_eq!(rt.state.route, Route::Collection(Kind::Album, "Album-0".into()));
        rt.key(rune::KeyEvent { key: rune::Key::Command(','), mods: rune::Mods { cmd: true, ..Default::default() } });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.route, Route::Settings);
    }

    /// How many of the elements that have a key cast a shadow.
    fn shadows(rt: &Runtime<App>) -> usize {
        let keys = rt.elements().into_iter().filter_map(|e| e.key);
        keys.filter(|key| rt.presented_pose(key).is_some_and(|pose| !pose.shadows().is_empty())).count()
    }

    #[test]
    fn with_the_effects_off_nothing_of_them_is_drawn() {
        let full = runtime(fixtures::album);
        assert!(full.find("glow").is_some() && shadows(&full) > 0);
        let plain = runtime(fixtures::plain);
        assert!(plain.find("glow").is_none());
        assert_eq!(shadows(&plain), 0);
        // The page is all still there.
        assert!(plain.find("play-all").is_some() && plain.find("collection-Album-0-rows").is_some() && plain.find("seek").is_some());
    }

    #[test]
    fn zen_without_its_bars_is_a_still_picture() {
        let mut rt = runtime(fixtures::album);
        rt.update(|s, _| s.flip(|x| &mut x.bars));
        press(&mut rt, rune::Key::Text("z".into()));
        assert!(rt.state.zen && rt.find("zen-cover").is_some() && rt.find("zen-wave").is_none());
        // Sound that was measured before the wave went off moves nothing.
        rt.update(|s, _| { s.meter.shown = [1.0; 8]; s.meter.swell = 1.0; });
        let still = rt.presented("zen-cover").map(|(rect, _)| rect);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.presented("zen-cover").map(|(rect, _)| rect), still);
        // Turned back on with zen open, they show at once.
        rt.update(|s, _| s.flip(|x| &mut x.bars));
        rt.frame(1.0 / 60.0);
        assert!(rt.find("zen-wave").is_some());
        // And sound swells the cover past where it stood. Turning the wave on starts the meter
        // afresh, so the sound comes after.
        rt.update(|s, _| s.meter.swell = 1.0);
        rt.frame(1.0 / 60.0);
        let width = |r: Option<[f32; 4]>| r.map_or(0.0, |r| r[2]);
        assert!(width(rt.presented("zen-cover").map(|(rect, _)| rect)) > width(still) + 1.0);
    }

    #[test]
    fn dragging_the_seek_bar_scrubs_and_seeks_on_release() {
        let mut rt = runtime(fixtures::album);
        let ([x, y, w, _], _) = rt.presented("seek").unwrap();
        rt.pointer_down(x + w * 0.5, y + 9.0);
        rt.frame(1.0 / 60.0);
        let held = rt.state.scrub.expect("the bar holds the knob while pressed");
        assert!((held - 0.5).abs() < 0.02, "{held}");
        rt.pointer_up(x + w * 0.5, y + 9.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.scrub, None);
        assert!((rt.state.position - 122.5).abs() < 4.0, "{}", rt.state.position);
    }
}
