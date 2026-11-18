//! The main pane: the search field over the page for the current route.

use rune::{Color, Cursor, El, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, spacer, text, text_input};

use super::icons;
use super::parts::{BODY, CAPS, Effects, GRIP, H1, HEART, LEAD, SMALL, TIME, art, button, byline, editable, heading, icon_button, message, shelf, track_list, track_row};
use crate::app::{App, Load, Route, Source};
use crate::model::{Credit, Item, Kind, LIKED};

pub fn main(s: &App) -> El {
    let page = match &s.route {
        Route::Home => super::home::view(s),
        Route::Search => search(s),
        Route::Library => library(s),
        Route::Collection(..) => collection(s),
        Route::Artist(_) => artist(s),
        Route::SignIn => sign_in(s),
        Route::Settings => super::settings::view(s),
    };
    let mut main = col().key("main").grow(1.0).min_w(0.0).h_full();
    if let Some(glow) = glow(s) {
        main = main.child(glow);
    }
    // The bar is drawn last, over the page, so what scrolls under it shows through frosted.
    // The bar sits inside the sheet's rim, so the page starts below the rim too: what scrolls
    // up must not show, sharp, in the line between them.
    main.child(page.mt(1.0)).child(top_bar(s))
}

/// The height of the frosted top bar; every page leaves this much room above its content.
pub const TOP: f32 = 64.0;

/// The cover of the open album, playlist or artist, blurred into a wash of its colours behind
/// the top of the page, so each page takes on the look of its music.
fn glow(s: &App) -> Option<El> {
    if !s.settings.wash {
        return None;
    }
    let thumb = match &s.route {
        Route::Collection(..) => s.collection.ready()?.thumb.as_ref(),
        Route::Artist(_) => s.artist.ready()?.thumb.as_ref(),
        _ => None,
    }?;
    let blurred = s.art.blurred(thumb)?;
    let strength = crate::art::wash(s.art.brightness(thumb), 0.05, 0.6);
    // The cover is blurred already (`Art::blurred`), which leaves the wash's own edges sharp, so
    // its right and bottom fade out over `FEATHER` points and it ends in the glass without a seam.
    // The other two edges lie outside the sheet.
    const FEATHER: f32 = 260.0;
    Some(el().key("glow").absolute(-120.0, -320.0).size(1800.0 + FEATHER / 2.0, 680.0 + FEATHER / 2.0)
        .clip_fade(0.0, 0.0, FEATHER, FEATHER)
        .child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pixels_fit(blurred, SurfaceFit::Fill).opacity(strength)))
}

fn top_bar(s: &App) -> El {
    let p = &s.pal();
    let field = text_input(&s.query, BODY).key("search-field").label("Search").single_line().grow(1.0).min_w(0.0)
        .color(p.text).placeholder("Search songs, albums, artists", p.faint)
        .on_edit(|s: &mut App| &mut s.query)
        .on_input_change(|s: &mut App, tx: &mut Tx| s.search_changed(tx))
        .on_submit(|s: &mut App, _: &mut Tx| s.run_search());
    let back = if s.back.is_empty() {
        el().size(36.0, 36.0)
    } else {
        icon_button(s, "back", "Back", &icons::BACK, 20.0, p.dim).help_keys(["Backspace"]).on_press(|s: &mut App| s.go_back())
    };
    // The bar's blur paints its own box, not the sheet's, so it takes the sheet's top corners
    // and sits a point inside its rim, which stays visible round the top. With glass off it is
    // the sheet's own colour, and the page goes under it unseen.
    let corner = (p.r(12.0) - 1.0).max(0.0);
    row().key("top-bar").pin(Some(1.0), Some(1.0), Some(1.0), None).h(TOP - 1.0).px(17.0).gap(8.0).center_y()
        .corners([corner, corner, 0.0, 0.0]).frost(s, 24.0, p.bg.alpha(0.12), p.bg).border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.06))
        .child(back)
        .child(row().key("search-box").h(40.0).px(14.0).gap(10.0).center_y().grow(1.0).max_w(520.0)
            .radius(p.r(12.0)).fill(p.text.alpha(0.06)).border_gradient(1.0, p.text.alpha(0.14), p.text.alpha(0.05))
            .child(icon(&icons::SEARCH, 15.0).color(p.faint))
            .child(field))
        .child(spacer())
        .child(icon_button(s, "help-button", "Keyboard shortcuts", &icons::HELP, 18.0, p.faint).help_keys(["?"])
            .on_press(|s: &mut App| s.show_help = !s.show_help))
}

/// A page that scrolls as one column.
pub fn scroll_page(key: String, content: El) -> El {
    col().key(key).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
        .child(content.w_full().px(22.0).pt(TOP).pb(28.0).gap(32.0))
}

fn search(s: &App) -> El {
    let found = match &s.search {
        Load::Idle => return message(s, "Find something to play", "Press / and type a song, an album or an artist."),
        Load::Loading => return message(s, "Searching…", &s.searched),
        Load::Failed(e) => return message(s, "Search didn't work", e),
        Load::Ready(found) => found,
    };
    if found.songs.is_empty() && found.albums.is_empty() && found.artists.is_empty() && found.playlists.is_empty() {
        return message(s, "Nothing found", &format!("No results for “{}”.", s.searched));
    }
    let mut page = col();
    if !found.songs.is_empty() {
        let mut songs = col().w_full().child(heading(s, "Songs").pb(10.0));
        for (i, track) in found.songs.iter().enumerate().take(8) {
            songs = songs.child(track_row(s, Source::Search, i, track).key(format!("song-{i}")));
        }
        page = page.child(songs);
    }
    let shelves = [("Albums", "album", &found.albums), ("Artists", "artist", &found.artists), ("Playlists", "playlist", &found.playlists)];
    for (title, key, items) in shelves {
        if !items.is_empty() {
            page = page.child(shelf(s, title, key, &items[..items.len().min(6)]));
        }
    }
    scroll_page(format!("search-{}", s.searched), page)
}

fn library(s: &App) -> El {
    let library = match &s.library {
        Load::Idle | Load::Loading => return message(s, "Loading your library…", ""),
        Load::Failed(e) => return message(s, "Couldn't load your library", e),
        Load::Ready(library) => library,
    };
    let liked = Item {
        kind: Kind::Playlist,
        id: LIKED.into(),
        title: "Liked songs".into(),
        subtitle: "Everything you've liked".into(),
        thumb: None,
    };
    let playlists: Vec<Item> = std::iter::once(liked).chain(library.playlists.iter().cloned()).collect();
    let mut page = col().child(shelf(s, "Playlists", "lib-playlist", &playlists));
    if !library.albums.is_empty() {
        page = page.child(shelf(s, "Albums", "lib-album", &library.albums));
    }
    if !library.artists.is_empty() {
        page = page.child(shelf(s, "Artists", "lib-artist", &library.artists));
    }
    scroll_page("library".into(), page)
}

fn hero(s: &App, thumb: &Option<String>, round: bool, kind: &str, title: &str, subtitle: &str, credits: &[Credit], source: Source) -> El {
    let p = &s.pal();
    const SIZE: f32 = 212.0;
    let has_tracks = !s.tracks(source).is_empty();
    let mut actions = row().gap(10.0).pt(10.0);
    if has_tracks {
        actions = actions
            .child(button(s, "play-all", "Play", Some(&icons::PLAY), true)
                .on_press(move |s: &mut App| s.play_from(source, 0)))
            .child(button(s, "shuffle-all", "Shuffle", Some(&icons::SHUFFLE), false)
                .on_press(move |s: &mut App| {
                    s.play_from(source, 0);
                    s.queue.shuffle_upcoming();
                }));
    }
    row().w_full().gap(28.0).px(8.0).pt(12.0).pb(26.0).items_end()
        .child(art(s, thumb, SIZE, if round { SIZE / 2.0 } else { p.r(12.0) }).shade(s, 18.0, 56.0, Color::BLACK.alpha(0.45)))
        .child(col().grow(1.0).min_w(0.0).gap(8.0)
            .child(text(kind.to_string()).font(CAPS).color(p.accent))
            .child(text(title.to_string()).font(H1).color(p.text).max_lines(2))
            .child(byline(s, subtitle.to_string(), credits, BODY, p.dim))
            .child(actions))
}

fn collection_hero(s: &App) -> El {
    let Some(c) = s.collection.ready() else { return el() };
    let kind = if c.kind == Kind::Album { "ALBUM" } else { "PLAYLIST" };
    let p = &s.pal();
    let label = |t: &str| text(t.to_string()).font(CAPS).color(p.faint);
    // The same columns as the rows under it, which have a handle and a cross on a playlist
    // the account owns.
    let own = editable(s, Source::Collection);
    let mut columns = row().w_full().h(30.0).px(10.0).gap(14.0).center_y();
    if own {
        columns = columns.pl(0.0).gap(8.0).child(el().w(GRIP));
    }
    columns = columns
        .child(row().w(LEAD).justify_end().child(label("#")))
        .child(label("TITLE").grow(3.0).min_w(0.0));
    if c.kind != Kind::Album {
        columns = columns.child(label("ALBUM").grow(2.0).min_w(0.0));
    }
    if s.signed_in {
        columns = columns.child(el().w(HEART));
    }
    columns = columns.child(el().w(HEART));
    if own {
        columns = columns.child(el().w(HEART));
    }
    columns = columns.child(row().w(TIME).justify_end().child(icon(&icons::CLOCK, 13.0).color(p.faint)));
    col().w_full().pt(TOP)
        .child(hero(s, &c.thumb, false, kind, &c.title, &c.subtitle, &c.artists, Source::Collection))
        .child(col().w_full().pb(6.0).child(columns).child(el().w_full().h(1.0).fill(p.line)))
}

fn collection(s: &App) -> El {
    match &s.collection {
        Load::Idle | Load::Loading => message(s, "Loading…", ""),
        Load::Failed(e) => message(s, "Couldn't open this", e),
        Load::Ready(c) => track_list(s, Source::Collection, format!("collection-{}", c.id), Some(collection_hero)),
    }
}

fn artist(s: &App) -> El {
    let a = match &s.artist {
        Load::Idle | Load::Loading => return message(s, "Loading…", ""),
        Load::Failed(e) => return message(s, "Couldn't open this artist", e),
        Load::Ready(a) => a,
    };
    let mut page = col().child(hero(s, &a.thumb, true, "ARTIST", &a.name, &a.subtitle, &[], Source::Artist));
    if !a.songs.is_empty() {
        let mut songs = col().w_full().child(heading(s, "Top songs").pb(10.0));
        for (i, track) in a.songs.iter().enumerate().take(8) {
            songs = songs.child(track_row(s, Source::Artist, i, track).key(format!("top-{i}")));
        }
        page = page.child(songs);
    }
    if !a.albums.is_empty() {
        page = page.child(shelf(s, "Albums", "artist-album", &a.albums));
    }
    if !a.singles.is_empty() {
        page = page.child(shelf(s, "Singles & EPs", "artist-single", &a.singles));
    }
    scroll_page(format!("artist-{}", a.id), page)
}

/// A private window matters: a normal browser keeps refreshing Google's session cookies, and
/// each refresh retires the copy pasted here. A private window that is closed never does.
const STEPS: [&str; 5] = [
    "Open a private window, go to music.youtube.com and sign in.",
    "Open the developer tools (F12), go to the Network tab and reload the page.",
    "Click a request to music.youtube.com whose name starts with “browse”, and find “Cookie” under Request Headers.",
    "Copy the whole value of that header and paste it below.",
    "Close the private window without signing out, so the session stays as you copied it.",
];

fn sign_in(s: &App) -> El {
    let p = &s.pal();
    let mut steps = col().gap(10.0);
    for (i, step) in STEPS.iter().enumerate() {
        steps = steps.child(row().gap(12.0)
            .child(text(format!("{}", i + 1)).font(super::parts::FIGURE).color(p.accent).w(22.0).h(22.0).align(rune::Align::Center).radius(11.0).fill(p.accent.alpha(0.12)).pt(3.0))
            .child(text(*step).font(BODY).color(p.dim).wrap().grow(1.0).min_w(0.0)));
    }
    let field = text_input(&s.cookie, BODY).key("cookie-field").label("Cookie header").single_line().grow(1.0)
        .color(p.text).placeholder("Paste the Cookie header here", p.faint)
        .on_edit(|s: &mut App| &mut s.cookie)
        .on_submit(|s: &mut App, _: &mut Tx| s.sign_in());
    let label = if s.signing_in { "Signing in…" } else { "Sign in" };
    let card = col().key("sign-in-card").w_full().max_w(560.0).gap(20.0)
        .child(text("Sign in to YouTube Music").font(H1).color(p.text))
        .child(text("YouTube Music has no sign-in for other apps, so Legato borrows your browser's session. Searching and playing work without it; your library, liked songs and likes need it.")
            .font(BODY).color(p.dim).wrap())
        .child(steps)
        .child(row().h(44.0).px(14.0).center_y().radius(p.r(10.0)).fill(p.text.alpha(0.06)).border_gradient(1.0, p.text.alpha(0.14), p.text.alpha(0.05)).child(field))
        .child(row().gap(14.0).center_y()
            .child(button(s, "sign-in-button", label, None, true).on_press(|s: &mut App| s.sign_in()))
            .child(text("The cookie is saved only on this computer, in ~/.config/legato, readable only by you.")
                .font(SMALL).color(p.faint).wrap().grow(1.0).min_w(0.0)));
    col().key("sign-in").w_full().grow(1.0).min_h(0.0).px(30.0).pt(TOP + 20.0).cursor(Cursor::Default).child(card)
}
