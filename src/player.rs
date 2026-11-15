//! Audio through a hidden `mpv`, driven over its JSON IPC protocol. mpv asks `yt-dlp` for each
//! stream, so a YouTube change that breaks playback is fixed by updating the `yt-dlp` package.

use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
#[cfg(test)]
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::settings::Quality;

#[derive(Debug, PartialEq)]
pub enum Event {
    /// The stream is open and sound is about to start.
    Started,
    Time(f64),
    Duration(f64),
    Paused(bool),
    /// The track played to its end.
    Ended,
    /// mpv or yt-dlp could not play it, or mpv itself is missing or died.
    Failed(String),
    /// How loud each of the [`BANDS`] is right now, in dB, lowest first. Sent only while
    /// [`Player::visualise`] is on.
    Levels([f32; BANDS]),
}

/// The centres of the octave bands the visualiser shows, in Hz.
const CENTRES: [u32; 8] = [60, 120, 250, 500, 1000, 2000, 4000, 8000];
pub const BANDS: usize = CENTRES.len();

/// An audio filter that leaves the sound as it is and measures each band's loudness on the way.
/// It costs mpv several times the work of playing alone, so it runs only while it is shown.
/// Each band is filtered from a mono copy of the sound and merged back as a channel of its own,
/// so one `astats` measures them all and reports through mpv's `af-metadata`; a last `pan` keeps
/// only the original two channels for the speakers.
///
/// Most of the cost is `astats`, and two settings halve it. `threads=1`: left alone, it wakes a
/// pool of threads for every frame to share out ten channels, which takes longer than the
/// measuring. Frames of 1536 samples: its work per frame is large, and 31 readings a second are
/// plenty for a wave that is eased anyway.
fn meter() -> String {
    let n = BANDS;
    let mut g = format!("asetnsamples=1536,aformat=channel_layouts=stereo,asplit=2[m][s];[s]pan=mono|c0=0.5*c0+0.5*c1,asplit={n}");
    (0..n).for_each(|i| g += &format!("[i{i}]"));
    for (i, f) in CENTRES.iter().enumerate() {
        g += &format!(";[i{i}]bandpass=f={f}:width_type=o:w=1[o{i}]");
    }
    g += ";[m]";
    (0..n).for_each(|i| g += &format!("[o{i}]"));
    g += &format!("amerge=inputs={},astats=metadata=1:reset=1:measure_overall=none:measure_perchannel=RMS_level,pan=stereo|c0=c0|c1=c1", n + 1);
    format!("@meter:lavfi=[{g}]:o=[threads=1]")
}

/// The id the band levels are observed under, so they can be unobserved.
const LEVELS: u64 = 9;

pub struct Player {
    /// mpv, once the thread that starts it has.
    child: Arc<Mutex<Option<Child>>>,
    commands: Sender<Value>,
    pub events: Receiver<Event>,
}

impl Player {
    pub fn spawn(volume: f64, quality: Quality, wake: impl Fn() + Send + Clone + 'static) -> Player {
        Player::spawn_with(volume, quality, &[], wake)
    }

    /// `extra` goes to mpv as it is; the tests use it to play without a sound device.
    pub fn spawn_with(volume: f64, quality: Quality, extra: &[&str], wake: impl Fn() + Send + Clone + 'static) -> Player {
        let (commands, command_rx) = channel::<Value>();
        let (event_tx, events) = channel();
        let child = Arc::new(Mutex::new(None));
        let (started, extra) = (child.clone(), extra.iter().map(|arg| arg.to_string()).collect::<Vec<_>>());
        // mpv starts on this thread, so asking it what options it has first (`lean`) doesn't
        // hold up the window. Commands sent meanwhile wait in the channel.
        std::thread::spawn(move || {
            let mut stream = match start(volume, quality, &extra) {
                Ok((child, stream)) => {
                    *started.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
                    stream
                }
                Err(e) => {
                    let _ = event_tx.send(Event::Failed(format!("Couldn't start mpv: {e}. Install it with: {INSTALL}")));
                    wake();
                    return;
                }
            };
            if let Ok(reader) = stream.try_clone() {
                let wake = wake.clone();
                std::thread::spawn(move || read_events(reader, event_tx, wake));
            }
            for (id, name) in ["time-pos", "duration", "pause"].iter().enumerate() {
                let _ = send(&mut stream, &json!({ "command": ["observe_property", id + 1, name] }));
            }
            for command in command_rx {
                if send(&mut stream, &command).is_err() {
                    return;
                }
            }
        });
        Player { child, commands, events }
    }
    fn command(&self, args: Value) {
        let _ = self.commands.send(json!({ "command": args }));
    }

    pub fn play(&self, video_id: &str) {
        self.command(json!(["loadfile", format!("https://music.youtube.com/watch?v={video_id}"), "replace"]));
        self.set_paused(false);
    }

    pub fn set_paused(&self, paused: bool) {
        self.command(json!(["set_property", "pause", paused]));
    }

    pub fn seek(&self, seconds: f64) {
        self.command(json!(["seek", seconds, "absolute"]));
    }

    pub fn set_volume(&self, volume: f64) {
        self.command(json!(["set_property", "volume", volume]));
    }

    /// The stream asked for from the next song on; the one playing keeps the stream it has.
    pub fn set_quality(&self, quality: Quality) {
        self.command(json!(["set_property", "ytdl-format", quality.format()]));
    }

    /// Starts or stops measuring the sound and sending [`Event::Levels`]. mpv takes the filter in
    /// and out without losing its place in the song.
    pub fn visualise(&self, on: bool) {
        if on {
            self.command(json!(["af", "add", meter()]));
            self.command(json!(["observe_property", LEVELS, "af-metadata/meter"]));
        } else {
            self.command(json!(["unobserve_property", LEVELS]));
            self.command(json!(["af", "remove", "@meter"]));
        }
    }

    pub fn stop(&self) {
        self.command(json!(["stop"]));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Some(child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(target_os = "macos")]
const INSTALL: &str = "brew install mpv yt-dlp";
#[cfg(not(target_os = "macos"))]
const INSTALL: &str = "omarchy-pkg-add mpv yt-dlp";

#[cfg(target_os = "macos")]
fn with_homebrew(path: Option<std::ffi::OsString>) -> std::ffi::OsString {
    let mut dirs: Vec<std::path::PathBuf> = path.iter().flat_map(std::env::split_paths).collect();
    for brew in ["/opt/homebrew/bin", "/usr/local/bin"] {
        if !dirs.iter().any(|d| d.as_os_str() == brew) {
            dirs.push(brew.into());
        }
    }
    std::env::join_paths(dirs).unwrap_or_default()
}

/// mpv's end of the IPC connection is a socket it inherits as fd 3. mpv quits when that
/// connection closes, and the kernel closes it when this process ends however it ends, so a crash
/// never leaves music playing with no window to stop it.
const MPV_FD: i32 = 3;

/// mpv, found on the PATH.
fn mpv() -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new("mpv");
    // An app opened from Finder gets launchd's bare PATH, which leaves out Homebrew, where mpv
    // and yt-dlp live. Setting it on the command also lets mpv find yt-dlp.
    #[cfg(target_os = "macos")]
    command.env("PATH", with_homebrew(std::env::var_os("PATH")));
    command
}

/// The scripts mpv builds in for its own window: the on-screen controller, the stats overlay,
/// the console, menus and the rest. Each runs a Lua interpreter on a thread of its own, about
/// 2 MB apiece, and Legato shows none of them. The one script it needs, the hook that asks
/// yt-dlp for a stream, has no switch here and stays.
const SCRIPTS: [&str; 9] = [
    "osc", "load-stats-overlay", "load-osd-console", "load-console", "load-auto-profiles", "load-select", "load-commands",
    "load-positioning", "load-context-menu",
];

/// The arguments that turn off each of [`SCRIPTS`] this mpv has. mpv refuses to start when given
/// an option it doesn't know, and newer versions have more of these than older ones, so only the
/// ones in its own `--list-options` are passed.
fn lean(options: &str) -> Vec<String> {
    let known: Vec<&str> = options.lines().filter_map(|line| line.split_whitespace().next()?.strip_prefix("--")).collect();
    SCRIPTS.iter().filter(|script| known.contains(script)).map(|script| format!("--{script}=no")).collect()
}

fn start(volume: f64, quality: Quality, extra: &[String]) -> std::io::Result<(Child, UnixStream)> {
    let (ours, theirs) = UnixStream::pair()?;
    // A missing mpv lists nothing, and the spawn below is what reports it.
    let options = mpv().args(["--no-config", "--list-options"]).stdin(Stdio::null()).stderr(Stdio::null()).output();
    let options = options.map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default();
    let mut command = mpv();
    command
        .args(["--no-config", "--idle=yes", "--no-video", "--no-terminal", "--audio-display=no"])
        .args(["--ytdl=yes", "--cache=yes", "--audio-client-name=legato"])
        .args(lean(&options))
        .arg(format!("--ytdl-format={}", quality.format()))
        .args(extra)
        .arg(format!("--volume={volume}"))
        .arg(format!("--input-ipc-client=fd://{MPV_FD}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let fd = theirs.as_raw_fd();
    // SAFETY: `dup2` and `fcntl` are async-signal-safe. Both sockets are close-on-exec, which
    // `dup2` drops from the copy; if the socket already is fd 3, clear the flag on it instead.
    unsafe {
        command.pre_exec(move || {
            let r = if fd == MPV_FD { libc::fcntl(fd, libc::F_SETFD, 0) } else { libc::dup2(fd, MPV_FD) };
            if r == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
        });
    }
    let child = command.spawn()?;
    Ok((child, ours))
}

fn send(stream: &mut UnixStream, command: &Value) -> std::io::Result<()> {
    stream.write_all(format!("{command}\n").as_bytes())
}

fn read_events(stream: UnixStream, events: Sender<Event>, wake: impl Fn()) {
    let mut last_time = f64::NEG_INFINITY;
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(event) = parse(&message) else { continue };
        if let Event::Time(t) = event {
            // mpv reports the position many times a second; the bar needs it a few times.
            if (t - last_time).abs() < 0.25 {
                continue;
            }
            last_time = t;
        }
        if events.send(event).is_err() {
            return;
        }
        wake();
    }
    let _ = events.send(Event::Failed("mpv stopped unexpectedly".into()));
    wake();
}

/// One line of mpv's IPC output as the event the app cares about, if any.
pub fn parse(message: &Value) -> Option<Event> {
    match message.get("event")?.as_str()? {
        "property-change" => {
            let data = message.get("data")?;
            match message.get("name")?.as_str()? {
                "time-pos" => Some(Event::Time(data.as_f64()?)),
                "duration" => Some(Event::Duration(data.as_f64()?)),
                "pause" => Some(Event::Paused(data.as_bool()?)),
                "af-metadata/meter" => {
                    // The two speaker channels come first; the bands are the channels after them.
                    let level = |i: usize| data.get(format!("lavfi.astats.{}.RMS_level", i + 3))?.as_str()?.parse::<f32>().ok();
                    let mut levels = [0.0; BANDS];
                    for (i, l) in levels.iter_mut().enumerate() {
                        *l = level(i).filter(|l| l.is_finite()).unwrap_or(-120.0);
                    }
                    Some(Event::Levels(levels))
                }
                _ => None,
            }
        }
        "file-loaded" => Some(Event::Started),
        "end-file" => match message.get("reason")?.as_str()? {
            "eof" => Some(Event::Ended),
            "error" => {
                let why = message.get("file_error").and_then(|v| v.as_str()).unwrap_or("unknown error");
                Some(Event::Failed(format!("Couldn't play this track ({why}). If it keeps happening, update yt-dlp.")))
            }
            // "stop", "redirect" and "quit" are the app's own doing.
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_mpv_events() {
        let parse = |s: &str| parse(&serde_json::from_str(s).unwrap());
        assert_eq!(parse(r#"{"event":"property-change","id":1,"name":"time-pos","data":12.5}"#), Some(Event::Time(12.5)));
        assert_eq!(parse(r#"{"event":"property-change","id":3,"name":"pause","data":true}"#), Some(Event::Paused(true)));
        assert_eq!(parse(r#"{"event":"property-change","id":1,"name":"time-pos","data":null}"#), None);
        assert_eq!(parse(r#"{"event":"end-file","reason":"eof"}"#), Some(Event::Ended));
        assert_eq!(parse(r#"{"event":"end-file","reason":"stop"}"#), None);
        assert!(matches!(parse(r#"{"event":"end-file","reason":"error","file_error":"loading failed"}"#), Some(Event::Failed(_))));
        assert_eq!(parse(r#"{"request_id":0,"error":"success"}"#), None);
        let meter = r#"{"event":"property-change","id":9,"name":"af-metadata/meter","data":{"lavfi.astats.1.RMS_level":"-9","lavfi.astats.3.RMS_level":"-20.5","lavfi.astats.10.RMS_level":"-inf"}}"#;
        let Some(Event::Levels(l)) = parse(meter) else { panic!() };
        assert_eq!((l[0], l[1], l[7]), (-20.5, -120.0, -120.0));
    }

    #[test]
    fn only_the_scripts_this_mpv_can_turn_off_are_turned_off() {
        // As `mpv --list-options` prints them.
        let old = "Options:\n\n --osc                            Flag (default: yes)\n --load-stats-overlay             Flag (default: yes)\n --load-scripts                   Flag (default: yes)\n --oscillate                      Flag\n";
        assert_eq!(lean(old), ["--osc=no", "--load-stats-overlay=no"]);
        assert_eq!(lean(""), Vec::<String>::new(), "an mpv that lists nothing is started as before");
    }

    /// Plays a real track through mpv and yt-dlp, with no sound: `cargo test -- --ignored live`.
    #[test]
    #[ignore = "needs the network, mpv and yt-dlp"]
    fn live_playback_starts_reports_time_and_seeks() {
        let player = Player::spawn_with(50.0, Quality::Best, &["--ao=null"], || {});
        player.play("FgILRynkeNg");
        let wait = |want: &dyn Fn(&Event) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(40);
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                let event = player.events.recv_timeout(left).expect("mpv went quiet");
                println!("{event:?}");
                assert!(!matches!(event, Event::Failed(_)), "{event:?}");
                if want(&event) {
                    return;
                }
            }
        };
        let started = Instant::now();
        wait(&|e| *e == Event::Started);
        println!("started after {:?}", started.elapsed());
        wait(&|e| matches!(e, Event::Time(t) if *t > 1.0));
        player.seek(120.0);
        wait(&|e| matches!(e, Event::Time(t) if *t >= 120.0));
        player.set_paused(true);
        wait(&|e| *e == Event::Paused(true));
    }
}


#[cfg(test)]
mod live_meter {
    use super::*;

    /// The meter measures a real song while shown, and stops when hidden, without stopping it.
    #[test]
    #[ignore = "needs the network, mpv and yt-dlp"]
    fn live_levels_come_while_visualising_and_stop_after() {
        let player = Player::spawn_with(50.0, Quality::Best, &["--ao=null"], || {});
        player.play("FgILRynkeNg");
        let next = |want: &dyn Fn(&Event) -> bool, secs: u64| {
            let deadline = Instant::now() + Duration::from_secs(secs);
            while let Ok(e) = player.events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                assert!(!matches!(e, Event::Failed(_)), "{e:?}");
                if want(&e) {
                    return Some(e);
                }
            }
            None
        };
        next(&|e| matches!(e, Event::Time(t) if *t > 1.0), 40).expect("it plays");
        player.visualise(true);
        let Some(Event::Levels(l)) = next(&|e| matches!(e, Event::Levels(l) if l[0] > -60.0), 5) else { panic!("no levels") };
        println!("{l:?}");
        player.visualise(false);
        let _ = next(&|_| false, 1);
        assert!(next(&|e| matches!(e, Event::Levels(_)), 2).is_none(), "levels after hiding");
        next(&|e| matches!(e, Event::Time(_)), 3).expect("still playing");
    }
}
