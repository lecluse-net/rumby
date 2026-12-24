use super::super::{
    Catalog, CoverKey,
    library::{ArtistItem, MediaStream},
};
use super::*;
use crate::desktop::i18n::tr;
use sha2::{Digest, Sha256};
use std::sync::Arc;

impl Sources {
    // Build the ordinary library display without writing generated IDs into server snapshots.
    pub(super) fn combined(&self, native: Option<&Catalog>, active: Option<&str>) -> Catalog {
        let mut catalog = native.cloned().unwrap_or_default();
        let mut artists: HashMap<_, _> = catalog
            .artists
            .iter()
            .map(|a| (a.name.to_lowercase(), a.id.clone()))
            .collect();
        let mut albums = HashMap::new();
        let mut refs = HashMap::new();
        if !self.mixes.is_empty()
            && let Some(key) = active
        {
            for (index, item) in catalog.tracks.iter().enumerate() {
                refs.insert(
                    Reference {
                        collection: key.into(),
                        source: TrackSource::Remote(key.into(), item.id.clone()),
                    },
                    index,
                );
            }
        }
        for (key, collection) in &self.collections {
            if Some(key.as_str()) == active {
                continue;
            }
            for row in &collection.rows {
                let t = &row.track;
                let id = format!(
                    "track:{key}:{:x}",
                    Sha256::digest(serde_json::to_vec(&t.source).unwrap_or_default())
                );
                let cover = row.art.as_ref().map(|art| CoverKey::new(art, "full"));
                let artist = (!t.artist.is_empty()).then(|| {
                    let name = t.artist.to_lowercase();
                    let id = artists.entry(name.clone()).or_insert_with(|| {
                        let id = format!("artist:{name}");
                        catalog.artists.push(Item {
                            id: id.clone(),
                            name: t.artist.clone(),
                            cached_cover: cover.clone(),
                            ..Default::default()
                        });
                        id
                    });
                    vec![ArtistItem { id: id.clone() }]
                });
                let album_id = (!t.album.is_empty()).then(|| {
                    let pair = (t.artist.to_lowercase(), t.album.to_lowercase());
                    albums
                        .entry(pair.clone())
                        .or_insert_with(|| {
                            let id = format!("album:{}:{}:{}", pair.0.len(), pair.0, pair.1);
                            catalog.albums.push(Item {
                                id: id.clone(),
                                name: t.album.clone(),
                                artist_items: artist.clone(),
                                album_artist: Some(t.artist.clone()),
                                cached_cover: cover.clone(),
                                production_year: row.year,
                                ..Default::default()
                            });
                            id
                        })
                        .clone()
                });
                let number = |n: u64| (n > 0).then(|| u32::try_from(n).ok()).flatten();
                let codec = row
                    .format
                    .split(" · ")
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                let bitrate = i32::try_from(row.quality.3.saturating_mul(1000))
                    .ok()
                    .filter(|v| *v > 0);
                if !self.mixes.is_empty() || !collection.playlists.is_empty() {
                    refs.insert(
                        Reference {
                            collection: key.clone(),
                            source: t.source.clone(),
                        },
                        catalog.tracks.len(),
                    );
                }
                catalog.tracks.push(Item {
                    id,
                    origin: Some((key.clone(), t.source.clone())),
                    name: t.title.clone(),
                    album: Some(t.album.clone()),
                    album_id,
                    artists: Some(vec![t.artist.clone()]),
                    artist_items: artist,
                    run_time_ticks: Some((t.duration * 10_000_000.) as u64),
                    cached_cover: cover,
                    production_year: row.year,
                    genres: (!row.genre.is_empty())
                        .then(|| row.genre.split('/').map(str::to_owned).collect()),
                    parent_index_number: number(row.number.0),
                    index_number: number(row.number.1),
                    audio_codec: Some(codec.clone()),
                    bitrate,
                    media_streams: Some(vec![MediaStream {
                        kind: Some("Audio".into()),
                        codec: Some(codec),
                        bitrate,
                        bit_depth: number(row.quality.1).and_then(|v| v.try_into().ok()),
                        sample_rate: number(row.quality.2).and_then(|v| v.try_into().ok()),
                    }]),
                    ..Default::default()
                });
            }
            for playlist in &collection.playlists {
                let id = format!("server:{key}:{}", playlist.id);
                let tracks = playlist
                    .tracks
                    .iter()
                    .filter_map(|track| {
                        let r = Reference {
                            collection: key.clone(),
                            source: TrackSource::Remote(key.clone(), track.clone()),
                        };
                        Some(catalog.tracks[*refs.get(&r)?].clone())
                    })
                    .collect();
                catalog.playlist_tracks.insert(id.clone(), tracks);
                catalog.playlists.push(Item {
                    id,
                    name: playlist.name.clone(),
                    can_delete: Some(false),
                    ..Default::default()
                });
            }
        }
        for (name, mix) in &self.mixes {
            let id = format!("mix:{name}");
            let entries = mix
                .iter()
                .enumerate()
                .filter_map(|(i, r)| {
                    let mut item = catalog.tracks[*refs.get(r)?].clone();
                    item.playlist_item_id = Some(i.to_string());
                    Some(item)
                })
                .collect();
            catalog.playlist_tracks.insert(id.clone(), entries);
            catalog.playlists.push(Item {
                id,
                name: name.clone(),
                can_delete: Some(false),
                ..Default::default()
            });
        }
        catalog
            .artists
            .sort_by_cached_key(|a| a.name.to_lowercase());
        catalog.albums.sort_by_cached_key(|a| a.name.to_lowercase());
        catalog
    }

    pub(in crate::desktop) fn mix_len(&self, id: &str) -> Option<usize> {
        self.mixes.get(id.strip_prefix("mix:")?).map(Vec::len)
    }

    pub(in crate::desktop) fn import_mix(
        &mut self,
        name: &str,
        ids: Vec<String>,
        account: Option<&str>,
    ) -> Result<()> {
        if self.mixes.contains_key(name) {
            return Err(tr("Cette playlist locale existe déjà.").into());
        }
        let key = self
            .library_config(account)
            .ok_or(tr("Compte indisponible."))?
            .key();
        let entries = ids
            .into_iter()
            .map(|id| Reference {
                collection: key.clone(),
                source: TrackSource::Remote(key.clone(), id),
            })
            .collect();
        self.update_mix(|mixes| {
            mixes.insert(name.into(), entries);
        })
    }

    pub(in crate::desktop) fn add_to_mix(
        &mut self,
        name: String,
        tracks: Vec<Track>,
        account: Option<&str>,
    ) -> Result<()> {
        let active = self.library_config(account).map(Config::key);
        let refs = tracks
            .into_iter()
            .map(|track| {
                let (collection, source) = match track.source {
                    TrackSource::Emby(id) => {
                        let key = active.clone().ok_or(tr("Compte indisponible."))?;
                        (key.clone(), TrackSource::Remote(key, id))
                    }
                    source => (
                        track
                            .source_id
                            .ok_or(tr("Titre absent de la bibliothèque."))?,
                        source,
                    ),
                };
                Ok(Reference { collection, source })
            })
            .collect::<Result<Vec<_>>>()?;
        self.update_mix(|mixes| mixes.entry(name).or_default().extend(refs))
    }

    pub(in crate::desktop) fn remove_mix(
        &mut self,
        name: &str,
        positions: Option<Vec<usize>>,
    ) -> Result<()> {
        self.update_mix(|mixes| {
            if let Some(mut positions) = positions {
                positions.sort_unstable();
                if let Some(entries) = mixes.get_mut(name) {
                    for i in positions.into_iter().rev() {
                        if i < entries.len() {
                            entries.remove(i);
                        }
                    }
                }
            } else {
                mixes.remove(name);
            }
        })
    }
}

impl Desktop {
    pub(in crate::desktop) fn library_catalog(&self) -> Option<&Arc<Catalog>> {
        self.sources.library.as_ref().or(self.catalog.as_ref())
    }

    pub(in crate::desktop) fn refresh_library(&mut self, ctx: &Context) {
        if !std::mem::take(&mut self.sources.dirty) {
            return;
        }
        let active = self
            .catalog
            .as_ref()
            .and_then(|_| self.sources.library_config(self.emby_account.as_deref()))
            .map(Config::key);
        let extra = !self.sources.mixes.is_empty()
            || self.sources.collections.iter().any(|(key, c)| {
                Some(key) != active.as_ref() && (!c.rows.is_empty() || !c.playlists.is_empty())
            });
        self.sources.library = extra.then(|| {
            Arc::new(
                self.sources
                    .combined(self.catalog.as_deref(), active.as_deref()),
            )
        });
        if let Some(catalog) = self.library_catalog() {
            (self.genres, self.years) = catalog.facets();
            self.rebind_selection();
        } else if self.server.is_none() {
            self.genres.clear();
            self.years.clear();
            self.artist = None;
            self.album = None;
            self.playlist = self
                .playlist
                .take()
                .filter(|item| super::super::listening::personal(&item.id));
            for listing in &mut self.listings {
                *listing = super::super::Listing {
                    version: listing.version + 1,
                    ..Default::default()
                };
            }
        }
        self.selection_key = None;
        self.refresh_catalog_views(ctx);
    }
}
