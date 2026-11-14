//! The main pane: the search field over the page for the current route.

use rune::{Cursor, El, ScrollSpec, Tx, col, el, icon, row, spacer, text, text_input};

use super::icons;
use super::parts::{BODY, CAPS, H1, H2, SMALL, art, button, icon_button, message, shelf, track_list, track_row};
use crate::app::{App, Load, Route, Source};
use crate::model::{Item, Kind, LIKED};

pub fn main(s: &App) -> El {
    let page = match &s.route {
        Route::Search => search(s),
        Route::Library => library(s),
        Route::Collection(..) => collection(s),
        Route::Artist(_) => artist(s),
        Route::SignIn => sign_in(s),
    };
    col().key("main").grow(1.0).min_w(0.0).h_full().child(top_bar(s)).child(page)
}

fn top_bar(s: &App) -> El {
    let p = &s.pal;
    let field = text_input(&s.query, BODY).key("search-field").label("Search").single_line().grow(1.0)
        .color(p.text).placeholder("Search songs, albums, artists", p.faint)
        .on_edit(|s: &mut App| &mut s.query)
        .on_input_change(|s: &mut App, tx: &mut Tx| s.search_changed(tx))
        .on_submit(|s: &mut App, _: &mut Tx| s.run_search());
    let back = if s.back.is_empty() {
        el().size(36.0, 36.0)
    } else {
        icon_button(s, "back", "Back", &icons::BACK, 20.0, p.dim).on_press(|s: &mut App| s.go_back())
    };
    row().w_full().h(64.0).px(18.0).gap(8.0).center_y()
        .child(back)
        .child(row().key("search-box").h(38.0).px(14.0).gap(10.0).center_y().grow(1.0).max_w(520.0)
            .radius(p.r(19.0)).fill(p.raised)
            .child(icon(&icons::SEARCH, 15.0).color(p.faint))
            .child(field))
        .child(spacer())
        .child(icon_button(s, "help-button", "Keyboard shortcuts", &icons::HELP, 18.0, p.faint)
            .on_press(|s: &mut App| s.show_help = !s.show_help))
}

/// A page that scrolls as one column.
fn scroll_page(key: String, content: El) -> El {
    col().key(key).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
        .child(content.w_full().px(22.0).pb(24.0).gap(26.0))
}

fn search(s: &App) -> El {
    let p = &s.pal;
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
        let mut songs = col().w_full().child(text("Songs").font(H2).color(p.text).px(8.0).pb(8.0));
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

fn hero(s: &App, thumb: &Option<String>, round: bool, kind: &str, title: &str, subtitle: &str, source: Source) -> El {
    let p = &s.pal;
    const SIZE: f32 = 184.0;
    let has_tracks = !s.tracks(source).is_empty();
    let mut actions = row().gap(10.0).pt(8.0);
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
    row().w_full().gap(24.0).px(8.0).pt(8.0).pb(22.0).items_end()
        .child(art(s, thumb, SIZE, if round { SIZE / 2.0 } else { p.r(10.0) }))
        .child(col().grow(1.0).min_w(0.0).gap(6.0)
            .child(text(kind.to_string()).font(CAPS).color(p.accent))
            .child(text(title.to_string()).font(H1).color(p.text).max_lines(2))
            .child(text(subtitle.to_string()).font(BODY).color(p.dim).truncate())
            .child(actions))
}

fn collection_hero(s: &App) -> El {
    let Some(c) = s.collection.ready() else { return el() };
    let kind = if c.kind == Kind::Album { "ALBUM" } else { "PLAYLIST" };
    hero(s, &c.thumb, false, kind, &c.title, &c.subtitle, Source::Collection)
}

fn collection(s: &App) -> El {
    match &s.collection {
        Load::Idle | Load::Loading => message(s, "Loading…", ""),
        Load::Failed(e) => message(s, "Couldn't open this", e),
        Load::Ready(c) => track_list(s, Source::Collection, format!("collection-{}", c.id), Some(collection_hero)),
    }
}

fn artist(s: &App) -> El {
    let p = &s.pal;
    let a = match &s.artist {
        Load::Idle | Load::Loading => return message(s, "Loading…", ""),
        Load::Failed(e) => return message(s, "Couldn't open this artist", e),
        Load::Ready(a) => a,
    };
    let mut page = col().child(hero(s, &a.thumb, true, "ARTIST", &a.name, &a.subtitle, Source::Artist));
    if !a.songs.is_empty() {
        let mut songs = col().w_full().child(text("Top songs").font(H2).color(p.text).px(8.0).pb(8.0));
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

const STEPS: [&str; 4] = [
    "Open music.youtube.com in your browser and sign in.",
    "Open the developer tools (F12), go to the Network tab and reload the page.",
    "Click a request to music.youtube.com whose name starts with “browse”, and find “Cookie” under Request Headers.",
    "Copy the whole value of that header and paste it below.",
];

fn sign_in(s: &App) -> El {
    let p = &s.pal;
    let mut steps = col().gap(10.0);
    for (i, step) in STEPS.iter().enumerate() {
        steps = steps.child(row().gap(12.0)
            .child(text(format!("{}", i + 1)).font(BODY).color(p.accent).w(14.0))
            .child(text(*step).font(BODY).color(p.dim).grow(1.0).min_w(0.0)));
    }
    let field = text_input(&s.cookie, BODY).key("cookie-field").label("Cookie header").single_line().grow(1.0)
        .color(p.text).placeholder("Paste the Cookie header here", p.faint)
        .on_edit(|s: &mut App| &mut s.cookie)
        .on_submit(|s: &mut App, _: &mut Tx| s.sign_in());
    let label = if s.signing_in { "Signing in…" } else { "Sign in" };
    let card = col().key("sign-in-card").w_full().max_w(560.0).gap(20.0)
        .child(text("Sign in to YouTube Music").font(H1).color(p.text))
        .child(text("YouTube Music has no sign-in for other apps, so ytm borrows your browser's session. Searching and playing work without it; your library, liked songs and likes need it.")
            .font(BODY).color(p.dim))
        .child(steps)
        .child(row().h(42.0).px(14.0).center_y().radius(p.r(10.0)).fill(p.raised).child(field))
        .child(row().gap(14.0).center_y()
            .child(button(s, "sign-in-button", label, None, true).on_press(|s: &mut App| s.sign_in()))
            .child(text("The cookie is saved only on this computer, in ~/.config/ytm-native, readable only by you.")
                .font(SMALL).color(p.faint).grow(1.0).min_w(0.0)));
    col().key("sign-in").w_full().grow(1.0).min_h(0.0).px(30.0).pt(20.0).cursor(Cursor::Default).child(card)
}
