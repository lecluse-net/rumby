use super::*;
use crate::desktop::i18n::tr;
use std::collections::HashMap;
use std::io::Read;
use std::time::Instant;

fn mbid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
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

fn query(r: &Record) -> Option<String> {
    let (artist, title) = hints(r);
    if title.is_empty() || (artist.is_empty() && r.track.album.is_empty()) {
        return None;
    }
    let mut terms = Vec::new();
    for (field, s) in [
        ("recording", title),
        ("artist", artist),
        ("release", &r.track.album),
    ] {
        if !s.is_empty() {
            let value = s.replace('\\', "\\\\").replace('"', "\\\"");
            terms.push(format!(r#"{field}:"{value}""#));
        }
    }
    Some(terms.join(" AND "))
}

fn text<'a>(item: &'a Value, key: &str) -> &'a str {
    item[key].as_str().unwrap_or_default()
}

// Require an exact title and corroborating tags. Avoid silently choosing between artists.
fn apply(r: &mut Record, data: &Value) -> bool {
    let (artist, title) = hints(r);
    let artist = normalized(artist);
    let title = normalized(title);
    let album = normalized(&r.track.album);
    if title.is_empty() || (artist.is_empty() && album.is_empty()) {
        return false;
    }
    let mut candidates = Vec::new();
    for item in data["recordings"].as_array().into_iter().flatten() {
        if normalized(text(item, "title")) != title {
            continue;
        }
        if let Some(ms) = item["length"].as_f64()
            && r.track.duration > 0.
            && (ms / 1000. - r.track.duration).abs() > 4.
        {
            continue;
        }
        let credit = item["artist-credit"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| {
                let name = a["name"]
                    .as_str()
                    .unwrap_or_else(|| text(&a["artist"], "name"));
                format!("{name}{}", text(a, "joinphrase"))
            })
            .collect::<String>();
        if credit.is_empty() || (!artist.is_empty() && normalized(&credit) != artist) {
            continue;
        }
        for release in item["releases"].as_array().into_iter().flatten() {
            if !mbid(text(release, "id"))
                || (!album.is_empty() && normalized(text(release, "title")) != album)
            {
                continue;
            }
            if mbid(&r.release) && r.release != text(release, "id") {
                continue;
            }
            if mbid(&r.recording) && r.recording != text(item, "id") {
                continue;
            }
            candidates.push((item, release, credit.clone()));
        }
    }
    candidates.sort_by_key(|(_, release, _)| {
        (
            text(release, "status") != "Official",
            text(&release["release-group"], "primary-type") != "Album",
            text(release, "date").is_empty(),
            text(release, "date"),
        )
    });
    let Some((item, release, credit)) = candidates.first() else {
        return false;
    };
    if candidates
        .iter()
        .any(|(_, _, c)| normalized(c) != normalized(credit))
    {
        return false;
    }
    if r.title_from_file {
        r.track.title = text(item, "title").into();
        r.title_from_file = false;
    }
    if r.track.artist.is_empty() {
        r.track.artist = credit.clone();
    }
    if r.track.album.is_empty() {
        r.track.album = text(release, "title").into();
    }
    if r.genre.is_empty() {
        r.genre = text(&item["tags"][0], "name").into();
    }
    if r.year.is_none() {
        r.year = text(release, "date").get(..4).and_then(|v| v.parse().ok());
    }
    r.release = text(release, "id").into();
    r.recording = text(item, "id").into();
    true
}

fn search(query: &str, job: &Job, contact: &str) -> Result<Value> {
    // MusicBrainz limits all workers sharing an IP to one request per second.
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    while last.is_some_and(|at| at.elapsed() < Duration::from_millis(1100)) {
        job.check()?;
        std::thread::sleep(Duration::from_millis(60));
    }
    job.check()?;
    *last = Some(Instant::now());
    let mut url = url::Url::parse("https://musicbrainz.org/ws/2/recording/")?;
    url.query_pairs_mut()
        .append_pair("query", query)
        .append_pair("fmt", "json")
        .append_pair("limit", "10");
    let request = crate::source::Request {
        url: url.into(),
        header: Some(format!(
            "User-Agent: Rumby/{} ({contact})",
            env!("CARGO_PKG_VERSION")
        )),
    };
    let mut command = request.command();
    command.args(["--max-time", "15"]);
    let mut child = request.start(command)?;
    let mut bytes = Vec::new();
    child
        .0
        .stdout
        .take()
        .unwrap()
        .take(4 * 1024 * 1024)
        .read_to_end(&mut bytes)?;
    if !child.0.wait()?.success() {
        return Err(tr("MusicBrainz indisponible.").into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn download(id: &str) -> Result<Option<Vec<u8>>> {
    if !mbid(id) {
        return Ok(None);
    }
    let request = crate::source::Request {
        url: format!("https://coverartarchive.org/release/{id}/front-1200"),
        header: None,
    };
    let mut command = request.command();
    command.args([
        "--location",
        "--max-redirs",
        "4",
        "--proto-redir",
        "=https",
        "--max-time",
        "20",
        "--max-filesize",
        "12582912",
        "--write-out",
        "%{http_code}",
    ]);
    let mut child = request.start(command)?;
    let mut bytes = Vec::new();
    child
        .0
        .stdout
        .take()
        .unwrap()
        .take(12 * 1024 * 1024 + 4)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 12 * 1024 * 1024 + 3 {
        return Err(tr("Pochette trop volumineuse.").into());
    }
    let status = child.0.wait()?;
    if bytes.ends_with(b"404") {
        return Ok(None);
    }
    if !status.success() || !bytes.ends_with(b"200") {
        return Err(tr("Cover Art Archive indisponible.").into());
    }
    bytes.truncate(bytes.len() - 3);
    Ok(Some(bytes))
}

pub(super) fn enrich(
    cache: &Cache,
    db: &Connection,
    key: &str,
    job: &Job,
    contact: &str,
) -> Result<()> {
    if !contact.is_ascii()
        || contact.chars().any(|c| c.is_control() || c.is_whitespace())
        || !(contact.contains('@') || contact.starts_with("https://"))
    {
        return Err(tr("Indiquez un e-mail ou une URL de contact pour MusicBrainz.").into());
    }
    let rows = records(db, key)?;
    let mut p = Progress {
        stage: tr("Recherche en ligne").into(),
        total: rows.len(),
        ..Default::default()
    };
    let mut art = HashMap::new();
    let mut failures = 0;
    for mut r in rows {
        job.check()?;
        p.detail = r.track.title.clone();
        job.report(&p);
        let mut changed = false;
        if (r.track.album.is_empty()
            || r.track.artist.is_empty()
            || r.title_from_file
            || r.year.is_none()
            || r.genre.is_empty()
            || (r.art.is_none() && !mbid(&r.release)))
            && let Some(q) = query(&r)
        {
            match search(&q, job, contact) {
                Ok(data) => {
                    let before = serde_json::to_vec(&r)?;
                    changed = apply(&mut r, &data) && before != serde_json::to_vec(&r)?;
                    failures = 0;
                }
                Err(_) => {
                    p.errors += 1;
                    failures += 1;
                }
            }
        }
        job.check()?;
        if r.art.is_none() && mbid(&r.release) {
            if !art.contains_key(&r.release) {
                let id = match download(&r.release) {
                    Ok(Some(data)) => save_art(cache, &data).ok(),
                    Ok(None) => None,
                    Err(_) => {
                        p.errors += 1;
                        None
                    }
                };
                art.insert(r.release.clone(), id);
            }
            r.art = art[&r.release].clone();
            changed |= r.art.is_some();
        }
        if changed {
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
        p.done += 1;
        job.report(&p);
        if failures >= 3 {
            return Err(
                tr("MusicBrainz indisponible après trois essais. Réessayez plus tard.").into(),
            );
        }
    }
    p.stage = tr("Recherche terminée").into();
    p.detail.clear();
    job.report(&p);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_completes_matching_metadata() {
        let mut r = Record {
            track: Track::local("01 - Artiste - Été.flac".into()),
            title_from_file: true,
            codec: "flac".into(),
            year: Some(1999),
            genre: String::new(),
            release: String::new(),
            recording: String::new(),
            bits: 16,
            rate: 44100,
            kbps: 700,
            disc: 0,
            number: 1,
            art: Some("existing".into()),
        };
        r.track.title = "02 - 2Pac - Changes".into();
        assert_eq!(hints(&r), ("2Pac", "Changes"));
        r.track.title = "2Pac - Changes".into();
        assert_eq!(hints(&r), ("2Pac", "Changes"));
        r.track.title = "01 - Artiste - Été".into();
        r.track.duration = 125.;
        let q = query(&r).unwrap();
        assert!(q.contains("Artiste") && q.contains("Été") && !q.contains("flac"));
        let mut data = serde_json::json!({"recordings":[{"title":"Été","id":"11111111-2222-3333-4444-555555555555","length":125000,
            "artist-credit":[{"name":"Autre"}],"tags":[{"name":"pop"}],
            "releases":[{"id":"aaaa1111-2222-3333-4444-555555555555","title":"Album","date":"2002-01-01","status":"Official"}]}]});
        assert!(!apply(&mut r, &data));
        data["recordings"][0]["artist-credit"][0]["name"] = "Artiste".into();
        assert!(apply(&mut r, &data));
        assert_eq!(r.track.artist, "Artiste");
        assert_eq!(r.track.title, "Été");
        assert_eq!(r.track.album, "Album");
        assert_eq!(r.genre, "pop");
        assert_eq!(r.year, Some(1999));
        assert_eq!(r.art.as_deref(), Some("existing"));
        assert!(mbid(&r.release));
        data["recordings"][0]["length"] = 156000.into();
        assert!(!apply(&mut r, &data));
    }
}
