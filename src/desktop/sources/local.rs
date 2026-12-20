//! Persistent index for local folders. Network providers never enter this module.
use crate::desktop::i18n::tr;
mod online;

use super::super::CoverKey;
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

#[derive(Default, Clone)]
pub(super) struct Progress {
    pub stage: String,
    pub done: usize,
    pub total: usize,
    pub changed: usize,
    pub errors: usize,
    pub detail: String,
}

#[derive(Default, Clone)]
pub(in crate::desktop) struct Job {
    pub(super) progress: Arc<Mutex<Progress>>,
    pub(super) cancel: Arc<AtomicBool>,
}

impl Job {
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
    stamp: String,
}

fn discover(root: &Path, job: &Job) -> Result<Vec<File>> {
    let mut dirs = vec![root.to_owned()];
    let mut files = Vec::new();
    while let Some(dir) = dirs.pop() {
        job.check()?;
        let mut audio = Vec::new();
        let mut pictures = Vec::new();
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
                "mp3" | "flac" | "wav" | "aif" | "aiff" | "m4a" | "aac" | "opus" | "ogg"
                | "oga" | "wma" | "alac" | "ape" | "wv" | "dsf" | "dff" | "m4b" | "mpc" => {
                    audio.push(path)
                }
                "jpg" | "jpeg" | "png" => pictures.push(path),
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
            let mut stamp = timestamp(&path)?;
            if let Some(pic) = &picture {
                stamp.push_str(&format!("|{}:{}", pic.display(), timestamp(pic)?));
            }
            files.push(File {
                path,
                picture,
                stamp,
            });
        }
        job.progress.lock().unwrap().total = files.len();
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn probe(path: &Path) -> Result<(Record, bool)> {
    let output=platform::command("ffprobe").env_remove("EMBY_TOKEN").args([
        "-v","error","-protocol_whitelist","file","-show_entries",
        "stream=codec_type,codec_name,bits_per_sample,bits_per_raw_sample,sample_rate,bit_rate,duration:stream_disposition=attached_pic:stream_tags=title,artist,album,album_artist,date,genre,track,disc,musicbrainz_albumid,musicbrainz_trackid:format=duration,bit_rate:format_tags=title,artist,album,album_artist,date,genre,track,disc,musicbrainz_albumid,musicbrainz_trackid",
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
    Ok((r, attached))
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
        let previous: Option<String> = db
            .query_row(
                "SELECT stamp FROM tracks WHERE source=?1 AND id=?2",
                params![key, path],
                |r| r.get(0),
            )
            .optional()?;
        if previous.as_deref() != Some(&file.stamp) {
            let (mut r, attached) = match probe(&file.path) {
                Ok(result) => result,
                Err(err) if err.downcast_ref::<std::io::Error>().is_some() => return Err(err),
                Err(_) => {
                    progress.errors += 1;
                    progress.done += 1;
                    continue;
                }
            };
            r.track.source_id = Some(key.to_owned());
            if attached {
                r.art = super::super::library::cover_png(&r.track, None, 1600)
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
            progress.changed += 1;
        }
        progress.done += 1;
    }
    job.check()?;
    let tx = db.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM tracks WHERE source=?1 AND id NOT IN (SELECT path FROM seen)",
        [key],
    )?;
    tx.commit()?;
    progress.stage = tr("Scan terminé").into();
    progress.detail.clear();
    job.report(&progress);
    Ok(())
}

pub(super) enum Mode {
    Load,
    Scan,
    Online(String),
}

pub(super) fn run(cache: &Cache, config: &Config, mode: Mode, job: &Job) -> Result<Vec<Entry>> {
    if !config.enabled || config.kind != Kind::Folder {
        return Err(tr("Un dossier local est requis.").into());
    }
    config.validate()?;
    let db = cache.index()?;
    let key = config.key();
    let known = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM tracks WHERE source=?1)",
        [&key],
        |r| r.get::<_, bool>(0),
    )?;
    match mode {
        Mode::Load if known => {}
        Mode::Online(contact) => online::enrich(cache, &db, &key, job, &contact)?,
        _ => scan(cache, &db, &key, Path::new(&config.address), job)?,
    }
    Ok(records(&db, &key)?.into_iter().map(Record::entry).collect())
}

#[cfg(test)]
mod tests {
    use super::super::{Collection, Sources, store_rows, stored_track};
    use super::*;
    use crate::desktop::catalog::Catalog;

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
        let mut off = config.clone();
        off.enabled = false;
        assert!(run(&cache, &off, Mode::Scan, &Job::default()).is_err());
        assert_eq!(off.key(), config.key());
        assert_eq!(run(&cache, &config, Mode::Load, &Job::default())?.len(), 1);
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
                rows: run(&cache, &config, Mode::Load, &Job::default())?,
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
        let original = rows[0].art.clone();
        image::RgbImage::from_pixel(240, 200, image::Rgb([1, 2, 3])).save(image)?;
        let changed = run(&cache, &config, Mode::Scan, &job)?;
        assert_ne!(changed[0].art, original);
        assert_eq!(fs::read(&path)?, before);
        fs::rename(root.join("Musique"), root.join("Hors ligne"))?;
        assert!(run(&cache, &config, Mode::Scan, &job).is_err());
        assert_eq!(run(&cache, &config, Mode::Load, &job)?.len(), 1);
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
