use super::super::library::{CoverKey, Item};
use super::{Entry, Track, TrackSource};
use crate::desktop::i18n::tr;
use crate::{
    Result,
    source::{Request, valid_item_id},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;
use url::Url;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Kind {
    #[default]
    Jellyfin,
    Emby,
    Plex,
    OpenSubsonic,
    Folder,
}
impl Kind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Jellyfin => "Jellyfin",
            Self::Emby => "Emby",
            Self::Plex => "Plex",
            Self::OpenSubsonic => "Navidrome / OpenSubsonic",
            Self::Folder => tr("Dossier local"),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub(super) enabled: bool,
    pub(super) kind: Kind,
    pub(in crate::desktop) name: String,
    pub(super) address: String,
    pub(super) user: String,
    pub(super) token: String,
    #[serde(skip_serializing_if = "super::local::Automation::is_default")]
    pub(super) automation: super::local::Automation,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            kind: Kind::default(),
            name: String::new(),
            address: String::new(),
            user: String::new(),
            token: String::new(),
            automation: Default::default(),
        }
    }
}
impl Config {
    pub(super) fn indexed(&self) -> bool {
        self.enabled
    }

    pub(in crate::desktop) fn server(&self) -> Option<super::super::Server> {
        (self.kind == Kind::Emby)
            .then(|| {
                super::super::Server::from_settings(&self.address, &self.token, &self.user).ok()
            })
            .flatten()
    }

    pub(in crate::desktop) fn key(&self) -> String {
        // Never reuse a server's track identifiers on another server.
        let mut hash = Sha256::new();
        hash.update(format!("{:?}\0{}\0{}", self.kind, self.address, self.user));
        format!("{:x}", hash.finalize())
    }

    pub(super) fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(tr("Choisir un nom de source.").into());
        }
        if self.kind == Kind::Folder {
            if !Path::new(&self.address).is_absolute() {
                return Err(tr("Indiquer le chemin absolu du dossier.").into());
            }
            return Ok(());
        }
        if self.kind == Kind::Emby {
            super::super::Server::from_settings(&self.address, &self.token, &self.user)?;
            return Ok(());
        }
        let url = Url::parse(&self.address).map_err(|_| tr("Adresse de source invalide."))?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
        {
            return Err(tr("Indiquer une adresse HTTP(S) directe sans identifiants.").into());
        }
        if self.token.is_empty() || self.token.chars().any(char::is_control) {
            return Err(tr("Clé ou jeton manquant ou invalide.").into());
        }
        if self.kind == Kind::Jellyfin && !self.user.is_empty() && !valid_item_id(&self.user) {
            return Err(tr("Indiquer l’identifiant du compte, sans espaces.").into());
        }
        if self.kind == Kind::Jellyfin && self.token.contains(['"', '\\']) {
            return Err(tr("Jeton Jellyfin invalide.").into());
        }
        Ok(())
    }

    fn request(&self, path: &str) -> Result<Request> {
        self.validate()?;
        let mut url = Url::parse(&format!("{}{path}", self.address.trim_end_matches('/')))?;
        let header = match self.kind {
            Kind::Jellyfin => Some(format!(
                r#"Authorization: MediaBrowser Client="Rumby", Device="Desktop", DeviceId="rumby-{}", Version="{}", Token="{}""#,
                &self.key()[..16],
                env!("CARGO_PKG_VERSION"),
                self.token
            )),
            Kind::Emby => Some(format!("X-Emby-Token: {}", self.token)),
            Kind::Plex => Some(format!("X-Plex-Token: {}", self.token)),
            Kind::OpenSubsonic => {
                let mut params = url.query_pairs_mut();
                params
                    .append_pair("v", "1.16.1")
                    .append_pair("c", "Rumby")
                    .append_pair("f", "json");
                if self.user.is_empty() {
                    params.append_pair("apiKey", &self.token);
                } else {
                    params
                        .append_pair("u", &self.user)
                        .append_pair("p", &self.token);
                }
                None
            }
            _ => return Err(tr("Source sans API.").into()),
        };
        Ok(Request {
            url: url.into(),
            header,
        })
    }

    pub(super) fn cover_bytes(&self, id: &str) -> Option<Vec<u8>> {
        use std::io::Read;
        let path = match self.kind {
            Kind::Jellyfin | Kind::Emby if valid_item_id(id) => {
                format!("/Items/{id}/Images/Primary?MaxWidth=1200&MaxHeight=1200&Format=Jpg")
            }
            Kind::Plex
                if id.starts_with("/library/metadata/")
                    && id.contains("/thumb")
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"/_-".contains(&c)) =>
            {
                id.to_owned()
            }
            Kind::OpenSubsonic => {
                let query = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("id", id)
                    .finish();
                format!("/rest/getCoverArt.view?size=1200&{query}")
            }
            _ => return None,
        };
        let request = self.request(&path).ok()?;
        let mut cmd = request.command();
        cmd.args(["--max-time", "10"]);
        let mut child = request.start(cmd).ok()?;
        let mut bytes = vec![];
        const LIMIT: u64 = 8 * 1024 * 1024;
        child
            .0
            .stdout
            .take()?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        (bytes.len() <= LIMIT as usize && child.0.wait().ok()?.success()).then_some(bytes)
    }

    pub(super) fn stream(&self, id: &str) -> Result<Request> {
        if !self.indexed() {
            return Err(tr("Source indisponible.").into());
        }
        match self.kind {
            Kind::Jellyfin | Kind::Emby if valid_item_id(id) => {
                self.request(&format!("/Audio/{id}/stream?Static=true"))
            }
            Kind::Plex
                if id.starts_with("/library/parts/")
                    && !id.contains(['?', '#', '\\'])
                    && !id.contains("..") =>
            {
                self.request(id)
            }
            Kind::OpenSubsonic if !id.is_empty() => {
                let query = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("id", id)
                    .finish();
                self.request(&format!("/rest/stream.view?format=raw&{query}"))
            }
            _ => Err(tr("Piste indisponible sur cette source.").into()),
        }
    }

    pub(super) fn catalog(&self) -> Result<Vec<Entry>> {
        if !self.indexed() {
            return Err(tr("Source indisponible.").into());
        }
        self.validate()?;
        let key = self.key();
        let mut rows = Vec::new();
        match self.kind {
            Kind::Folder => return Err(tr("Les dossiers utilisent l’index local.").into()),
            Kind::Plex => {
                let sections = self.request("/library/sections")?.json()?;
                let list = sections["MediaContainer"]["Directory"]
                    .as_array()
                    .ok_or(tr("Bibliothèques Plex absentes."))?;
                for section in list.iter().filter(|s| s["type"] == "artist") {
                    let id = section["key"]
                        .as_str()
                        .filter(|id| valid_item_id(id))
                        .ok_or(tr("Section Plex invalide."))?;
                    self.pages(&key, id, &mut rows)?;
                }
            }
            _ => self.pages(&key, "", &mut rows)?,
        }
        Ok(rows)
    }

    fn pages(&self, key: &str, section: &str, rows: &mut Vec<Entry>) -> Result<()> {
        let mut offset = 0;
        let mut first_ids = std::collections::HashSet::new();
        loop {
            let path = match self.kind {
                Kind::Jellyfin | Kind::Emby => {
                    let user = if self.user.is_empty() {
                        String::new()
                    } else {
                        format!("&UserId={}", self.user)
                    };
                    format!(
                        "/Items?Recursive=true&IncludeItemTypes=Audio&Fields=MediaStreams,MediaSources,Genres&SortBy=SortName&SortOrder=Ascending&StartIndex={offset}&Limit=500{user}"
                    )
                }
                Kind::Plex => format!(
                    "/library/sections/{section}/all?type=10&X-Plex-Container-Start={offset}&X-Plex-Container-Size=500"
                ),
                Kind::OpenSubsonic => format!(
                    "/rest/search3.view?query=&artistCount=0&albumCount=0&songCount=500&songOffset={offset}"
                ),
                _ => unreachable!(),
            };
            let data = self.request(&path)?.json()?;
            let (items, total) = match self.kind {
                Kind::Plex => (
                    &data["MediaContainer"]["Metadata"],
                    data["MediaContainer"]["totalSize"].as_u64(),
                ),
                Kind::OpenSubsonic => {
                    let response = &data["subsonic-response"];
                    if response["status"] != "ok" {
                        return Err(tr("OpenSubsonic a refusé la recherche. Vérifier les identifiants et la prise en charge de search3.").into());
                    }
                    (&response["searchResult3"]["song"], None)
                }
                _ => (&data["Items"], data["TotalRecordCount"].as_u64()),
            };
            if items.is_null() && matches!(self.kind, Kind::Plex | Kind::OpenSubsonic) {
                break;
            }
            let items = items.as_array().ok_or(tr("Catalogue invalide."))?;
            if items.is_empty() {
                break;
            }
            let start = rows.len();
            for item in items {
                rows.push(self.parse(key, item)?);
            }
            if let TrackSource::Remote(_, id) = &rows[start].track.source
                && !first_ids.insert(id.clone())
            {
                return Err(tr("Le serveur renvoie plusieurs fois la même page.").into());
            }
            offset += items.len() as u64;
            if total.is_some_and(|count| offset >= count) {
                break;
            }
        }
        Ok(())
    }

    fn parse(&self, key: &str, value: &Value) -> Result<Entry> {
        if matches!(self.kind, Kind::Jellyfin | Kind::Emby) {
            let item: Item = serde_json::from_value(value.clone())?;
            if !valid_item_id(&item.id) {
                return Err(tr("Identifiant audio invalide.").into());
            }
            let mut row = Entry::item(&item);
            row.track.source = TrackSource::Remote(key.into(), item.id);
            row.provider_art = row.track.cover.take();
            row.track.artist_id = None;
            row.track.album_id = None;
            return Ok(row);
        }
        let plex = self.kind == Kind::Plex;
        let media = if plex { &value["Media"][0] } else { value };
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let id = if plex {
            text(&media["Part"][0]["key"])
        } else {
            text(&value["id"])
        };
        self.stream(&id)?;
        let duration =
            value["duration"].as_f64().unwrap_or_default() / if plex { 1000.0 } else { 1.0 };
        let track = Track {
            source: TrackSource::Remote(key.into(), id),
            title: text(&value["title"]),
            artist: text(&value[if plex { "grandparentTitle" } else { "artist" }]),
            album: text(&value[if plex { "parentTitle" } else { "album" }]),
            duration,
            ..Track::local(Default::default())
        };
        let codec = text(&media[if plex { "audioCodec" } else { "suffix" }]);
        let mut entry = Entry::new(
            track,
            &codec,
            media["bitDepth"].as_u64().unwrap_or_default(),
            media["samplingRate"].as_u64().unwrap_or_default(),
            media[if plex { "bitrate" } else { "bitRate" }]
                .as_u64()
                .unwrap_or_default(),
        );
        entry.genre = if plex {
            value["Genre"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|g| g["tag"].as_str())
                .collect::<Vec<_>>()
                .join("/")
        } else {
            text(&value["genre"])
        };
        entry.year = value["year"].as_u64().and_then(|v| v.try_into().ok());
        let image = if plex {
            value["parentThumb"]
                .as_str()
                .or_else(|| value["thumb"].as_str())
        } else {
            value["coverArt"].as_str()
        };
        entry.provider_art = image
            .filter(|id| !id.is_empty())
            .map(|id| CoverKey::new(id, ""));
        entry.number = (
            value[if plex { "parentIndex" } else { "discNumber" }]
                .as_u64()
                .unwrap_or_default(),
            value[if plex { "index" } else { "track" }]
                .as_u64()
                .unwrap_or_default(),
        );
        Ok(entry)
    }
}
