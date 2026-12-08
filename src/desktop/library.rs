use std::io::{self, Read};
use std::path::{Path, PathBuf};

use eframe::egui::ColorImage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::Result;
use crate::source::{Emby, EmbyHttpError, Source, valid_item_id};

use super::catalog::{Cache, cover_bytes};
use super::filters::QualityFilter;

pub const PAGE_SIZE: usize = 100;

#[derive(Clone)]
pub struct Server {
    pub emby: Emby,
    pub user: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub collection_type: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct Item {
    pub id: String,
    pub name: String,
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub album_artist: Option<String>,
    pub artists: Option<Vec<String>>,
    pub index_number: Option<u32>,
    pub parent_index_number: Option<u32>,
    pub playlist_item_id: Option<String>,
    pub run_time_ticks: Option<u64>,
    pub media_type: Option<String>,
    pub artist_items: Option<Vec<ArtistItem>>,
    pub album_artists: Option<Vec<ArtistItem>>,
    pub image_tags: Option<ImageTags>,
    pub primary_image_tag: Option<String>,
    pub album_primary_image_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_cover: Option<CoverKey>,
    pub overview: Option<String>,
    pub production_year: Option<u32>,
    pub premiere_date: Option<String>,
    pub genres: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) audio_codec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) bitrate: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) size: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) media_streams: Option<Vec<MediaStream>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_manage_access: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_edit_items: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_delete: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct ArtistItem {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct ImageTags {
    pub primary: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub(super) struct MediaStream {
    #[serde(rename = "Type")]
    kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    codec: Option<String>,
    #[serde(
        rename = "BitRate",
        alias = "Bitrate",
        skip_serializing_if = "Option::is_none"
    )]
    bitrate: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bit_depth: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sample_rate: Option<i32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct CoverKey {
    pub id: String,
    pub tag: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

impl CoverKey {
    pub fn new(id: impl Into<String>, tag: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            tag: tag.into(),
            revision: None,
        }
    }

    pub fn cache_tag(&self) -> std::borrow::Cow<'_, str> {
        self.revision.as_ref().map_or_else(
            || std::borrow::Cow::Borrowed(self.tag.as_str()),
            |revision| std::borrow::Cow::Owned(format!("{}#{revision}", self.tag)),
        )
    }
}

impl Item {
    pub fn year(&self) -> Option<u32> {
        self.production_year.filter(|&year| year > 0).or_else(|| {
            self.premiere_date
                .as_deref()?
                .split('-')
                .next()?
                .parse::<u32>()
                .ok()
                .filter(|&year| year > 0)
        })
    }

    pub fn is_audio(&self) -> bool {
        self.media_type
            .as_deref()
            .is_none_or(|media| media.eq_ignore_ascii_case("Audio"))
    }

    fn audio_stream(&self) -> Option<&MediaStream> {
        self.media_streams.iter().flatten().find(|stream| {
            stream
                .kind
                .as_deref()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("Audio"))
        })
    }

    pub fn audio_codec(&self) -> Option<&str> {
        self.audio_stream()
            .and_then(|stream| stream.codec.as_deref())
            .filter(|codec| !codec.trim().is_empty())
            .or(self.audio_codec.as_deref())
    }

    pub fn audio_bitrate(&self) -> Option<u64> {
        self.audio_stream()
            .and_then(|stream| stream.bitrate)
            .filter(|&value| value > 0)
            .or_else(|| self.bitrate.filter(|&value| value > 0))
            .map(|value| value as u64)
            .or_else(|| {
                let size = self.size.filter(|&size| size > 0)? as u128;
                let ticks = self.run_time_ticks.filter(|&ticks| ticks > 0)?;
                u64::try_from(size * 8 * 10_000_000 / u128::from(ticks))
                    .ok()
                    .filter(|&value| value > 0)
            })
    }

    pub fn audio_resolution(&self) -> (Option<u32>, Option<u32>) {
        let Some(stream) = self.audio_stream() else {
            return (None, None);
        };
        let positive =
            |value: Option<i32>| value.filter(|&value| value > 0).map(|value| value as u32);
        (positive(stream.bit_depth), positive(stream.sample_rate))
    }

    pub fn is_managed_playlist(&self) -> bool {
        if !self.is_audio() {
            return false;
        }
        if self.can_manage_access == Some(true) {
            return true;
        }
        let Some(path) = self.path.as_deref().filter(|path| !path.is_empty()) else {
            return false;
        };
        if path
            .rsplit(['/', '\\'])
            .skip(1)
            .any(|part| part.eq_ignore_ascii_case("userplaylists"))
        {
            return true;
        }
        let extension = Path::new(path)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        matches!(extension.as_str(), "" | "xml")
    }

    pub fn is_editable_playlist(&self) -> bool {
        self.is_managed_playlist() && self.can_edit_items != Some(false)
    }

    pub fn primary_cover(&self) -> Option<CoverKey> {
        let tag = self
            .image_tags
            .as_ref()
            .and_then(|tags| tags.primary.as_ref())
            .or(self.primary_image_tag.as_ref())
            .filter(|tag| !tag.is_empty())?;
        Some(CoverKey::new(self.id.clone(), tag.clone()))
    }

    pub fn cover(&self) -> Option<CoverKey> {
        if let Some(key) = &self.cached_cover {
            return Some(key.clone());
        }
        match (&self.album_id, &self.album_primary_image_tag) {
            (Some(id), Some(tag)) if !tag.is_empty() => {
                Some(CoverKey::new(id.clone(), tag.clone()))
            }
            _ => self.primary_cover(),
        }
    }

    pub fn artist(&self) -> String {
        self.artists
            .as_ref()
            .filter(|artists| !artists.is_empty())
            .map(|artists| artists.join(", "))
            .or_else(|| self.album_artist.clone())
            .unwrap_or_default()
    }
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
pub enum TrackSource {
    Emby(String),
    File(#[serde(with = "native_path")] PathBuf),
}

#[cfg(unix)]
mod native_path {
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(path.as_os_str().as_bytes())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        let bytes = Vec::<u8>::deserialize(deserializer)?;
        Ok(PathBuf::from(OsString::from_vec(bytes)))
    }
}

#[cfg(windows)]
mod native_path {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::{
        ffi::OsString,
        os::windows::ffi::{OsStrExt, OsStringExt},
        path::{Path, PathBuf},
    };

    pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        path.as_os_str()
            .encode_wide()
            .collect::<Vec<_>>()
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        let wide = Vec::<u16>::deserialize(deserializer)?;
        Ok(OsString::from_wide(&wide).into())
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Track {
    pub source: TrackSource,
    pub playlist_item_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub artist_id: Option<String>,
    pub album: String,
    pub album_id: Option<String>,
    pub cover: Option<CoverKey>,
    pub duration: f64,
}

impl From<&Item> for Track {
    fn from(item: &Item) -> Self {
        Self {
            source: TrackSource::Emby(item.id.clone()),
            playlist_item_id: item.playlist_item_id.clone(),
            title: item.name.clone(),
            artist: item.artist(),
            artist_id: item
                .artist_items
                .as_ref()
                .or(item.album_artists.as_ref())
                .and_then(|artists| artists.first())
                .map(|artist| artist.id.clone()),
            album: item.album.clone().unwrap_or_default(),
            album_id: item.album_id.clone(),
            cover: item.cover(),
            duration: item.run_time_ticks.unwrap_or_default() as f64 / 10_000_000.0,
        }
    }
}

impl Track {
    pub fn position_in(&self, items: &[Item]) -> Option<usize> {
        let TrackSource::Emby(id) = &self.source else {
            return None;
        };
        if let Some(entry_id) = &self.playlist_item_id
            && let Some(index) = items
                .iter()
                .position(|item| item.id == *id && item.playlist_item_id.as_ref() == Some(entry_id))
        {
            return Some(index);
        }
        items.iter().position(|item| item.id == *id)
    }

    pub fn local(path: PathBuf) -> Self {
        Self {
            title: path
                .file_stem()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            source: TrackSource::File(path),
            playlist_item_id: None,
            artist: String::new(),
            artist_id: None,
            album: String::new(),
            album_id: None,
            cover: None,
            duration: 0.0,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Query {
    Artists,
    Albums(Option<String>),
    Tracks {
        artist: Option<String>,
        album: Option<String>,
        search: String,
        genre: Option<String>,
        year: Option<u32>,
        quality: Option<QualityFilter>,
    },
    Playlists,
    Playlist(String),
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Page<T = Item> {
    pub items: Vec<T>,
    pub total_record_count: Option<usize>,
}

impl Server {
    pub fn account_key(&self) -> String {
        let mut digest = Sha256::new();
        for value in [&self.emby.base, &self.user, &self.emby.token] {
            digest.update(value.len().to_be_bytes());
            digest.update(value.as_bytes());
        }
        format!("{:x}", digest.finalize())
    }

    pub fn from_settings(address: &str, token: &str, user: &str) -> Result<Self> {
        let url = url::Url::parse(address.trim())
            .map_err(|_| "Saisis l’adresse complète du serveur Emby, avec http:// ou https://.")?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("Saisis une adresse Emby HTTP(S) sans identifiants dans l’URL.".into());
        }
        let mut path = url.path().trim_end_matches('/');
        if let Some((prefix, _)) = path.rsplit_once("/web/") {
            path = prefix;
        } else if let Some(prefix) = path.strip_suffix("/web") {
            path = prefix;
        }
        let base = format!("{}{path}", &url[..url::Position::BeforePath]);
        Ok(Self {
            emby: Emby::new(base, token.trim().to_string())?,
            user: user.trim().to_string(),
        })
    }

    pub fn connect(self) -> Result<Self> {
        if self.emby.base.ends_with("/emby") {
            return self.connect_at_base().map_err(describe_probe_error);
        }

        let mut standard = self.clone();
        standard.emby.base.push_str("/emby");
        match standard.connect_at_base() {
            Ok(server) => Ok(server),
            Err(err)
                if err
                    .downcast_ref::<EmbyHttpError>()
                    .is_some_and(|err| matches!(err.0, 300..=399 | 404))
                    || err.is::<serde_json::Error>() =>
            {
                self.connect_at_base().map_err(describe_probe_error)
            }
            Err(err) => Err(err),
        }
    }

    fn connect_at_base(mut self) -> Result<Self> {
        if !self.user.is_empty() && !is_user_id(&self.user) {
            self.user = self.resolve_user_id()?;
        }
        self.probe()?;
        Ok(self)
    }

    fn resolve_user_id(&self) -> Result<String> {
        let accounts: Vec<Account> = match self.emby.get("/Users", 1024 * 1024) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(err)
                if err
                    .downcast_ref::<EmbyHttpError>()
                    .is_some_and(|err| matches!(err.0, 401 | 403)) =>
            {
                let bytes = self.emby.get("/Users/Me", 1024 * 1024).map_err(|err| {
                    if err.downcast_ref::<EmbyHttpError>().is_some_and(|err| matches!(err.0, 401 | 403 | 404 | 500)) {
                        return "Ce jeton ne permet pas de retrouver le nom du compte. Saisis son identifiant Emby ou laisse ce champ vide.".into();
                    }
                    err
                })?;
                vec![serde_json::from_slice(&bytes)?]
            }
            Err(err) => return Err(err),
        };
        let name = self.user.to_lowercase();
        let account = accounts
            .into_iter()
            .find(|account| account.name.to_lowercase() == name);
        match account {
            Some(account) if is_user_id(&account.id) => Ok(account.id),
            Some(_) => Err("Emby a renvoyé un identifiant de compte invalide.".into()),
            None => Err("Compte introuvable dans Emby. Vérifie son nom, saisis son identifiant ou laisse ce champ vide.".into()),
        }
    }

    fn probe(&self) -> Result<()> {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([
                ("IncludeItemTypes", "Audio"),
                ("Recursive", "true"),
                ("Limit", "1"),
                ("EnableImages", "false"),
                ("EnableUserData", "false"),
            ])
            .extend_pairs((!self.user.is_empty()).then_some(("UserId", self.user.as_str())))
            .finish();
        let bytes = self.emby.get(&format!("/Items?{query}"), 1024 * 1024)?;
        let _: Page = serde_json::from_slice(&bytes)?;
        Ok(())
    }

    pub fn folders(&self, parent: Option<&str>) -> Result<Vec<Folder>> {
        let mut params = vec![
            ("Recursive", "false"),
            ("IsFolder", "true"),
            ("SortBy", "SortName"),
            ("EnableImages", "false"),
            ("EnableUserData", "false"),
            ("ExcludeItemTypes", "Playlist"),
            ("Limit", "100"),
        ];
        if !self.user.is_empty() {
            params.push(("UserId", &self.user));
        }
        if let Some(id) = parent {
            if !valid_item_id(id) {
                return Err("Identifiant de dossier Emby invalide.".into());
            }
            params.push(("ParentId", id));
        }
        let mut folders = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut start = 0;
        loop {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(params.iter().copied())
                .append_pair("StartIndex", &start.to_string())
                .finish();
            let response = self.emby.get(&format!("/Items?{query}"), 4 * 1024 * 1024)?;
            let page: Page<Folder> = serde_json::from_slice(&response)?;
            let count = page.items.len();
            for folder in page.items {
                if !seen.insert(folder.id.clone()) {
                    return Err(
                        "Les dossiers Emby ont changé pendant le chargement. Réessaie.".into(),
                    );
                }
                if folder.collection_type.as_deref() != Some("playlists") {
                    folders.push(folder);
                }
            }
            start += count;
            if page.total_record_count.is_some_and(|total| start >= total)
                || (page.total_record_count.is_none() && count < PAGE_SIZE)
            {
                break;
            }
            if count == 0 {
                return Err("Emby a renvoyé une liste de dossiers incomplète.".into());
            }
        }
        Ok(folders)
    }

    pub fn page(&self, query: Query, start: usize) -> Result<Page> {
        self.page_with_limit(query, start, PAGE_SIZE, false)
    }

    pub fn page_with_limit(
        &self,
        query: Query,
        start: usize,
        limit: usize,
        catalog: bool,
    ) -> Result<Page> {
        self.page_in_folder(query, start, limit, catalog, None)
    }

    pub fn page_in_folder(
        &self,
        query: Query,
        start: usize,
        limit: usize,
        catalog: bool,
        parent: Option<&str>,
    ) -> Result<Page> {
        let mut params = vec![
            ("StartIndex", start.to_string()),
            ("Limit", limit.to_string()),
            ("Recursive", "true".to_string()),
            ("SortBy", "SortName".to_string()),
            ("EnableUserData", "false".to_string()),
        ];
        if !self.user.is_empty() {
            params.push(("UserId", self.user.clone()));
        }
        if let Some(id) = parent {
            if !valid_item_id(id) {
                return Err("Identifiant de dossier Emby invalide.".into());
            }
            params.push(("ParentId", id.to_owned()));
        }
        if catalog {
            params.extend([
                ("EnableImages", "true".to_string()),
                ("EnableImageTypes", "Primary".to_string()),
                ("ImageTypeLimit", "1".to_string()),
            ]);
        }
        if catalog && matches!(query, Query::Artists | Query::Albums(_)) {
            params.push((
                "Fields",
                "Overview,Genres,ProductionYear,PremiereDate".into(),
            ));
        }
        let endpoint = match query {
            Query::Artists => {
                params.push(("IncludeItemTypes", "Audio".to_string()));
                "/Artists".to_string()
            }
            Query::Albums(artist) => {
                params.push(("IncludeItemTypes", "MusicAlbum".to_string()));
                if let Some(artist) = artist {
                    params.push(("AlbumArtistIds", artist));
                }
                "/Items".to_string()
            }
            Query::Tracks {
                artist,
                album,
                search,
                genre,
                year,
                ..
            } => {
                params.push(("IncludeItemTypes", "Audio".to_string()));
                if let Some(album) = album {
                    params[3].1 = "ParentIndexNumber,IndexNumber,SortName".to_string();
                    params.push(("ParentId", album));
                } else if let Some(artist) = artist {
                    params.push(("AlbumArtistIds", artist));
                }
                if !search.is_empty() {
                    params.push(("SearchTerm", search));
                }
                if let Some(genre) = genre {
                    params.push(("Genres", genre));
                }
                if let Some(year) = year {
                    params.push(("Years", year.to_string()));
                }
                let audio_fields = "Container,AudioCodec,Bitrate,MediaStreams,Size";
                let fields = if catalog {
                    format!("Genres,ArtistItems,ProductionYear,PremiereDate,{audio_fields}")
                } else {
                    audio_fields.into()
                };
                params.push(("Fields", fields));

                "/Items".to_string()
            }
            Query::Playlists => {
                params.extend([
                    ("IncludeItemTypes", "Playlist".to_string()),
                    (
                        "Fields",
                        "Path,CanManageAccess,CanEditItems,CanDelete".to_string(),
                    ),
                ]);
                "/Items".to_string()
            }
            Query::Playlist(id) => {
                if !valid_item_id(&id) {
                    return Err("Identifiant de playlist invalide.".into());
                }
                params.retain(|(name, _)| *name != "SortBy");
                params.push((
                    "Fields",
                    "Genres,ArtistItems,ProductionYear,PremiereDate".into(),
                ));
                format!("/Playlists/{id}/Items")
            }
        };
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(params)
            .finish();
        let bytes = self
            .emby
            .get(&format!("{endpoint}?{query}"), 4 * 1024 * 1024)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn details(&self, id: &str) -> Result<serde_json::Value> {
        if !valid_item_id(id) {
            return Err("Identifiant Emby invalide.".into());
        }
        if !self.user.is_empty() {
            let bytes = self
                .emby
                .get(&format!("/Users/{}/Items/{id}", self.user), 2 * 1024 * 1024)?;
            return Ok(serde_json::from_slice(&bytes)?);
        }
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([
                ("Ids", id),
                (
                    "Fields",
                    "Overview,Genres,Tags,People,ProviderIds,DateCreated,SortName,Path,CanManageAccess,CanEditItems,CanDelete",
                ),
            ])
            .finish();
        let bytes = self.emby.get(&format!("/Items?{query}"), 2 * 1024 * 1024)?;
        let mut response: serde_json::Value = serde_json::from_slice(&bytes)?;
        response
            .get_mut("Items")
            .and_then(serde_json::Value::as_array_mut)
            .and_then(Vec::pop)
            .ok_or_else(|| "Fiche indisponible dans Emby.".into())
    }

    pub fn playlist_item(&self, id: &str) -> Result<Item> {
        Ok(serde_json::from_value(self.playlist_metadata(id)?)?)
    }

    fn playlist_metadata(&self, id: &str) -> Result<serde_json::Value> {
        let detail = self.details(id)?;
        if detail["Type"].as_str() != Some("Playlist") || detail["Id"].as_str() != Some(id) {
            return Err("Cet identifiant ne désigne pas une playlist Emby.".into());
        }
        Ok(detail)
    }

    pub fn rename_playlist(&self, id: &str, name: &str) -> Result<()> {
        let mut detail = self.playlist_metadata(id)?;
        let playlist: Item = serde_json::from_value(detail.clone())?;
        if !playlist.is_editable_playlist() {
            return Err("Cette playlist n’est pas modifiable.".into());
        }
        detail["Name"] = name.into();
        let query = self.user_query();
        self.emby
            .post_json(&format!("/Items/{id}?{query}"), &detail, 1024 * 1024)?;
        Ok(())
    }

    pub fn delete_playlist(&self, id: &str) -> Result<()> {
        let playlist = self.playlist_item(id)?;
        if !playlist.is_audio() || playlist.can_delete == Some(false) {
            return Err("Cette playlist ne peut pas être supprimée depuis Rumby.".into());
        }
        let query = self.user_query();
        self.emby
            .api("DELETE", &format!("/Items/{id}?{query}"), 1024 * 1024)?;
        Ok(())
    }

    fn user_query(&self) -> String {
        url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs((!self.user.is_empty()).then_some(("UserId", self.user.as_str())))
            .finish()
    }

    pub fn playlist_write(
        &self,
        method: &str,
        playlist: Option<&str>,
        params: &[(&str, &str)],
    ) -> Result<serde_json::Value> {
        if playlist.is_some_and(|id| !valid_item_id(id)) {
            return Err("Identifiant de playlist invalide.".into());
        }
        let endpoint = playlist.map_or_else(
            || "/Playlists".to_string(),
            |id| format!("/Playlists/{id}/Items"),
        );
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(params.iter().copied())
            .extend_pairs((!self.user.is_empty()).then_some(("UserId", self.user.as_str())))
            .finish();
        let result = self
            .emby
            .api(method, &format!("{endpoint}?{query}"), 1024 * 1024)?;
        if result.is_empty() {
            Ok(serde_json::json!({"ok":true}))
        } else {
            Ok(serde_json::from_slice(&result)?)
        }
    }

    pub fn playlist_move(&self, playlist: &str, entry: &str, index: usize) -> Result<()> {
        if !valid_item_id(playlist) || !valid_item_id(entry) {
            return Err("Identifiant de playlist invalide.".into());
        }
        let query = self.user_query();
        self.emby.api(
            "POST",
            &format!("/Playlists/{playlist}/Items/{entry}/Move/{index}?{query}"),
            1024 * 1024,
        )?;
        Ok(())
    }

    pub fn download_cover(&self, key: &CoverKey) -> Result<Vec<u8>> {
        self.download_cover_at(key, 256, 2 * 1024 * 1024)
    }

    fn download_cover_at(&self, key: &CoverKey, size: u32, max_bytes: u64) -> Result<Vec<u8>> {
        if !valid_item_id(&key.id) {
            return Err("Identifiant de pochette Emby invalide.".into());
        }
        let size = size.to_string();
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([
                ("MaxWidth", size.as_str()),
                ("MaxHeight", size.as_str()),
                ("Format", "Jpg"),
            ])
            .extend_pairs((!key.tag.is_empty()).then_some(("Tag", key.tag.as_str())))
            .finish();
        self.emby.get(
            &format!("/Items/{}/Images/Primary?{query}", key.id),
            max_bytes,
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Account {
    id: String,
    name: String,
}

fn is_user_id(value: &str) -> bool {
    match value.len() {
        32 => value.bytes().all(|byte| byte.is_ascii_hexdigit()),
        36 => value.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        }),
        _ => false,
    }
}

fn describe_probe_error(err: Box<dyn std::error::Error>) -> Box<dyn std::error::Error> {
    if err.is::<serde_json::Error>() {
        "L’adresse répond, mais ne renvoie pas la bibliothèque Emby. Vérifie l’adresse du serveur."
            .into()
    } else {
        err
    }
}

#[derive(Clone)]
pub enum Artwork {
    Emby(CoverKey),
    Embedded(Box<Track>),
}

impl Artwork {
    pub fn large(
        &self,
        server: Option<&Server>,
        fallback: Option<&CoverKey>,
    ) -> Option<ColorImage> {
        const SIZE: u32 = 2048;
        match self {
            Self::Emby(key) => {
                let server = server?;
                [Some(key), fallback].into_iter().flatten().find_map(|key| {
                    let bytes = server.download_cover_at(key, SIZE, 16 * 1024 * 1024).ok()?;
                    image_at(&bytes, SIZE)
                })
            }
            Self::Embedded(track) => embedded_cover(track, server, SIZE),
        }
    }
}

#[derive(Default)]
pub struct Details {
    pub cover: Option<ColorImage>,
    pub artwork: Option<Artwork>,
    pub lyrics: Vec<Lyric>,
}

pub struct Lyric {
    pub time: Option<f64>,
    pub text: String,
}

impl Details {
    pub fn load(
        track: &Track,
        server: Option<&Server>,
        cache: Option<&Cache>,
        fallback: Option<&CoverKey>,
    ) -> Self {
        let input = match &track.source {
            TrackSource::Emby(id) => server.and_then(|server| server.emby.open(id).ok()),
            TrackSource::File(file) => Source::File(file.clone()).open().ok(),
        };
        let mut details = input
            .and_then(|mut input| read_tags(&mut input.reader).ok())
            .unwrap_or_default();
        if details.cover.is_none() {
            if let Some(key) = &track.cover
                && let Some(cover) = get_cover(cache, server, key, fallback)
            {
                details.cover = Some(cover);
                details.artwork = Some(Artwork::Emby(key.clone()));
                return details;
            }
            if let (TrackSource::Emby(id), Some(server)) = (&track.source, server) {
                let key = CoverKey::new(track.album_id.as_deref().unwrap_or(id), "");
                if let Ok(bytes) = server.download_cover_at(&key, 480, 4 * 1024 * 1024)
                    && let Some(cover) = image(&bytes)
                {
                    details.cover = Some(cover);
                    details.artwork = Some(Artwork::Emby(key));
                    return details;
                }
            }
            details.cover = embedded_cover(track, server, 480);
        }
        if details.cover.is_some() {
            details.artwork = Some(Artwork::Embedded(Box::new(track.clone())));
        }
        details
    }
}

pub fn get_cover(
    cache: Option<&Cache>,
    server: Option<&Server>,
    key: &CoverKey,
    fallback: Option<&CoverKey>,
) -> Option<ColorImage> {
    let stored = cache.and_then(|cache| cache.cover(key).ok().flatten());
    if let Some(bytes) = stored
        .as_ref()
        .filter(|bytes| !bytes.is_empty() || fallback.is_none())
    {
        return image(bytes);
    }
    let bytes = cover_bytes(server?, key, fallback, stored.is_some())?;
    if let Some(cache) = cache {
        let _ = cache.store_cover(key, &bytes);
    }
    image(&bytes)
}

fn embedded_cover(track: &Track, server: Option<&Server>, size: u32) -> Option<ColorImage> {
    use std::process::Stdio;
    let input = match &track.source {
        TrackSource::Emby(id) => crate::media::MediaInput::emby(server?.emby.clone(), id).ok()?,
        TrackSource::File(file) => {
            crate::media::MediaInput::local(std::fs::canonicalize(file).ok()?)
        }
    };
    let mut extract = crate::platform::command("ffmpeg");
    extract
        .env_remove("EMBY_TOKEN")
        .args(["-nostdin", "-v", "error"]);
    input.add_input(&mut extract);
    let result = extract
        .args([
            "-map",
            "0:v:disp:attached_pic",
            "-frames:v",
            "1",
            "-vf",
            &format!(
                "scale=w='min(iw,{size})':h='min(ih,{size})':force_original_aspect_ratio=decrease"
            ),
            "-c:v",
            "png",
            "-f",
            "image2pipe",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    image_at(&result.stdout, size)
}

fn read_tags(input: &mut impl Read) -> Result<Details> {
    let mut header = [0; 42];
    input.read_exact(&mut header[..4])?;
    if &header[..4] != b"fLaC" {
        return Ok(Details::default());
    }
    input.read_exact(&mut header[4..])?;
    if header[4] & 0x7f != 0 || header[5..8] != [0, 0, 34] {
        return Ok(Details::default());
    }
    let mut details = Details::default();
    let mut last = header[4] & 0x80 != 0;
    while !last {
        let mut block = [0; 4];
        input.read_exact(&mut block)?;
        last = block[0] & 0x80 != 0;
        let kind = block[0] & 0x7f;
        block[0] = 0;
        let length = u32::from_be_bytes(block);
        if matches!(kind, 4 | 6) && length <= 8 * 1024 * 1024 {
            let mut data = vec![0; length as usize];
            input.read_exact(&mut data)?;
            if kind == 4 {
                details.lyrics = comments(&data).unwrap_or_default();
            } else if details.cover.is_none() {
                details.cover = picture(&data);
            }
        } else if io::copy(&mut input.take(u64::from(length)), &mut io::sink())?
            != u64::from(length)
        {
            return Err("Bloc de métadonnées FLAC incomplet.".into());
        }
    }
    Ok(details)
}

fn counted_bytes<'a>(data: &mut &'a [u8], length: u32) -> Option<&'a [u8]> {
    let (value, rest) = data.split_at_checked(length as usize)?;
    *data = rest;
    Some(value)
}

fn number(data: &mut &[u8], little_endian: bool) -> Option<u32> {
    let bytes = counted_bytes(data, 4)?.try_into().ok()?;
    Some(if little_endian {
        u32::from_le_bytes(bytes)
    } else {
        u32::from_be_bytes(bytes)
    })
}

fn comments(mut data: &[u8]) -> Option<Vec<Lyric>> {
    let vendor = number(&mut data, true)?;
    counted_bytes(&mut data, vendor)?;
    let count = number(&mut data, true)?;
    let mut best = Vec::new();
    for _ in 0..count {
        let len = number(&mut data, true)?;
        let comment = counted_bytes(&mut data, len)?;
        let Ok(comment) = std::str::from_utf8(comment) else {
            continue;
        };
        let Some((name, text)) = comment.split_once('=') else {
            continue;
        };
        if matches!(
            name.to_ascii_uppercase().as_str(),
            "LYRICS"
                | "UNSYNCEDLYRICS"
                | "SYNCEDLYRICS"
                | "UNSYNCED LYRICS"
                | "SYNCED LYRICS"
                | "USLT"
        ) {
            let lyrics = parse_lyrics(text);
            if lyrics.first().is_some_and(|line| line.time.is_some()) {
                return Some(lyrics);
            }
            if best.is_empty() {
                best = lyrics;
            }
        }
    }
    Some(best)
}

fn parse_lyrics(text: &str) -> Vec<Lyric> {
    let mut timed = Vec::new();
    for line in text.lines() {
        let mut tail = line.trim();
        let mut times = Vec::new();
        while let Some((tag, remaining)) =
            tail.strip_prefix('[').and_then(|line| line.split_once(']'))
        {
            let Some(time) = tag
                .split_once(':')
                .and_then(|(m, s)| {
                    Some(m.parse::<u32>().ok()? as f64 * 60.0 + s.parse::<f64>().ok()?)
                })
                .filter(|time| time.is_finite() && *time >= 0.0)
            else {
                break;
            };
            times.push(time);
            tail = remaining;
        }
        timed.extend(times.into_iter().map(|time| Lyric {
            time: Some(time),
            text: tail.trim().to_string(),
        }));
    }
    if timed.is_empty() {
        return text
            .trim()
            .lines()
            .map(|line| Lyric {
                time: None,
                text: line.to_string(),
            })
            .collect();
    }
    timed.sort_by(|a, b| a.time.unwrap().total_cmp(&b.time.unwrap()));
    timed
}

fn picture(mut data: &[u8]) -> Option<ColorImage> {
    let kind = number(&mut data, false)?;
    if kind != 3 && kind != 0 {
        return None;
    }
    for _ in 0..2 {
        let len = number(&mut data, false)?;
        counted_bytes(&mut data, len)?;
    }
    counted_bytes(&mut data, 16)?;
    let len = number(&mut data, false)?;
    image(counted_bytes(&mut data, len)?)
}

pub fn image(bytes: &[u8]) -> Option<ColorImage> {
    image_at(bytes, 480)
}

fn image_at(bytes: &[u8], size: u32) -> Option<ColorImage> {
    let mut reader = image::ImageReader::new(io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let pixels = if decoded.width().max(decoded.height()) > size {
        decoded.thumbnail(size, size).into_rgba8()
    } else {
        decoded.into_rgba8()
    };
    Some(ColorImage::from_rgba_unmultiplied(
        [pixels.width() as usize, pixels.height() as usize],
        pixels.as_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn pasted_web_url_keeps_the_reverse_proxy_prefix() {
        let server = Server::from_settings(
            "https://music.example.net/media/emby/web/index.html#!/home?serverId=test",
            "test-key",
            "",
        )
        .unwrap();
        assert_eq!(server.emby.base, "https://music.example.net/media/emby");
    }

    #[test]
    fn tries_standard_emby_path_and_preserves_http_status() {
        const USER_ID: &str = "123456781234123412341234567890ab";
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let fixture = thread::spawn(move || {
            for (path, status, body, verify_user_id) in [
                ("/emby/Items?", "404 Not Found", "", false),
                ("/Items?", "200 OK", "{\"Items\":[]}", false),
                ("/emby/Items?", "401 Unauthorized", "", false),
                (
                    "/emby/Users ",
                    "200 OK",
                    "[{\"Id\":\"123456781234123412341234567890ab\",\"Name\":\"Compte test\"}]",
                    false,
                ),
                ("/emby/Items?", "200 OK", "{\"Items\":[]}", true),
                ("/emby/Items?", "200 OK", "{\"Items\":[]}", true),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = BufReader::new(&stream).lines();
                let line = request.next().unwrap().unwrap();
                assert!(line.starts_with(&format!("GET {path}")), "{line}");
                if verify_user_id {
                    assert!(line.contains(&format!("&UserId={USER_ID}")), "{line}");
                }
                let headers: Vec<_> = request
                    .map_while(|line| line.ok())
                    .take_while(|line| !line.is_empty())
                    .collect();
                assert!(
                    headers
                        .iter()
                        .any(|header| header.eq_ignore_ascii_case("X-Emby-Token: test-key"))
                );
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len(),
                )
                .unwrap();
            }
        });
        let accepted = Server::from_settings(&address, "test-key", "")
            .unwrap()
            .connect()
            .unwrap();
        assert_eq!(accepted.emby.base, address);
        let rejected = Server::from_settings(&address, "test-key", "")
            .unwrap()
            .connect();
        let err = rejected.err().expect("401 must fail validation");
        assert_eq!(err.downcast_ref::<EmbyHttpError>().unwrap().0, 401);
        assert!(err.to_string().contains("refusé le jeton"));
        let named = Server::from_settings(&address, "test-key", "compte test")
            .unwrap()
            .connect()
            .unwrap();
        assert_eq!(named.user, USER_ID);
        named
            .page(
                Query::Tracks {
                    artist: None,
                    album: None,
                    search: String::new(),
                    genre: None,
                    year: None,
                    quality: None,
                },
                0,
            )
            .unwrap();
        fixture.join().unwrap();
    }
}
