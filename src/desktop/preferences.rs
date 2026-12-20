use crate::desktop::i18n::tr;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::RepeatMode;
use super::appearance::Theme;
use super::columns::{ArtistAlbumOrder, TableLayouts};
use super::playback::Settings;
use crate::Result;

pub type Folders = BTreeMap<String, String>;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    #[serde(deserialize_with = "read_sources")]
    pub sources: Vec<super::sources::Config>,
    // Keep using the original SQLite file even if its former server is removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub address: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub token: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub user: String,
    pub emby_folders: BTreeMap<String, Folders>,
    pub audio: Settings,
    pub mcp: super::mcp::Settings,
    pub playback_modes: PlaybackModes,
    pub interface: InterfacePreferences,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct PlaybackModes {
    pub shuffle: bool,
    pub repeat: RepeatMode,
}

pub(super) const MIN_WINDOW_SIZE: [f32; 2] = [900.0, 560.0];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum NavigationSection {
    Artists,
    Albums,
    Genres,
    Years,
    Quality,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct InterfacePreferences {
    pub language: super::i18n::Language,
    pub mini_player: bool,
    pub mini_window_size: [f32; 2],
    pub window_size: [f32; 2],
    pub maximized: bool,
    pub navigation_width: f32,
    pub navigation_sections: BTreeSet<NavigationSection>,
    pub details_width: f32,
    pub playing_split: Option<f32>,
    pub tables: TableLayouts,
    pub artist_album_order: ArtistAlbumOrder,
    pub theme: Theme,
    pub karaoke: super::karaoke::Settings,
}

impl Default for InterfacePreferences {
    fn default() -> Self {
        Self {
            language: Default::default(),
            mini_player: false,
            mini_window_size: super::windows::MINI_SIZE,
            window_size: [1280.0, 800.0],
            maximized: false,
            navigation_width: 200.0,
            navigation_sections: BTreeSet::from([
                NavigationSection::Artists,
                NavigationSection::Albums,
            ]),
            details_width: 240.0,
            playing_split: None,
            tables: TableLayouts::default(),
            artist_album_order: ArtistAlbumOrder::default(),
            theme: Theme::default(),
            karaoke: Default::default(),
        }
    }
}

// Discard only retired providers. Keep reporting unknown or malformed settings.
fn read_sources<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Vec<super::sources::Config>, D::Error> {
    Vec::<serde_json::Value>::deserialize(input)?
        .into_iter()
        .filter(|item| {
            !matches!(
                item.get("kind").and_then(|kind| kind.as_str()),
                Some(
                    "AppleMusic"
                        | "YouTubeMusic"
                        | "Deezer"
                        | "Spotify"
                        | "Qobuz"
                        | "Tidal"
                        | "Radio"
                )
            )
        })
        .map(|item| serde_json::from_value(item).map_err(serde::de::Error::custom))
        .collect()
}

impl Preferences {
    pub fn load_desktop() -> Result<Self> {
        let mut prefs = Self::load_from(&config_path()?)?;
        let legacy = !prefs.address.is_empty() && !prefs.token.is_empty();
        prefs.import_emby();
        if legacy
            && prefs.address.is_empty()
            && let Err(error) = prefs.save()
        {
            eprintln!("Migration des réglages en mémoire uniquement · {error}");
        }
        Ok(prefs)
    }

    pub fn load() -> Result<Self> {
        let mut prefs = Self::load_from(&config_path()?)?;
        prefs.import_emby();
        Ok(prefs)
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&config_path()?)
    }

    pub fn save_playback_modes(modes: PlaybackModes) -> Result<()> {
        let mut preferences = Self::load()?;
        preferences.playback_modes = modes;
        preferences.save()
    }

    pub(super) fn save_interface(interface: &InterfacePreferences) -> Result<()> {
        let mut preferences = Self::load()?;
        preferences.interface = interface.clone();
        preferences.save()
    }

    fn load_from(path: &Path) -> Result<Self> {
        load_json(path)
    }

    fn save_to(&self, path: &Path) -> Result<()> {
        save_json(path, self, true)
    }
}

pub(super) fn load_json<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(err) => Err(err.into()),
    }
}

pub(super) fn save_json(path: &Path, value: &impl Serialize, pretty: bool) -> Result<()> {
    write_atomic(path, |writer| {
        if pretty {
            serde_json::to_writer_pretty(&mut *writer, value)?;
        } else {
            serde_json::to_writer(&mut *writer, value)?;
        }
        writer.write_all(b"\n")?;
        Ok(())
    })
}

pub(super) fn write_atomic(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<&File>) -> Result<()>,
) -> Result<()> {
    let dir = path
        .parent()
        .ok_or(tr("Dossier des réglages introuvable."))?;
    crate::platform::private_directory(dir)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let prefix = path.file_stem().unwrap_or_default().to_string_lossy();
    let draft = dir.join(format!(".{prefix}-{}-{stamp}", std::process::id()));
    let file = crate::platform::private_file()
        .write(true)
        .create_new(true)
        .open(&draft)?;
    let result = (|| -> Result<()> {
        let mut writer = BufWriter::new(&file);
        write(&mut writer)?;
        writer.flush()?;
        file.sync_all()?;
        drop(writer);
        drop(file);
        fs::rename(&draft, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(draft);
    }
    result
}

fn config_path() -> Result<PathBuf> {
    config_file("settings.json")
}

pub(super) fn config_file(name: &str) -> Result<PathBuf> {
    let root = crate::platform::config_root().ok_or(tr("Dossier des réglages introuvable."))?;
    Ok(root.join("rumby").join(name))
}

#[cfg(test)]
mod tests {
    use std::env;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::desktop::playback::OutputRate;

    #[test]
    fn retired_services_do_not_hide_personal_libraries() {
        let prefs: Preferences = serde_json::from_str(
            r#"{"sources":[
            {"kind":"AppleMusic"},{"kind":"Radio"},{"kind":"Folder","name":"Albums"},
            {"kind":"Spotify","web_playlists":[{"name":"Rock"}]},{"kind":"Deezer"},
            {"kind":"YouTubeMusic"},{"kind":"Qobuz"},{"kind":"Tidal"},
            {"kind":"Emby","name":"Maison","token":"test"}
        ]}"#,
        )
        .unwrap();
        assert_eq!(prefs.sources.len(), 2);
        assert_eq!(prefs.sources[0].name, "Albums");
        assert_eq!(prefs.sources[1].name, "Maison");
        assert_eq!(
            serde_json::to_value(prefs).unwrap()["sources"][1]["token"],
            "test"
        );
        assert!(
            serde_json::from_str::<Preferences>(r#"{"sources":[{"kind":"Unknown"}]}"#).is_err()
        );
    }

    #[test]
    fn language_defaults_to_system_and_survives_reload() {
        use crate::desktop::i18n::Language;
        let mut prefs: Preferences = serde_json::from_str(r#"{"interface":{}}"#).unwrap();
        assert_eq!(prefs.interface.language, Language::System);
        prefs.interface.language = Language::De;
        let saved = serde_json::to_string(&prefs).unwrap();
        let restored: Preferences = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.interface.language, Language::De);
    }

    #[test]
    fn saved_source_and_fixed_frequencies_keep_their_json_representation() {
        for (stored, rate) in [
            ("null", OutputRate::Source),
            ("192000", OutputRate::Fixed(192_000)),
        ] {
            let settings: Settings =
                serde_json::from_str(&format!(r#"{{"rate":{stored}}}"#)).unwrap();
            assert_eq!(settings.rate, rate);
            assert_eq!(
                serde_json::to_value(settings).unwrap()["rate"].to_string(),
                stored
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_prefers_exclusive_device_max_and_preserves_saved_audio_choices() {
        use crate::audio::windows::Backend;

        let defaults: Preferences = serde_json::from_str(r#"{"audio":{}}"#).unwrap();
        assert_eq!(defaults.audio.rate, OutputRate::DEVICE_MAX);
        assert_eq!(defaults.audio.backend, Backend::WasapiExclusive);
        assert_eq!(
            serde_json::to_value(&defaults).unwrap()["audio"]["rate"],
            "device_max"
        );

        let saved: Preferences =
            serde_json::from_str(r#"{"audio":{"rate":null,"backend":"wasapi"}}"#).unwrap();
        assert_eq!(saved.audio.rate, OutputRate::Source);
        assert_eq!(saved.audio.backend, Backend::Wasapi);
    }

    #[test]
    fn previous_mcp_settings_keep_the_enable_switch() {
        let preferences: Preferences =
            serde_json::from_str(r#"{"mcp":{"enabled":true,"token":"old","port":43761}}"#).unwrap();
        assert!(preferences.mcp.enabled);
        assert!(preferences.emby_folders.is_empty());
        assert_eq!(preferences.interface.theme, Theme::Rumby);
        assert_eq!(preferences.interface.playing_split, None);
        assert_eq!(
            preferences.interface.artist_album_order,
            ArtistAlbumOrder::Year
        );
    }

    #[test]
    fn navigation_sections_default_and_round_trip() {
        let mut preferences: Preferences = serde_json::from_str(r#"{"interface":{}}"#).unwrap();
        assert!(
            preferences.interface.navigation_sections
                == BTreeSet::from([NavigationSection::Artists, NavigationSection::Albums])
        );
        for sections in [
            BTreeSet::from([NavigationSection::Quality]),
            BTreeSet::new(),
        ] {
            preferences.interface.navigation_sections = sections.clone();
            let loaded: Preferences =
                serde_json::from_value(serde_json::to_value(&preferences).unwrap()).unwrap();
            assert!(loaded.interface.navigation_sections == sections);
        }
    }

    #[test]
    #[ignore = "set RUMBY_TEST_SCRATCH to an explicit scratch directory"]
    fn settings_survive_restart_and_keep_the_token_private() {
        let scratch = PathBuf::from(env::var_os("RUMBY_TEST_SCRATCH").unwrap());
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let folder = scratch.join(format!("rumby-settings-{}-{stamp}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("settings.json");
        let result = (|| -> Result<_> {
            let mut preferences = Preferences {
                catalog_id: None,
                address: "http://emby.local:8096".into(),
                token: "test-token".into(),
                user: "test-user".into(),
                emby_folders: [(
                    "account".into(),
                    [("music".into(), "Musique".into())].into(),
                )]
                .into(),
                audio: Settings {
                    gapless: true,
                    effects: Default::default(),
                    rate: OutputRate::Fixed(96_000),
                    target: "test-output".into(),
                    shared: true,
                    #[cfg(windows)]
                    backend: crate::audio::windows::Backend::Asio,
                },
                mcp: super::super::mcp::Settings { enabled: true },
                sources: Default::default(),
                interface: InterfacePreferences::default(),
                playback_modes: PlaybackModes {
                    shuffle: true,
                    repeat: RepeatMode::One,
                },
            };
            preferences
                .emby_folders
                .insert("empty".into(), Folders::new());
            use crate::desktop::columns::{Column, ColumnContext};
            preferences.interface.mini_player = true;
            preferences.interface.mini_window_size = [540., 174.];
            preferences.interface.window_size = [1630.0, 1020.0];
            preferences.interface.maximized = true;
            preferences.interface.theme = Theme::Nord;
            preferences.interface.karaoke.bass = 155;
            preferences.interface.karaoke.gentle = true;
            preferences.interface.playing_split = Some(0.6);
            preferences.interface.artist_album_order = ArtistAlbumOrder::Name;
            preferences.interface.navigation_sections =
                BTreeSet::from([NavigationSection::Albums, NavigationSection::Quality]);
            let album = preferences.interface.tables.get_mut(ColumnContext::Album);
            album.toggle(Column::Genre);
            album.resize([(Column::Title, 0.5), (Column::Genre, 0.2)]);
            preferences.save_to(&path)?;
            preferences.audio.rate = OutputRate::Source;
            preferences.save_to(&path)?;
            #[cfg(unix)]
            assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
            Preferences::load_from(&path)
        })();
        if path.exists() {
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(folder).unwrap();
        let loaded = result.unwrap();
        assert_eq!(loaded.emby_folders["account"]["music"], "Musique");
        assert!(loaded.emby_folders["empty"].is_empty());
        use crate::desktop::columns::{Column, ColumnContext};
        assert_eq!(loaded.interface.mini_window_size, [540., 174.]);
        assert_eq!(loaded.interface.window_size, [1630.0, 1020.0]);
        assert!(loaded.interface.maximized);
        assert!(loaded.interface.mini_player);
        assert_eq!(loaded.interface.theme, Theme::Nord);
        assert_eq!(loaded.interface.karaoke.bass, 155);
        assert!(loaded.interface.karaoke.gentle);
        assert_eq!(loaded.interface.playing_split, Some(0.6));
        assert_eq!(loaded.interface.artist_album_order, ArtistAlbumOrder::Name);
        assert!(
            loaded.interface.navigation_sections
                == BTreeSet::from([NavigationSection::Albums, NavigationSection::Quality])
        );
        let album = loaded.interface.tables.get(ColumnContext::Album);
        assert!(album.visible(Column::TrackNumber) && !album.visible(Column::Album));
        assert_eq!(
            album.columns().find(|(column, _)| *column == Column::Genre),
            Some((Column::Genre, 0.2))
        );
        let library = loaded.interface.tables.get(ColumnContext::Library);
        assert!(!library.visible(Column::TrackNumber) && !library.visible(Column::Genre));
        assert_eq!(loaded.address, "http://emby.local:8096");
        assert_eq!(loaded.token, "test-token");
        assert_eq!(loaded.user, "test-user");
        assert_eq!(loaded.audio.rate, OutputRate::Source);
        assert_eq!(loaded.audio.target, "test-output");
        assert!(loaded.audio.shared);
        assert!(loaded.mcp.enabled);
        assert!(loaded.playback_modes.shuffle);
        assert!(loaded.playback_modes.repeat == RepeatMode::One);
    }
}
