//! Audio through a hidden `mpv`, driven over its JSON IPC socket. mpv asks `yt-dlp` for each
//! stream, so a YouTube change that breaks playback is fixed by updating the `yt-dlp` package.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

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
}

pub struct Player {
    child: Option<Child>,
    socket: PathBuf,
    commands: Sender<Value>,
    pub events: Receiver<Event>,
}

impl Player {
    pub fn spawn(volume: f64, wake: impl Fn() + Send + Clone + 'static) -> Player {
        Player::spawn_with(volume, &[], wake)
    }

    /// `extra` goes to mpv as it is; the tests use it to play without a sound device.
    pub fn spawn_with(volume: f64, extra: &[&str], wake: impl Fn() + Send + Clone + 'static) -> Player {
        let runtime = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir);
        let socket = runtime.join(format!("ytm-native-{}.sock", std::process::id()));
        remove_stale_sockets(&runtime);
        let (commands, command_rx) = channel::<Value>();
        let (event_tx, events) = channel();

        let mut command = Command::new("mpv");
        command
            .args(["--no-config", "--idle=yes", "--no-video", "--no-terminal", "--audio-display=no"])
            .args(["--ytdl=yes", "--ytdl-format=bestaudio/best", "--cache=yes", "--audio-client-name=ytm"])
            .args(extra)
            .arg(format!("--volume={volume}"))
            .arg(format!("--input-ipc-server={}", socket.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: `prctl` is async-signal-safe. It makes the kernel stop mpv if this process dies
        // without running `Drop`, so a crash never leaves music playing with no window to stop it.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let child = match command.spawn() {
            Ok(child) => Some(child),
            Err(e) => {
                let _ = event_tx.send(Event::Failed(format!("Couldn't start mpv: {e}. Install it with: omarchy-pkg-add mpv yt-dlp")));
                None
            }
        };

        if child.is_some() {
            let path = socket.clone();
            std::thread::spawn(move || {
                let Some(mut stream) = connect(&path) else {
                    let _ = event_tx.send(Event::Failed("mpv started but its control socket never appeared".into()));
                    wake();
                    return;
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
        }
        Player { child, socket, commands, events }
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

    pub fn stop(&self) {
        self.command(json!(["stop"]));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// A run that was killed never removed its socket; clear those whose process is gone.
fn remove_stale_sockets(runtime: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(runtime) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let pid = name.to_str().and_then(|n| n.strip_prefix("ytm-native-")?.strip_suffix(".sock"));
        if pid.is_some_and(|pid| !std::path::Path::new("/proc").join(pid).exists()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn connect(path: &PathBuf) -> Option<UnixStream> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(stream) = UnixStream::connect(path) {
            return Some(stream);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    None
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
    }

    /// Plays a real track through mpv and yt-dlp, with no sound: `cargo test -- --ignored live`.
    #[test]
    #[ignore = "needs the network, mpv and yt-dlp"]
    fn live_playback_starts_reports_time_and_seeks() {
        let player = Player::spawn_with(50.0, &["--ao=null"], || {});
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
