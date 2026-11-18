//! The settings page: how Legato looks, how it plays, and where the lyrics come from. Every
//! change takes effect as it is made and is saved at once.

use rune::{Color, Cursor, El, col, el, row, spacer, text};

use super::pages::scroll_page;
use super::parts::{BODY, CAPS, H1, SMALL, STRONG};
use crate::app::App;
use crate::settings::{Quality, Settings, Switch};

pub fn view(s: &App) -> El {
    let p = &s.pal();
    let x = &s.settings;
    let all = text(if x.any_effect() { "Turn all off" } else { "Turn all on" }).key("set-effects").role("button")
        .font(SMALL).color(p.accent).cursor(Cursor::Pointer)
        .on_press(|s: &mut App| s.flip_effects());
    let look = section(s, "LOOK", Some(all), "All of this is drawn again for every frame. On a slow graphics card, glass and cover colours are the two that cost the most.", [
        switch(s, "set-wash", "Cover colours",
            "The playing cover's colours behind the window, and an album's or artist's behind its page.", x.wash, |x| &mut x.wash),
        switch(s, "set-glass", "Glass",
            "Panes the colours show through, and the blur behind the top bar and the dialogs. Off, panes are plain.", x.glass, |x| &mut x.glass),
        switch(s, "set-shadows", "Shadows and soft edges",
            "Shadows under covers and panes, and the fade at the ends of a row that scrolls sideways.", x.shadows, |x| &mut x.shadows),
        switch(s, "set-motion", "Motion",
            "Lyrics that glide, rows that slide, buttons that sink when pressed, and colours that drift behind the song playing. Off, nothing travels: a change lands at once, with a short fade at most.", x.motion, |x| &mut x.motion),
        switch(s, "set-bars", "Wave in zen",
            "A wave that follows the music, and a cover that swells with the bass. Off, zen is a still picture and nothing measures the sound.",
            x.bars, |x| &mut x.bars),
    ]);
    let playback = section(s, "PLAYBACK", None, "", [
        switch(s, "set-autoplay", "Keep playing",
            "When the queue runs out, carry on with what YouTube Music would play next.", x.autoplay, |x| &mut x.autoplay),
        line(s, "set-quality", "Audio quality",
            "Best is about 130 kbit/s. Data saver is about 65, half the data to fetch. A change applies from the next song.")
            .child(row().role("radiogroup").label("Audio quality".to_string()).padding(3.0).gap(2.0).radius(p.r(10.0)).fill(p.text.alpha(0.07))
                .child(choice(s, "quality-best", "Best", Quality::Best))
                .child(choice(s, "quality-saver", "Data saver", Quality::Saver))),
    ]);
    let lyrics = section(s, "LYRICS", None, "", [
        switch(s, "set-timed-lyrics", "Timed lyrics",
            "Ask LRCLIB for lyrics that follow the song. It is sent the song's title, artist, album and length. Off, only YouTube Music's own untimed words are shown.",
            x.timed_lyrics, |x| &mut x.timed_lyrics),
    ]);
    let about = text(format!("Legato {} · Settings are kept in {}", env!("CARGO_PKG_VERSION"), file()))
        .font(SMALL).color(p.faint).wrap().px(4.0);
    let page = col()
        .child(col().w_full().max_w(680.0).gap(28.0).px(8.0).pt(12.0)
            .child(text("Settings").font(H1).color(p.text))
            .child(look)
            .child(playback)
            .child(lyrics)
            .child(about));
    scroll_page("settings".into(), page).cursor(Cursor::Default)
}

/// Where the settings are saved, with the home folder written as `~`.
fn file() -> String {
    let Some(path) = Settings::file() else { return "no file: this system has no config folder".into() };
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(|rest| format!("~/{}", rest.display()))) {
        Some(short) => short,
        None => path.display().to_string(),
    }
}

/// A titled group of settings, one to a row, with an optional action beside the title and an
/// optional note under it.
fn section<const N: usize>(s: &App, title: &str, action: Option<El>, note: &str, rows: [El; N]) -> El {
    let p = &s.pal();
    let mut head = row().w_full().h(20.0).px(4.0).center_y().child(text(title.to_string()).font(CAPS).color(p.faint)).child(spacer());
    if let Some(action) = action {
        head = head.child(action);
    }
    let mut group = col().w_full().padding(4.0).radius(p.r(12.0)).fill(p.text.alpha(0.04)).border(1.0, p.line);
    for (i, line) in rows.into_iter().enumerate() {
        if i > 0 {
            group = group.child(el().h(1.0).mx(12.0).fill(p.line));
        }
        group = group.child(line);
    }
    let mut section = col().w_full().gap(10.0).child(head);
    if !note.is_empty() {
        section = section.child(text(note.to_string()).font(SMALL).color(p.dim).wrap().px(4.0));
    }
    section.child(group)
}

/// A setting's name and what it does, with room at the right for its control.
fn line(s: &App, key: &'static str, title: &str, detail: &str) -> El {
    let p = &s.pal();
    row().key(key).w_full().px(12.0).py(12.0).gap(20.0).center_y().radius(p.r(8.0))
        .child(col().grow(1.0).min_w(0.0).gap(3.0)
            .child(text(title.to_string()).font(STRONG).color(p.text))
            .child(text(detail.to_string()).font(SMALL).color(p.dim).wrap()))
}

/// A setting that is on or off. Pressing anywhere on its row turns it the other way.
fn switch(s: &App, key: &'static str, title: &str, detail: &str, on: bool, setting: Switch) -> El {
    let p = &s.pal();
    let knob = el().key("knob").size(16.0, 16.0).radius(8.0).ml(if on { 18.0 } else { 2.0 })
        .fill(if on { p.on_accent } else { p.text.alpha(0.75) });
    let track = row().w(36.0).h(20.0).radius(10.0).center_y().fill(if on { p.accent } else { p.text.alpha(0.16) }).child(knob);
    line(s, key, title, detail).role("switch").label(title.to_string()).checked(on)
        .cursor(Cursor::Pointer).hover(p.text.alpha(0.04))
        .child(track)
        .on_press(move |s: &mut App| s.flip(setting))
}

/// One of the audio qualities, lit when it is the one chosen.
fn choice(s: &App, key: &'static str, label: &str, quality: Quality) -> El {
    let p = &s.pal();
    let on = s.settings.quality == quality;
    row().key(key).role("radio").label(label.to_string()).checked(on).h(28.0).px(12.0).center_y().radius(p.r(8.0)).cursor(Cursor::Pointer)
        .fill(if on { p.text.alpha(0.14) } else { Color::TRANSPARENT })
        .hover(if on { Color::TRANSPARENT } else { p.text.alpha(0.06) })
        .child(text(label.to_string()).font(BODY).color(if on { p.text } else { p.dim }))
        .on_press(move |s: &mut App| s.set_quality(quality))
}
