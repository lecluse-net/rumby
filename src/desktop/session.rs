use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::library::{Server, Track, TrackSource};
use super::preferences::{config_file, load_json, save_json};
use super::{RepeatMode, random_index};
use crate::{Result, source::valid_item_id};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct ListeningSession {
    pub emby_account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_source: Option<String>,
    pub current: Option<Track>,
    #[serde(rename = "manual_queue")]
    pub queue: VecDeque<Track>,
    #[serde(rename = "queue", skip_serializing)]
    legacy_queue: VecDeque<Track>,
    pub program: Program,
    pub history: Vec<Track>,
    pub position: f64,
    revision: u128,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Program {
    pub mixed: bool,
    tracks: Arc<Vec<Track>>,
    pending: VecDeque<usize>,
}

impl Program {
    pub fn new(tracks: Vec<Track>, selected: Option<usize>, shuffle: bool) -> Self {
        let first = selected.filter(|_| !shuffle).map_or(0, |index| index + 1);
        let pending = (first..tracks.len())
            .filter(|index| Some(*index) != selected)
            .collect();
        Self {
            tracks: Arc::new(tracks),
            pending,
            mixed: false,
        }
    }

    pub fn mixed(tracks: Vec<Track>, first: usize, shuffle: bool) -> Self {
        Self {
            mixed: true,
            ..Self::new(tracks, Some(first), shuffle)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    pub fn independent_of_emby(&self) -> bool {
        self.tracks
            .iter()
            .all(|track| !matches!(track.source, TrackSource::Emby(_)))
    }

    pub fn can_advance(&self, repeat: RepeatMode) -> bool {
        !self.pending.is_empty() || (repeat == RepeatMode::All && !self.tracks.is_empty())
    }

    pub fn upcoming(&self, repeat: RepeatMode) -> Option<&Track> {
        match self.pending.front() {
            Some(&index) => self.tracks.get(index),
            None if repeat == RepeatMode::All => self.tracks.first(),
            None => None,
        }
    }

    pub fn next(&mut self, shuffle: bool, repeat: RepeatMode) -> Option<Track> {
        if self.pending.is_empty() && repeat == RepeatMode::All {
            self.pending.extend(0..self.tracks.len());
        }
        let index = if shuffle && !self.pending.is_empty() {
            self.pending.remove(random_index(self.pending.len()))
        } else {
            self.pending.pop_front()
        }?;
        self.tracks.get(index).cloned()
    }

    pub fn retain(&mut self, allowed: impl Fn(&Track) -> bool) {
        if self.tracks.iter().all(&allowed) {
            self.pending.retain(|index| *index < self.tracks.len());
            return;
        }
        let mut indices = Vec::with_capacity(self.tracks.len());
        let mut next = 0;
        Arc::make_mut(&mut self.tracks).retain(|track| {
            let keep = allowed(track);
            indices.push(keep.then_some(next));
            next += usize::from(keep);
            keep
        });
        self.pending = self
            .pending
            .iter()
            .filter_map(|index| indices.get(*index).copied().flatten())
            .collect();
    }
}

// Serialize snapshots off the UI thread. A change of playback position alone
// must not rewrite a potentially very large playlist.
pub(super) static WRITER: Mutex<()> = Mutex::new(());

pub(super) fn checkpoint(state: Arc<Mutex<super::Desktop>>) {
    let mut previous = None;
    let mut revision = 0;
    let mut position = 0.;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let Ok(desktop) = state.lock() else { return };
        if desktop.startup_session.is_some() && desktop.queue.is_empty() {
            continue;
        }
        let mut queue = std::hash::DefaultHasher::new();
        for track in &desktop.queue {
            (&track.source, &track.playlist_item_id).hash(&mut queue);
        }
        let key = (
            desktop.detail_version,
            desktop.startup_session.is_some(),
            queue.finish(),
            desktop.history.len(),
            desktop.program.tracks.len(),
            desktop.program.pending.len(),
        );
        let now = desktop.playback.position();
        if previous != Some(key) {
            let session = desktop.listening_session();
            let _writer = WRITER.lock().unwrap();
            drop(desktop);
            match session.save() {
                Ok(id) => {
                    revision = id;
                    position = now;
                    previous = Some(key);
                }
                Err(e) => eprintln!("Session de lecture Rumby · {e}"),
            }
        } else if (position - now).abs() >= 5. || (position != now && !desktop.playback.playing()) {
            drop(desktop);
            let result = config_file("position.json")
                .and_then(|path| save_json(&path, &(revision, now), false));
            match result {
                Ok(()) => position = now,
                Err(e) => eprintln!("Position de lecture Rumby · {e}"),
            }
        }
    }
}

impl ListeningSession {
    pub fn load() -> Result<Self> {
        Self::load_from(&config_file("session.json")?)
    }

    fn load_from(path: &std::path::Path) -> Result<Self> {
        // Older versions shared listening.json with favorites and recent plays.
        let mut session: Self = if path.try_exists()? {
            load_json(path)?
        } else {
            load_json(&path.with_file_name("listening.json"))?
        };
        if session.revision != 0
            && let Ok((revision, position)) =
                load_json::<(u128, f64)>(&path.with_file_name("position.json"))
            && revision == session.revision
        {
            session.position = position;
        }
        if session.program.is_empty() && !session.legacy_queue.is_empty() {
            session.program = Program::new(
                std::mem::take(&mut session.legacy_queue).into(),
                None,
                false,
            );
        }
        Ok(session)
    }

    pub fn new(
        emby_account: Option<String>,
        current: Option<Track>,
        queue: VecDeque<Track>,
        program: Program,
        history: Vec<Track>,
        position: f64,
    ) -> Self {
        Self {
            emby_account,
            library_source: None,
            current,
            queue,
            program,
            history,
            position,
            legacy_queue: VecDeque::new(),
            revision: 0,
        }
    }

    pub fn save(mut self) -> Result<u128> {
        self.revision = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_nanos();
        save_json(&config_file("session.json")?, &self, false)?;
        Ok(self.revision)
    }

    pub fn keep_available(&mut self, server: Option<&Server>) {
        let same_account = self
            .emby_account
            .as_ref()
            .is_some_and(|stored| server.is_some_and(|server| server.account_key() == *stored));
        let available = |track: &Track| match &track.source {
            TrackSource::Emby(id) => same_account && valid_item_id(id),
            TrackSource::File(path) => path.is_file(),
            TrackSource::Remote(..) => true,
        };
        self.retain_tracks(available);
    }

    pub fn retain_tracks(&mut self, available: impl Fn(&Track) -> bool) {
        if self.current.as_ref().is_some_and(|track| !available(track)) {
            self.current = None;
            self.position = 0.0;
        }
        self.queue.retain(&available);
        self.history.retain(&available);
        self.program.retain(available);
    }

    pub fn resume_position(&self, track: &Track) -> f64 {
        if self.position.is_finite()
            && self.position > 0.0
            && (track.duration <= 0.0 || self.position < track.duration - 0.05)
        {
            self.position
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    #[cfg(unix)]
    use std::os::unix::ffi::OsStringExt;
    #[cfg(windows)]
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    use super::*;
    use crate::desktop::library::Item;

    #[test]
    fn session_migrates_and_ignores_stale_positions() {
        let dir = std::env::temp_dir().join(format!("rumby-resume-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let legacy = dir.join("listening.json");
        let path = dir.join("session.json");
        let position = dir.join("position.json");
        let old = ListeningSession {
            position: 7.,
            ..Default::default()
        };
        save_json(&legacy, &old, false).unwrap();
        assert_eq!(ListeningSession::load_from(&path).unwrap().position, 7.);
        let current = ListeningSession {
            position: 8.,
            revision: 123,
            ..Default::default()
        };
        save_json(&path, &current, false).unwrap();
        save_json(&position, &(122, 99.), false).unwrap();
        assert_eq!(ListeningSession::load_from(&path).unwrap().position, 8.);
        save_json(&position, &(123, 12.), false).unwrap();
        assert_eq!(ListeningSession::load_from(&path).unwrap().position, 12.);
        assert_eq!(load_json::<ListeningSession>(&legacy).unwrap().position, 7.);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preloading_never_consumes_the_next_title() {
        let a = Track::local("a.flac".into());
        let b = Track::local("b.flac".into());
        let mut program = Program::new(vec![a.clone(), b.clone()], Some(0), false);
        for _ in 0..2 {
            assert_eq!(program.upcoming(RepeatMode::Off).unwrap().source, b.source);
        }
        assert_eq!(
            program.next(false, RepeatMode::Off).unwrap().source,
            b.source
        );
        assert!(program.upcoming(RepeatMode::Off).is_none());
        assert_eq!(program.upcoming(RepeatMode::All).unwrap().source, a.source);
    }

    #[test]
    fn session_preserves_queue_order_and_non_utf8_file_names() {
        #[cfg(unix)]
        let file = PathBuf::from(OsString::from_vec(vec![b'/', b'm', 0xff]));
        #[cfg(windows)]
        let file = PathBuf::from(OsString::from_wide(&[67, 58, 92, 0xd800]));
        let emby = Track::from(&Item {
            id: "track-2".into(),
            playlist_item_id: Some("entry2".into()),
            ..Default::default()
        });
        let session = ListeningSession {
            current: Some(Track::local(file.clone())),
            position: 13.5,
            queue: [emby.clone(), emby].into(),
            ..Default::default()
        };
        let saved = serde_json::to_vec(&session).unwrap();
        let mut restored: ListeningSession = serde_json::from_slice(&saved).unwrap();
        assert!(restored.current.as_ref().unwrap().source == TrackSource::File(file.clone()));
        assert_eq!(restored.position, 13.5);
        assert_eq!(restored.queue.len(), 2);
        assert_eq!(
            restored.queue[0].playlist_item_id.as_deref(),
            Some("entry2")
        );

        restored.queue.clear();
        let saved = serde_json::to_vec(&restored).unwrap();
        let cleared: ListeningSession = serde_json::from_slice(&saved).unwrap();
        assert!(cleared.queue.is_empty());
        assert!(cleared.current.unwrap().source == TrackSource::File(file));
        assert_eq!(cleared.position, 13.5);
    }

    #[test]
    fn a_saved_emby_track_requires_the_same_account() {
        let configured =
            Server::from_settings("http://emby.local:8096/emby", "token", "user").unwrap();
        let mut session = ListeningSession {
            current: Some(Track::from(&Item {
                id: "first".into(),
                run_time_ticks: Some(100_000_000),
                ..Default::default()
            })),
            emby_account: Some(configured.account_key()),
            position: 3.0,
            ..Default::default()
        };
        session.keep_available(Some(&configured));
        assert_eq!(
            session.resume_position(session.current.as_ref().unwrap()),
            3.0
        );
        session.position = 10.0;
        assert_eq!(
            session.resume_position(session.current.as_ref().unwrap()),
            0.0
        );

        let different =
            Server::from_settings("http://emby.local:8096/emby", "another", "user").unwrap();
        session.keep_available(Some(&different));
        assert!(session.current.is_none());
        assert_eq!(session.position, 0.0);
    }
}
