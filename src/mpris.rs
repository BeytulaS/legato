//! MPRIS over D-Bus, so media keys, `playerctl` and the desktop's bar see and control playback.

use std::sync::mpsc::{Receiver, Sender, channel};

use mpris_server::{Metadata, PlaybackStatus, Player, Time, TrackId};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::app::Playback;
use crate::model::Track;

/// What another program asked for.
#[derive(Debug, PartialEq)]
pub enum Control {
    Play,
    Pause,
    PlayPause,
    Next,
    Previous,
    Stop,
    /// Seconds from the start.
    Seek(f64),
    /// Seconds from where it is.
    SeekBy(f64),
    /// 0 to 100.
    Volume(f64),
}

enum Update {
    Track(Option<Track>, f64),
    Playback(Playback, f64),
    Position(f64),
    Seeked(f64),
    Volume(f64),
}

pub struct Mpris {
    updates: UnboundedSender<Update>,
    pub controls: Receiver<Control>,
}

impl Mpris {
    pub fn spawn(wake: impl Fn() + Clone + 'static + Send) -> Mpris {
        let (updates, update_rx) = unbounded_channel();
        let (control_tx, controls) = channel();
        std::thread::spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            let local = tokio::task::LocalSet::new();
            // Without a session bus there are no media keys to serve; the app plays on regardless.
            let _ = local.block_on(&runtime, serve(update_rx, control_tx, wake));
        });
        Mpris { updates, controls }
    }

    fn send(&self, update: Update) {
        let _ = self.updates.send(update);
    }

    pub fn track(&self, track: Option<&Track>, duration: f64) {
        self.send(Update::Track(track.cloned(), duration));
    }

    pub fn playback(&self, playback: Playback, position: f64) {
        self.send(Update::Playback(playback, position));
    }

    pub fn position(&self, position: f64) {
        self.send(Update::Position(position));
    }

    pub fn seeked(&self, position: f64) {
        self.send(Update::Seeked(position));
    }

    pub fn volume(&self, volume: f64) {
        self.send(Update::Volume(volume));
    }
}

fn time(seconds: f64) -> Time {
    Time::from_millis((seconds * 1000.0) as i64)
}

async fn serve(
    mut updates: UnboundedReceiver<Update>,
    controls: Sender<Control>,
    wake: impl Fn() + Clone + 'static,
) -> mpris_server::zbus::Result<()> {
    let player = Player::builder("legato")
        .identity("Legato")
        .desktop_entry("legato")
        .can_play(true)
        .can_pause(true)
        .can_go_next(true)
        .can_go_previous(true)
        .can_seek(true)
        .can_control(true)
        .build()
        .await?;

    let tell = move |control: Control| {
        if controls.send(control).is_ok() {
            wake();
        }
    };
    macro_rules! on {
        ($connect:ident, $control:expr) => {{
            let tell = tell.clone();
            player.$connect(move |_| tell($control));
        }};
    }
    on!(connect_play, Control::Play);
    on!(connect_pause, Control::Pause);
    on!(connect_play_pause, Control::PlayPause);
    on!(connect_next, Control::Next);
    on!(connect_previous, Control::Previous);
    on!(connect_stop, Control::Stop);
    {
        let tell = tell.clone();
        player.connect_seek(move |_, by| tell(Control::SeekBy(by.as_millis() as f64 / 1000.0)));
    }
    {
        let tell = tell.clone();
        player.connect_set_position(move |_, _, to| tell(Control::Seek(to.as_millis() as f64 / 1000.0)));
    }
    player.connect_set_volume(move |_, volume| tell(Control::Volume(volume * 100.0)));

    tokio::task::spawn_local(player.run());

    while let Some(update) = updates.recv().await {
        match update {
            Update::Track(None, _) => player.set_metadata(Metadata::new()).await?,
            Update::Track(Some(track), duration) => {
                let id: String = track.id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                let mut metadata = Metadata::builder().title(track.title).artist([track.artist]).length(time(duration));
                if let Ok(id) = TrackId::try_from(format!("/dev/legato/track/{id}")) {
                    metadata = metadata.trackid(id);
                }
                if let Some(album) = track.album {
                    metadata = metadata.album(album);
                }
                // The desktop draws this larger than a row does, and a row's cover is only as
                // large as a row needs.
                if let Some(art) = track.thumb {
                    metadata = metadata.art_url(crate::api::large(&art));
                }
                player.set_metadata(metadata.build()).await?;
            }
            Update::Playback(playback, position) => {
                player.set_position(time(position));
                player.set_playback_status(match playback {
                    Playback::Playing | Playback::Loading => PlaybackStatus::Playing,
                    Playback::Paused => PlaybackStatus::Paused,
                    Playback::Stopped => PlaybackStatus::Stopped,
                }).await?;
            }
            Update::Position(position) => player.set_position(time(position)),
            Update::Seeked(position) => {
                player.set_position(time(position));
                player.seeked(time(position)).await?;
            }
            Update::Volume(volume) => player.set_volume(volume / 100.0).await?,
        }
    }
    Ok(())
}
