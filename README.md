# Legato

A small native YouTube Music client for everyday listening, for Linux and macOS. On Omarchy it
follows the theme live; elsewhere it is black or white to match the system's dark or light
appearance, in the system's accent colour. It is drawn on the GPU with [Rune](https://github.com/anomalyco/rune), and plays through
`mpv` and `yt-dlp`.

It is not made, supported or endorsed by Google.

## What it does

- A home page of YouTube Music's own shelves: Quick picks, Listen again, mixes made for you,
  new releases and the rest, with its moods and genres along the top. Signed out, it shows
  the shelves YouTube Music shows everyone.
- Search songs, albums, artists and playlists.
- Album, playlist and artist pages.
- A queue with shuffle and repeat. When the queue runs out, it carries on with what
  YouTube Music would play next.
- Start a radio from the current song.
- A now-playing view with lyrics that follow the song, from [LRCLIB](https://lrclib.net)
  when it has timed ones and YouTube Music's own untimed words otherwise. LRCLIB is sent
  the song's title, artist, album and length, and only when the view is open.
- Zen: only the cover, the title and artist, and slim bars that move with the music. The
  bars are mpv's own measure of the sound, in eight bands from bass to treble, taken only
  while zen is open.
- Your library, liked songs and likes, once you sign in.
- Add any song to one of your playlists, or to a new one, from its row or the bar. On your
  own playlists, take songs out and drag them into a new order by the handle at the left.
- Media keys and the desktop's bar, through MPRIS (Linux only).

It leaves out uploads, renaming and deleting playlists, video, downloads and podcasts.

## Install

It needs `mpv`, `yt-dlp` and a Rust toolchain. On macOS, get them with Homebrew:

```sh
brew install rustup mpv yt-dlp && rustup default stable
```

Then:

```sh
bin/install
```

This builds a release binary and installs `legato` under `~/.local/bin`. On Linux it also adds
a launcher entry and an icon under `~/.local/share`; on macOS it adds `Legato.app` to
`~/Applications`. `legato some words` opens on a search for those words.

## Signing in

YouTube Music has no sign-in for other apps, so Legato uses your browser's session. Choose
**Sign in** in the sidebar and follow the steps there: you copy the `Cookie` request header
from music.youtube.com in a private window and paste it in, then close that window without
signing out. Copy it from a private window because a normal browser keeps refreshing Google's
session cookies, and each refresh retires the copy Legato holds. When that happens, Legato says the
sign-in has expired. The cookie is stored in `~/.config/legato/cookie` (on macOS,
`~/Library/Application Support/legato/cookie`), readable only by you. **Sign out** deletes it.

Searching and playing work without signing in.

## Keys

| Key | Does |
| --- | --- |
| Space | Play or pause |
| N / P | Next or previous track |
| ← / → | Seek 5 seconds |
| + / - | Volume |
| L | Like the current song |
| A | Add the current song to a playlist |
| S | Shuffle what's queued |
| R | Repeat: off, all, one |
| Q | Show or hide the queue |
| F | Now playing, with lyrics |
| Z | Zen |
| / or Ctrl+K | Search |
| Backspace | Back |
| Esc | Leave zen, the now-playing view or the search field |
| ? | List these keys |
| Ctrl+Q | Quit |

## If playback stops working

YouTube changes how streams are served from time to time, and `yt-dlp` follows. Update it:

```sh
omarchy-pkg-add yt-dlp   # Omarchy
brew upgrade yt-dlp      # macOS
```

## Developing

```sh
cargo run                      # the window
cargo test                     # unit and interface tests, no network
cargo test -- --ignored live   # the same calls against YouTube Music and mpv, without sound
```

With a saved sign-in, `live_playlist_edits` makes a private playlist named "Legato test (safe
to delete)" in that account, edits it and deletes it again.

Every screen renders without a window, a network or an account, from made-up data:

```sh
cargo run -- --list-scenes
cargo run -- --snap album.png --scene album
```

Rune is pre-release and pinned to one revision in `Cargo.toml`; its `[patch.crates-io]`
entries must name the same revision.
