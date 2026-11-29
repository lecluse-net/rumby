use std::{cell::RefCell, sync::mpsc::Sender};

use eframe::egui::Context;
use windows::{
    Foundation::TypedEventHandler,
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs,
    },
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            ISystemMediaTransportControlsInterop, RO_INIT_SINGLETHREADED, RoInitialize,
            RoUninitialize,
        },
    },
    core::{HSTRING, factory},
};

use super::{Desktop, Message};

#[derive(Clone, Copy)]
pub enum Action {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
}

#[derive(Clone, PartialEq)]
struct Snapshot {
    status: MediaPlaybackStatus,
    track: Option<(String, String, String)>,
    can_play: bool,
    can_next: bool,
    can_previous: bool,
}

struct Apartment;

impl Apartment {
    fn initialize() -> windows::core::Result<Self> {
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            RoUninitialize();
        }
    }
}

pub struct MediaKeys {
    controls: SystemMediaTransportControls,
    token: i64,
    last: RefCell<Option<Snapshot>>,
    _apartment: Apartment,
}

impl MediaKeys {
    pub fn start(send: Sender<Message>, ctx: Context, native_window: isize) -> Option<Self> {
        let result = (|| -> windows::core::Result<Self> {
            let apartment = Apartment::initialize()?;
            let interop =
                factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
            let controls: SystemMediaTransportControls =
                unsafe { interop.GetForWindow(HWND(native_window as _))? };
            let token = controls.ButtonPressed(&TypedEventHandler::<
                SystemMediaTransportControls,
                SystemMediaTransportControlsButtonPressedEventArgs,
            >::new(move |_, event| {
                if let Some(event) = event.as_ref() {
                    let action = match event.Button()? {
                        Button::Play => Action::Play,
                        Button::Pause => Action::Pause,
                        Button::Stop => Action::Stop,
                        Button::Next => Action::Next,
                        Button::Previous => Action::Previous,
                        _ => return Ok(()),
                    };
                    if send.send(Message::MediaKey(action)).is_ok() {
                        ctx.request_repaint();
                    }
                }
                Ok(())
            }))?;
            Ok(Self {
                controls,
                token,
                last: RefCell::new(None),
                _apartment: apartment,
            })
        })();
        result
            .inspect_err(|error| eprintln!("Touches multimédia Rumby · {error}"))
            .ok()
    }

    pub fn update(&self, desktop: &Desktop) {
        let track = desktop.current.as_ref().map(|track| {
            (
                track.title.clone(),
                track.artist.clone(),
                track.album.clone(),
            )
        });
        let status = if desktop.playback.running() {
            MediaPlaybackStatus::Playing
        } else if desktop.playback.paused {
            MediaPlaybackStatus::Paused
        } else {
            MediaPlaybackStatus::Stopped
        };
        let state = Snapshot {
            status,
            can_play: track.is_some() || desktop.can_go_next(),
            can_next: desktop.can_go_next(),
            can_previous: !desktop.history.is_empty() || desktop.playback.position() > 3.0,
            track,
        };
        let mut last = self.last.borrow_mut();
        if last.as_ref() == Some(&state) {
            return;
        }
        let transport = &self.controls;
        let update = (|| -> windows::core::Result<()> {
            transport.SetIsEnabled(state.can_play)?;
            transport.SetIsPlayEnabled(state.can_play)?;
            transport.SetIsPauseEnabled(state.track.is_some())?;
            transport.SetIsStopEnabled(state.track.is_some())?;
            transport.SetIsNextEnabled(state.can_next)?;
            transport.SetIsPreviousEnabled(state.can_previous)?;
            transport.SetPlaybackStatus(state.status)?;
            if last.as_ref().and_then(|prior| prior.track.as_ref()) != state.track.as_ref() {
                let updater = transport.DisplayUpdater()?;
                updater.ClearAll()?;
                if let Some((title, artist, album)) = &state.track {
                    updater.SetType(MediaPlaybackType::Music)?;
                    let music = updater.MusicProperties()?;
                    music.SetTitle(&HSTRING::from(title))?;
                    music.SetArtist(&HSTRING::from(artist))?;
                    music.SetAlbumTitle(&HSTRING::from(album))?;
                }
                updater.Update()?;
            }
            Ok(())
        })();
        if let Err(error) = update {
            eprintln!("Commandes multimédia Rumby · {error}");
        }
        *last = Some(state);
    }
}

impl Drop for MediaKeys {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.token);
        let _ = self.controls.SetIsEnabled(false);
    }
}

impl Desktop {
    pub fn handle_media_key(&mut self, action: Action, ctx: &Context) {
        match action {
            Action::Next => self.next(ctx),
            Action::Previous => self.previous(ctx),
            Action::Play if !self.playback.running() => self.toggle_playback(ctx),
            Action::Pause if self.playback.running() => self.toggle_playback(ctx),
            Action::Play | Action::Pause => {}
            Action::Stop => self.stop_playback(),
        }
    }
}
