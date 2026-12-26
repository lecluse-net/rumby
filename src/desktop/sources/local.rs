//! Persistent index for local folders. Network providers never enter this module.
use crate::desktop::i18n::tr;
mod online;

use super::super::{CoverKey, library};
use super::{Cache, Config, Entry, Kind, Record, Track, TrackSource, records, write_record};
use crate::{Result, platform};
use rusqlite::{Connection, OptionalExtension, params};

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, UNIX_EPOCH};

#[derive(Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Automation {
    pub filenames: bool,
    pub metadata: bool,
    pub lyrics: bool,
    pub contact: String,
}

impl Automation {
    pub(super) fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub(super) fn validate(&self) -> Result<()> {
        if self.metadata || self.lyrics {
            online::validate_contact(self.contact.trim())?;
        }
        Ok(())
    }

    fn steps(&self) -> impl Iterator<Item = Mode> {
        let contact = || self.contact.trim().to_owned();
        [
            self.filenames.then_some(Mode::Filenames),
            self.metadata.then(|| Mode::Online(contact())),
            self.lyrics.then(|| Mode::Lyrics(contact())),
        ]
        .into_iter()
        .flatten()
    }
}

#[derive(Default, Clone)]
pub(super) struct Progress {
    pub stage: String,
    pub done: usize,
    pub total: usize,
    pub changed: usize,
    pub errors: usize,
    pub detail: String,
    pub missing: Option<(usize, usize)>,
    pub warnings: Vec<String>,
}

#[derive(Default, Clone)]
pub(in crate::desktop) struct Job {
    pub(super) automation: Automation,
    pub(super) progress: Arc<Mutex<Progress>>,
    pub(super) cancel: Arc<AtomicBool>,
}

impl Job {
    pub(super) fn new(automation: Automation) -> Self {
        Self {
            automation,
            ..Default::default()
        }
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    fn check(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(tr("Opération annulée.").into());
        }
        Ok(())
    }
    fn report(&self, progress: &Progress) {
        *self.progress.lock().unwrap() = progress.clone();
    }
}

fn save_art(cache: &Cache, bytes: &[u8]) -> Result<String> {
    let id = format!("art-{:x}", Sha256::digest(bytes));
    let key = CoverKey::new(&id, "full");
    let small = CoverKey::new(format!("{id}-thumb"), "thumb");
    if cache.cover(&small)?.is_some() && cache.cover(&key)?.is_some() {
        return Ok(id);
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode()?;
    let encode = |size| {
        let mut out = Vec::new();
        let scaled = if image.width().max(image.height()) > size {
            image.thumbnail(size, size)
        } else {
            image.clone()
        };
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&scaled.to_rgb8())?;
        Ok::<_, image::ImageError>(out)
    };
    cache.store_cover(&key, &encode(1600)?)?;
    cache.store_cover(&small, &encode(96)?)?;
    Ok(id)
}

fn timestamp(path: &Path) -> Result<String> {
    let m = fs::metadata(path)?;
    Ok(format!(
        "{}-{}",
        m.len(),
        m.modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ))
}

struct File {
    path: PathBuf,
    picture: Option<PathBuf>,
    audio: String,
    lyrics: String,
    stamp: String,
}

fn discover(root: &Path, job: &Job) -> Result<Vec<File>> {
    let mut dirs = vec![root.to_owned()];
    let mut files = Vec::new();
    while let Some(dir) = dirs.pop() {
        job.check()?;
        let mut audio = Vec::new();
        let mut pictures = Vec::new();
        let mut sidecars = std::collections::HashSet::new();
        for entry in fs::read_dir(&dir).map_err(|e| format!("{} · {e}", dir.display()))? {
            job.check()?;
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                dirs.push(path);
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            match path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase()
                .as_str()
            {
                "mp3" | "flac" | "wav" | "aif" | "aiff" | "m4a" | "mp4" | "aac" | "opus"
                | "ogg" | "oga" | "wma" | "alac" | "ape" | "wv" | "dsf" | "dff" | "m4b" | "mpc" => {
                    audio.push(path)
                }
                "jpg" | "jpeg" | "png" => pictures.push(path),
                "lrc" | "txt" => {
                    sidecars.insert(path);
                }
                _ => {}
            }
        }
        pictures.sort();
        let named = |name: &str| {
            pictures
                .iter()
                .find(|p| p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(name)))
        };
        let album = ["cover", "folder", "front", "album", "artwork"]
            .into_iter()
            .find_map(named);
        for path in audio {
            let picture = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(named)
                .or(album)
                .cloned();
            let audio = timestamp(&path)?;
            let mut stamp = audio.clone();
            let mut lyrics = String::new();
            for sidecar in library::sidecars(&path) {
                if sidecars.contains(&sidecar)
                    && let Ok(time) = timestamp(&sidecar)
                {
                    lyrics.push_str(&format!("|{}:{time}", sidecar.display()));
                }
            }
            if let Some(pic) = &picture {
                stamp.push_str(&format!("|{}:{}", pic.display(), timestamp(pic)?));
            }
            files.push(File {
                path,
                picture,
                audio,
                lyrics,
                stamp,
            });
        }
        job.progress.lock().unwrap().total = files.len();
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn probe(path: &Path) -> Result<(Record, bool, String)> {
    let output=platform::command("ffprobe").env_remove("EMBY_TOKEN").args([
        "-v","error","-protocol_whitelist","file","-show_entries",
        "stream=codec_type,codec_name,bits_per_sample,bits_per_raw_sample,sample_rate,bit_rate,duration:stream_disposition=attached_pic:stream_tags=title,artist,album,album_artist,date,genre,track,disc,lyrics,musicbrainz_albumid,musicbrainz_trackid:format=duration,bit_rate:format_tags=title,artist,album,album_artist,date,genre,track,disc,lyrics,musicbrainz_albumid,musicbrainz_trackid",
        "-of","json","-i"]).arg(path).output()?;
    if !output.status.success() {
        return Err(tr("FFprobe ne peut pas lire ce fichier.").into());
    }
    let data: Value = serde_json::from_slice(&output.stdout)?;
    let streams = data["streams"].as_array().ok_or(tr("Flux audio absent."))?;
    let audio = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .ok_or(tr("Aucune piste audio."))?;
    let attached = streams
        .iter()
        .any(|s| s["disposition"]["attached_pic"] == 1);
    let format = &data["format"];
    let tag = |key: &str| {
        [&format["tags"], &audio["tags"]]
            .into_iter()
            .filter_map(Value::as_object)
            .flat_map(|map| map.iter())
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .and_then(|(_, v)| v.as_str())
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let number = |v: &Value| {
        v.as_u64()
            .or_else(|| v.as_str()?.parse().ok())
            .unwrap_or_default()
    };
    let index = |s: String| {
        s.split('/')
            .next()
            .unwrap_or_default()
            .parse()
            .unwrap_or_default()
    };
    let mut track = Track::local(path.to_owned());
    let title = tag("title");
    let title_from_file = title.is_empty();
    if !title_from_file {
        track.title = title;
    }
    track.artist = tag("artist");
    if track.artist.is_empty() {
        track.artist = tag("album_artist");
    }
    track.album = tag("album");
    track.duration = [&format["duration"], &audio["duration"]]
        .into_iter()
        .filter_map(|v| v.as_str()?.parse::<f64>().ok())
        .find(|n| n.is_finite() && *n > 0.)
        .unwrap_or_default();
    let r = Record {
        track,
        title_from_file,
        codec: audio["codec_name"].as_str().unwrap_or_default().to_owned(),
        bits: number(&audio["bits_per_raw_sample"]).max(number(&audio["bits_per_sample"])),
        rate: number(&audio["sample_rate"]),
        kbps: number(&audio["bit_rate"]).max(number(&format["bit_rate"])) / 1000,
        number: index(tag("track")),
        disc: index(tag("disc")),
        genre: tag("genre"),
        year: tag("date").get(..4).and_then(|v| v.parse().ok()),
        release: tag("musicbrainz_albumid"),
        recording: tag("musicbrainz_trackid"),
        art: None,
    };
    Ok((r, attached, tag("lyrics")))
}

pub(in crate::desktop) fn mp4_lyrics(path: &Path) -> Option<String> {
    probe(path).ok().map(|(_, _, lyrics)| lyrics)
}

pub(in crate::desktop) fn cached_lyrics(cache: &Cache, track: &Track) -> Option<String> {
    let TrackSource::File(path) = &track.source else {
        return None;
    };
    cache
        .index()
        .ok()?
        .query_row(
            "SELECT online FROM local_lyrics WHERE source=?1 AND id=?2 AND audio=?3",
            params![
                track.source_id.as_ref()?,
                serde_json::to_vec(&track.source).ok()?,
                timestamp(path).ok()?
            ],
            |row| row.get(0),
        )
        .ok()
}

fn scan(cache: &Cache, db: &Connection, key: &str, root: &Path, job: &Job) -> Result<()> {
    let mut progress = Progress {
        stage: tr("Recherche de fichiers audio").into(),
        ..Default::default()
    };
    job.report(&progress);
    let files = discover(root, job)?;
    progress.total = files.len();
    progress.stage = tr("Analyse des fichiers").into();
    db.execute_batch("PRAGMA temp_store=MEMORY; CREATE TEMP TABLE IF NOT EXISTS seen(path BLOB PRIMARY KEY); DELETE FROM seen;")?;
    let mut covers = std::collections::HashMap::new();
    for file in files {
        job.check()?;
        progress.detail = file
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        job.report(&progress);
        let path = serde_json::to_vec(&TrackSource::File(file.path.clone()))?;
        db.execute("INSERT INTO seen VALUES(?1)", [&path])?;
        let previous: Option<(String, Option<String>, Option<String>)> = db
            .query_row(
                "SELECT t.stamp,l.audio,l.stamp FROM tracks t LEFT JOIN local_lyrics l USING(source,id)
                 WHERE t.source=?1 AND t.id=?2",
                params![key, path],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let mut probed = None;
        let mut changed = false;
        if previous.as_ref().map(|p| &p.0) != Some(&file.stamp) {
            let (mut r, attached, text) = match probe(&file.path) {
                Ok(result) => result,
                Err(err) if err.downcast_ref::<std::io::Error>().is_some() => return Err(err),
                Err(_) => {
                    progress.errors += 1;
                    progress.done += 1;
                    continue;
                }
            };
            probed = Some(text);
            r.track.source_id = Some(key.to_owned());
            // A replacement folder image must not discard manually completed tags.
            if previous.as_ref().and_then(|p| p.1.as_ref()) == Some(&file.audio) {
                let data: Vec<u8> = db.query_row(
                    "SELECT data FROM tracks WHERE source=?1 AND id=?2",
                    params![key, path],
                    |row| row.get(0),
                )?;
                r = serde_json::from_slice(&data)?;
                r.art = None;
            }
            if attached {
                r.art = library::cover_png(&r.track, 1600)
                    .and_then(|bytes| save_art(cache, &bytes).ok());
            }
            if r.art.is_none()
                && let Some(pic) = file.picture
            {
                r.art = covers
                    .entry(pic.clone())
                    .or_insert_with(|| {
                        if fs::metadata(&pic).ok()?.len() > 20 * 1024 * 1024 {
                            return None;
                        }
                        save_art(cache, &fs::read(pic).ok()?).ok()
                    })
                    .clone();
            }
            write_record(db, key, &r, &file.stamp)?;
            changed = true;
        }
        if !previous.is_some_and(|(_, audio, lyrics)| {
            audio.as_ref() == Some(&file.audio) && lyrics.as_ref() == Some(&file.lyrics)
        }) {
            let details = library::local_details(&file.path, false, probed);
            let available = details.lyrics.iter().any(|l| !l.text.trim().is_empty());
            db.execute("INSERT INTO local_lyrics(source,id,audio,stamp,available) VALUES(?1,?2,?3,?4,?5)
                ON CONFLICT(source,id) DO UPDATE SET audio=excluded.audio, stamp=excluded.stamp,
                available=excluded.available, online=CASE WHEN audio=excluded.audio THEN online END",
                params![key,path,file.audio,file.lyrics,available])?;
            changed = true;
        }
        progress.changed += usize::from(changed);
        progress.done += 1;
    }
    job.check()?;
    let tx = db.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM tracks WHERE source=?1 AND id NOT IN (SELECT path FROM seen)",
        [key],
    )?;
    tx.execute(
        "DELETE FROM local_lyrics WHERE source=?1 AND id NOT IN (SELECT path FROM seen)",
        [key],
    )?;
    tx.commit()?;
    progress.stage = tr("Scan terminé").into();
    progress.detail.clear();
    job.report(&progress);
    Ok(())
}

fn normalized(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn hints(r: &Record) -> (&str, &str) {
    let t = &r.track;
    if r.title_from_file {
        let raw = t.title.trim();
        let rest = raw.trim_start_matches(|c: char| c.is_ascii_digit());
        let title = if (1..=3).contains(&(raw.len() - rest.len()))
            && rest.starts_with([' ', '-', '.', '_'])
        {
            rest.trim_start_matches([' ', '-', '.', '_'])
        } else {
            raw
        };
        if let Some((artist, name)) = title.split_once(" - ")
            && (t.artist.is_empty() || normalized(&t.artist) == normalized(artist))
        {
            return (artist, name);
        }
        if !title.is_empty() {
            return (&t.artist, title);
        }
    }
    (&t.artist, &t.title)
}

fn filenames(db: &Connection, key: &str, job: &Job) -> Result<()> {
    let rows = records(db, key)?;
    let mut p = Progress {
        stage: tr("Noms de fichiers").into(),
        total: rows.len(),
        ..Default::default()
    };
    for mut r in rows {
        job.check()?;
        if let TrackSource::File(path) = &r.track.source
            && let Some(stem) = path.file_stem().and_then(|v| v.to_str())
            && stem.contains(" - ")
            && r.title_from_file
        {
            let (artist, title) = hints(&r);
            if !artist.trim().is_empty()
                && !title.trim().is_empty()
                && title != stem
                && stem.ends_with(&format!("{artist} - {title}"))
            {
                let title = title.trim().to_owned();
                if r.track.artist.is_empty() {
                    r.track.artist = artist.trim().into();
                }
                r.track.title = title;
                r.title_from_file = false;
                db.execute(
                    "UPDATE tracks SET data=?1 WHERE source=?2 AND id=?3",
                    params![
                        serde_json::to_vec(&r)?,
                        key,
                        serde_json::to_vec(&r.track.source)?
                    ],
                )?;
                p.changed += 1;
            }
        }
        p.done += 1;
        job.report(&p);
    }
    Ok(())
}

pub(super) enum Mode {
    Scan,
    Online(String),
    Lyrics(String),
    Filenames,
}

pub(super) fn cached(cache: &Cache, key: &str) -> Result<Vec<Entry>> {
    Ok(records(&cache.index()?, key)?
        .into_iter()
        .map(Record::entry)
        .collect())
}

#[cfg(test)]
fn run(cache: &Cache, config: &Config, mode: Mode, job: &Job) -> Result<Vec<Entry>> {
    run_with_preview(cache, config, mode, job, |_| {})
}

pub(super) fn run_with_preview(
    cache: &Cache,
    config: &Config,
    mode: Mode,
    job: &Job,
    preview: impl FnOnce(Vec<Entry>),
) -> Result<Vec<Entry>> {
    if !config.enabled || config.kind != Kind::Folder {
        return Err(tr("Un dossier local est requis.").into());
    }
    config.validate()?;
    let db = cache.index()?;
    let key = config.key();
    let perform = |step| match step {
        Mode::Online(contact) => online::enrich(cache, &db, &key, job, &contact),
        Mode::Lyrics(contact) => online::lyrics(&db, &key, job, &contact),
        Mode::Filenames => filenames(&db, &key, job),
        Mode::Scan => scan(cache, &db, &key, Path::new(&config.address), job),
    };
    let scanning = matches!(mode, Mode::Scan);
    perform(mode)?;
    if scanning {
        let mut summary = job.progress.lock().unwrap().clone();
        let mut preview = Some(preview);
        for step in config.automation.steps() {
            job.check()?;
            if !matches!(step, Mode::Filenames)
                && let Some(show) = preview.take()
            {
                show(records(&db, &key)?.into_iter().map(Record::entry).collect());
            }
            job.report(&Progress::default());
            let label = match &step {
                Mode::Online(_) => "MusicBrainz",
                Mode::Lyrics(_) => "LRCLIB",
                Mode::Filenames => tr("Noms de fichiers"),
                Mode::Scan => tr("Indexation locale"),
            };
            let result = perform(step);
            job.check()?;
            let progress = job.progress.lock().unwrap();
            summary.changed += progress.changed;
            summary.errors += progress.errors;
            if let Err(error) = result {
                summary.warnings.push(format!("{label} · {error}"));
                summary.errors += 1;
            }
        }
        job.report(&summary);
    }
    let rows = records(&db, &key)?;
    let incomplete = rows
        .iter()
        .filter(|r| r.title_from_file || r.track.artist.is_empty() || r.track.album.is_empty())
        .count();
    let missing = db.query_row(
        "SELECT count(*) FROM local_lyrics WHERE source=?1 AND available=0 AND online IS NULL",
        [&key],
        |r| r.get::<_, i64>(0),
    )?;
    job.progress.lock().unwrap().missing = Some((incomplete, missing as usize));
    Ok(rows.into_iter().map(Record::entry).collect())
}

#[cfg(test)]
mod tests {
    use super::super::{Collection, Sources, store_rows, stored_track};
    use super::*;
    use crate::desktop::catalog::Catalog;

    #[test]
    fn folder_settings_round_trip_and_select_only_requested_steps() {
        let legacy: Config =
            serde_json::from_str(r#"{"kind":"Folder","name":"Albums","address":"/music"}"#)
                .unwrap();
        assert_eq!(legacy.automation.steps().count(), 0);
        for mask in 0..8 {
            let mut config = legacy.clone();
            config.automation = Automation {
                filenames: mask & 1 != 0,
                metadata: mask & 2 != 0,
                lyrics: mask & 4 != 0,
                contact: String::new(),
            };
            assert_eq!(config.automation.validate().is_ok(), mask < 2);
            config.automation.contact = "test@example.org".into();
            let saved = serde_json::to_string(&config).unwrap();
            let loaded: Config = serde_json::from_str(&saved).unwrap();
            assert!(loaded == config);
            assert_eq!(loaded.key(), legacy.key());
            let mut steps = loaded.automation.steps();
            if mask & 1 != 0 {
                assert!(matches!(steps.next(), Some(Mode::Filenames)));
            }
            if mask & 2 != 0 {
                assert!(matches!(steps.next(),Some(Mode::Online(c)) if c == "test@example.org"));
            }
            if mask & 4 != 0 {
                assert!(matches!(steps.next(),Some(Mode::Lyrics(c)) if c == "test@example.org"));
            }
            assert!(steps.next().is_none());
        }
    }

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    #[ignore = "requires FFmpeg and RUMBY_TEST_SCRATCH"]
    fn scan_shares_the_existing_catalog_and_preserves_other_sources() -> Result<()> {
        let scratch = PathBuf::from(std::env::var_os("RUMBY_TEST_SCRATCH").unwrap());
        let root = scratch.join(format!(
            "rumby-index-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        let _scratch = Scratch(root.clone());
        let album = root.join("Musique/Album");
        fs::create_dir_all(&album)?;
        let path = album.join("01.flac");
        let status = platform::command("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=96000:duration=1",
                "-sample_fmt",
                "s32",
                "-metadata",
                "TITLE=Été",
                "-metadata",
                "ARTIST=Test",
                "-metadata",
                "ALBUM=Essai",
                "-metadata",
                "track=1/10",
                "-metadata",
                "genre=Rock",
                "-metadata",
                "date=2025",
            ])
            .arg(&path)
            .status()?;
        assert!(status.success());
        let before = fs::read(&path)?;
        let image = album.join("Folder.png");
        image::RgbImage::from_pixel(120, 120, image::Rgb([75, 120, 190])).save(&image)?;
        let db_path = root.join("catalog.sqlite3");
        let db = Connection::open(&db_path)?;
        db.execute_batch("CREATE TABLE snapshot(id INTEGER PRIMARY KEY,data BLOB NOT NULL);")?;
        db.execute(
            "INSERT INTO snapshot VALUES(1,?1)",
            [serde_json::to_vec(&Catalog::default())?],
        )?;
        drop(db);
        let cache = Cache::fixture(db_path);
        let config = Config {
            kind: Kind::Folder,
            name: "Test".into(),
            address: root.join("Musique").to_str().unwrap().into(),
            ..Default::default()
        };
        let rows = run(&cache, &config, Mode::Scan, &Job::default())?;
        let mut service = config.clone();
        service.kind = Kind::Plex;
        for mode in [
            Mode::Filenames,
            Mode::Lyrics("test@example.org".into()),
            Mode::Online("test@example.org".into()),
        ] {
            assert!(run(&cache, &service, mode, &Job::default()).is_err());
        }
        let mut off = config.clone();
        off.enabled = false;
        assert!(run(&cache, &off, Mode::Scan, &Job::default()).is_err());
        assert_eq!(off.key(), config.key());
        assert_eq!(cached(&cache, &config.key())?.len(), 1);
        assert!(cache.load()?.is_some());
        assert_eq!(rows.len(), 1);
        let track = &rows[0].track;
        assert_eq!(track.title, "Été");
        assert_eq!(track.artist, "Test");
        assert_eq!(track.album, "Essai");
        assert_eq!(track.source_id, Some(config.key()));
        assert_eq!(rows[0].number.1, 1);
        assert_eq!(rows[0].genre.to_lowercase(), "rock");
        assert_eq!(rows[0].year, Some(2025));
        let mut state = Sources::default();
        state.collections.insert(
            config.key(),
            Collection {
                rows: cached(&cache, &config.key())?,
                ..Default::default()
            },
        );
        let library = state.combined(None, None);
        assert_eq!(library.artists[0].name, "Test");
        assert_eq!(library.albums[0].name, "Essai");
        assert!(library.albums[0].cover().is_some());
        assert_eq!(library.tracks[0].audio_resolution().1, Some(96000));
        let playable = Track::from(&library.tracks[0]);
        assert_eq!(playable.source, track.source);
        assert_eq!(playable.source_id, track.source_id);
        assert_eq!(playable.position_in(&library.tracks), Some(0));
        assert_eq!(rows[0].quality.2, 96000);
        let info = stored_track(&cache, track).unwrap();
        let id = info.art.unwrap();
        assert!(cache.cover(&CoverKey::new(&id, "full"))?.is_some());
        assert!(
            cache
                .cover(&CoverKey::new(format!("{id}-thumb"), "thumb"))?
                .is_some()
        );
        store_rows(&cache, "other", &rows, None)?;
        let db = cache.index()?;
        assert_eq!(
            db.query_row("SELECT count(DISTINCT source) FROM tracks", [], |row| row
                .get::<_, i64>(
                0
            ))?,
            2
        );
        let job = Job::default();
        run(&cache, &config, Mode::Scan, &job)?;
        assert_eq!(job.progress.lock().unwrap().changed, 0);
        assert_eq!(job.progress.lock().unwrap().missing, Some((0, 1)));
        let get = || library::Details::load(track, None, Some(&cache), None).lyrics;
        fs::write(path.with_extension("txt"), "Test")?;
        run(&cache, &config, Mode::Scan, &job)?;
        assert_eq!(job.progress.lock().unwrap().missing, Some((0, 0)));
        assert_eq!(get()[0].text, "Test");
        fs::write(path.with_extension("lrc"), "\u{feff}[00:00.25]Test")?;
        run(&cache, &config, Mode::Scan, &job)?;
        assert_eq!(get()[0].time, Some(0.25));
        assert_eq!(job.progress.lock().unwrap().changed, 1);
        run(&cache, &config, Mode::Scan, &job)?;
        assert_eq!(job.progress.lock().unwrap().changed, 0);
        fs::remove_file(path.with_extension("txt"))?;
        fs::remove_file(path.with_extension("lrc"))?;
        run(&cache, &config, Mode::Scan, &job)?;
        assert!(get().is_empty());
        assert_eq!(job.progress.lock().unwrap().missing, Some((0, 1)));
        db.execute(
            "UPDATE local_lyrics SET online='[00:00.50]Cache' WHERE source=?1",
            [config.key()],
        )?;
        assert_eq!(get()[0].time, Some(0.5));
        fs::write(path.with_extension("txt"), "Local")?;
        assert_eq!(get()[0].text, "Local");

        let mp4 = album.join("02 - Artiste - Démo.m4a");
        assert!(
            platform::command("ffmpeg")
                .args(["-nostdin", "-v", "error", "-i"])
                .arg(&path)
                .args(["-map_metadata", "-1", "-metadata", "lyrics=[00:00.75]Test"])
                .arg(&mp4)
                .status()?
                .success()
        );
        let added = run(&cache, &config, Mode::Scan, &job)?;
        assert_eq!(added.len(), 2);
        assert_eq!(job.progress.lock().unwrap().missing, Some((1, 0)));
        let new = added
            .iter()
            .find(|r| r.track.source != track.source)
            .unwrap();
        assert_eq!(new.track.artist, "");
        assert_eq!(
            library::Details::load(&new.track, None, Some(&cache), None).lyrics[0].time,
            Some(0.75)
        );
        let mut automatic = config.clone();
        automatic.automation.filenames = true;
        // Invalid contact in hand-edited settings must not hide a successful local scan.
        automatic.automation.metadata = true;
        automatic.automation.lyrics = true;
        let mut shown = false;
        let filled = run_with_preview(&cache, &automatic, Mode::Scan, &job, |rows| {
            assert!(rows.iter().any(|r| r.track.title == "Démo"));
            shown = true;
        })?;
        assert!(shown);
        assert_eq!(job.progress.lock().unwrap().warnings.len(), 2);
        run(&cache, &automatic, Mode::Filenames, &job)?;
        assert!(job.progress.lock().unwrap().warnings.is_empty());
        let new = filled
            .iter()
            .find(|r| r.track.source != track.source)
            .unwrap();
        assert_eq!(new.track.artist, "Artiste");
        assert_eq!(new.track.title, "Démo");
        image::RgbImage::new(32, 32).save(&image)?;
        let refreshed = run(&cache, &config, Mode::Scan, &job)?;
        assert!(refreshed.iter().any(|r| r.track.title == "Démo"));
        assert!(run(&cache, &config, Mode::Lyrics(String::new()), &job).is_err());
        fs::remove_file(mp4)?;
        let original = rows[0].art.clone();
        image::RgbImage::from_pixel(240, 200, image::Rgb([1, 2, 3])).save(image)?;
        let changed = run(&cache, &config, Mode::Scan, &job)?;
        assert_ne!(changed[0].art, original);
        assert_eq!(fs::read(&path)?, before);
        fs::rename(root.join("Musique"), root.join("Hors ligne"))?;
        assert!(run(&cache, &config, Mode::Scan, &job).is_err());
        assert_eq!(cached(&cache, &config.key())?.len(), 1);
        fs::create_dir(root.join("Musique"))?;
        let cancel = Job::default();
        cancel.stop();
        assert!(run(&cache, &config, Mode::Scan, &cancel).is_err());
        assert_eq!(records(&db, &config.key())?.len(), 1);
        assert!(run(&cache, &config, Mode::Scan, &job)?.is_empty());
        assert_eq!(records(&db, "other")?.len(), 1);
        assert!(
            run(
                &cache,
                &Config {
                    kind: Kind::Plex,
                    ..config
                },
                Mode::Scan,
                &job
            )
            .is_err()
        );
        Ok(())
    }
}
