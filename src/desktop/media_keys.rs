use std::sync::mpsc::Sender;
use std::thread;

use eframe::egui::Context;
use mpris_server::{LoopStatus, Metadata, PlaybackStatus, Player, Time, TrackId};
use tokio::sync::watch;

use super::{Desktop, Message, RepeatMode};
use crate::Result;

#[derive(Clone, Copy)]
pub enum Action {
    Next,
    Previous,
    PlayPause,
    Play,
    Pause,
    Stop,
    Shuffle(bool),
    Repeat(LoopStatus),
}

pub struct MediaKeys {
    updates: watch::Sender<Snapshot>,
}

#[derive(Clone, PartialEq)]
struct Snapshot {
    status: PlaybackStatus,
    track: Option<NowPlaying>,
    position: Time,
    can_play: bool,
    can_go_next: bool,
    can_go_previous: bool,
    shuffle: bool,
    repeat: LoopStatus,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Stopped,
            track: None,
            position: Time::ZERO,
            can_play: false,
            can_go_next: false,
            can_go_previous: false,
            shuffle: false,
            repeat: LoopStatus::None,
        }
    }
}

#[derive(Clone, PartialEq)]
struct NowPlaying {
    generation: u64,
    title: String,
    artist: String,
    album: String,
    duration: Time,
}

impl MediaKeys {
    pub fn start(send: Sender<Message>, ctx: Context) -> Option<Self> {
        let (updates, receiver) = watch::channel(Snapshot::default());
        let start = thread::Builder::new()
            .name("rumby-mpris".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_io()
                    .enable_time()
                    .build()
                    .map_err(|err| err.into())
                    .and_then(|runtime| runtime.block_on(run(send, ctx, receiver)));
                if let Err(err) = result {
                    eprintln!("Touches multimédia Rumby · {err}");
                }
            });
        match start {
            Ok(_) => Some(Self { updates }),
            Err(error) => {
                eprintln!("Touches multimédia Rumby · {error}");
                None
            }
        }
    }

    pub fn update(&self, desktop: &Desktop) {
        if self.updates.is_closed() {
            return;
        }
        let has_track = desktop.current.is_some();
        let position = desktop.playback.position();
        let snapshot = Snapshot {
            status: if desktop.playback.running() {
                PlaybackStatus::Playing
            } else if desktop.playback.paused {
                PlaybackStatus::Paused
            } else {
                PlaybackStatus::Stopped
            },
            track: desktop.current.as_ref().map(|track| NowPlaying {
                generation: desktop.detail_version,
                title: track.title.clone(),
                artist: track.artist.clone(),
                album: track.album.clone(),
                duration: playback_time(desktop.playback.duration),
            }),
            position: playback_time(position),
            can_play: has_track || desktop.can_go_next(),
            can_go_next: desktop.can_go_next(),
            can_go_previous: !desktop.history.is_empty() || (has_track && position > 3.0),
            shuffle: desktop.playback_modes.shuffle,
            repeat: match desktop.playback_modes.repeat {
                RepeatMode::Off => LoopStatus::None,
                RepeatMode::All => LoopStatus::Playlist,
                RepeatMode::One => LoopStatus::Track,
            },
        };
        self.updates.send_if_modified(|previous| {
            if *previous == snapshot {
                return false;
            }
            *previous = snapshot;
            true
        });
    }
}

fn playback_time(seconds: f64) -> Time {
    Time::from_micros((seconds * 1_000_000.0) as i64)
}

async fn run(
    send: Sender<Message>,
    ctx: Context,
    updates: watch::Receiver<Snapshot>,
) -> Result<()> {
    let player = Player::builder("rumby")
        .identity("Rumby")
        .can_control(true)
        .build()
        .await?;
    let post = move |action| {
        if send.send(Message::MediaKey(action)).is_ok() {
            ctx.request_repaint();
        }
    };
    let command = |action| {
        let post = post.clone();
        move |_: &Player| post(action)
    };
    player.connect_next(command(Action::Next));
    player.connect_previous(command(Action::Previous));
    player.connect_play_pause(command(Action::PlayPause));
    player.connect_play(command(Action::Play));
    player.connect_pause(command(Action::Pause));
    player.connect_stop(command(Action::Stop));
    let shuffle = post.clone();
    player.connect_set_shuffle(move |_, enabled| shuffle(Action::Shuffle(enabled)));
    player.connect_set_loop_status(move |_, repeat| post(Action::Repeat(repeat)));

    tokio::select! {
        _ = player.run() => Ok(()),
        result = publish(&player, updates) => result,
    }
}

async fn publish(player: &Player, mut updates: watch::Receiver<Snapshot>) -> Result<()> {
    let mut published_track = None;
    loop {
        let next = updates.borrow_and_update().clone();
        if published_track != next.track {
            let metadata = if let Some(track) = &next.track {
                let id = TrackId::try_from(format!("/org/rumby/track/{}", track.generation))?;
                Metadata::builder()
                    .trackid(id)
                    .title(&track.title)
                    .artist([&track.artist])
                    .album(&track.album)
                    .length(track.duration)
                    .build()
            } else {
                Metadata::new()
            };
            player.set_metadata(metadata).await?;
            published_track = next.track.clone();
        }
        player.set_position(next.position);
        player.set_can_play(next.can_play).await?;
        player.set_can_pause(next.track.is_some()).await?;
        player.set_can_go_next(next.can_go_next).await?;
        player.set_can_go_previous(next.can_go_previous).await?;
        player.set_shuffle(next.shuffle).await?;
        player.set_loop_status(next.repeat).await?;
        player.set_playback_status(next.status).await?;
        if updates.changed().await.is_err() {
            return Ok(());
        }
    }
}

impl Desktop {
    pub fn handle_media_key(&mut self, action: Action, ctx: &Context) {
        match action {
            Action::Next => self.next(ctx),
            Action::Previous => self.previous(ctx),
            Action::PlayPause => self.toggle_playback(ctx),
            Action::Play if !self.playback.running() => self.toggle_playback(ctx),
            Action::Pause if self.playback.running() => self.toggle_playback(ctx),
            Action::Play | Action::Pause => {}
            Action::Stop => self.stop_playback(),
            Action::Shuffle(enabled) => self.set_shuffle(enabled),
            Action::Repeat(repeat) => self.set_repeat(match repeat {
                LoopStatus::None => RepeatMode::Off,
                LoopStatus::Playlist => RepeatMode::All,
                LoopStatus::Track => RepeatMode::One,
            }),
        }
    }
}
