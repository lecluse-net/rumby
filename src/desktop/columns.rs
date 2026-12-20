use crate::desktop::i18n::tr;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::library::Item;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Column {
    #[default]
    Position,
    TrackNumber,
    DiscNumber,
    Title,
    Artist,
    Album,
    Genre,
    Year,
    Duration,
}

impl Column {
    pub const ALL: [Self; 9] = [
        Self::Position,
        Self::TrackNumber,
        Self::DiscNumber,
        Self::Title,
        Self::Artist,
        Self::Album,
        Self::Genre,
        Self::Year,
        Self::Duration,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Position => tr("Position"),
            Self::TrackNumber => tr("N° de piste"),
            Self::DiscNumber => tr("N° de disque"),
            Self::Title => tr("Titre"),
            Self::Artist => tr("Artiste"),
            Self::Album => tr("Album"),
            Self::Genre => tr("Genre"),
            Self::Year => tr("Année"),
            Self::Duration => tr("Durée"),
        }
    }

    fn default_weight(self) -> f32 {
        match self {
            Self::Position | Self::TrackNumber | Self::DiscNumber => 0.065,
            Self::Title => 0.46,
            Self::Artist => 0.25,
            Self::Album => 0.29,
            Self::Genre => 0.18,
            Self::Year | Self::Duration => 0.085,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ArtistAlbumOrder {
    Name,
    #[default]
    Year,
}

impl ArtistAlbumOrder {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => tr("Nom"),
            Self::Year => tr("Année"),
        }
    }

    pub fn items(self, albums: &[Item]) -> Vec<usize> {
        let mut indices: Vec<_> = (0..albums.len()).collect();
        match self {
            Self::Name => indices.sort_by_cached_key(|&i| albums[i].name.to_lowercase()),
            Self::Year => indices.sort_by_cached_key(|&i| {
                let year = albums[i].year();
                (year.is_none(), year, albums[i].name.to_lowercase())
            }),
        }
        indices
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct TrackOrder {
    pub column: Column,
    pub descending: bool,
}

impl TrackOrder {
    pub fn click(&mut self, column: Column) {
        if self.column == column {
            self.descending = !self.descending;
        } else {
            self.column = column;
            self.descending = false;
        }
    }

    pub fn is_original(self) -> bool {
        self.column == Column::Position && !self.descending
    }

    pub fn items(self, items: &[Item], include: impl Fn(&Item) -> bool) -> Vec<usize> {
        let mut positions: Vec<_> = items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| include(item).then_some(index))
            .collect();
        match self.column {
            Column::Position => {}
            Column::TrackNumber => positions.sort_by_key(|&i| items[i].index_number),
            Column::DiscNumber => positions.sort_by_key(|&i| items[i].parent_index_number),
            Column::Title => positions.sort_by_cached_key(|&i| items[i].name.to_lowercase()),
            Column::Artist => positions.sort_by_cached_key(|&i| items[i].artist().to_lowercase()),
            Column::Album => positions.sort_by_cached_key(|&i| {
                items[i].album.as_deref().unwrap_or_default().to_lowercase()
            }),
            Column::Genre => positions.sort_by_cached_key(|&i| {
                items[i]
                    .genres
                    .as_ref()
                    .map(|genres| genres.join(" · ").to_lowercase())
            }),
            Column::Year => positions.sort_by_key(|&i| items[i].year()),
            Column::Duration => positions.sort_by_key(|&i| items[i].run_time_ticks),
        }
        if self.descending {
            positions.reverse();
        }
        positions
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Columns {
    visible: BTreeSet<Column>,
    #[serde(default)]
    weights: BTreeMap<Column, f32>,
    #[serde(default)]
    pub order: TrackOrder,
}

impl Columns {
    fn new(visible: impl IntoIterator<Item = Column>) -> Self {
        Self {
            visible: visible.into_iter().collect(),
            weights: BTreeMap::new(),
            order: TrackOrder::default(),
        }
    }

    pub fn visible(&self, column: Column) -> bool {
        self.visible.contains(&column) || (self.visible.is_empty() && column == Column::Title)
    }

    pub fn columns(&self) -> impl Iterator<Item = (Column, f32)> + '_ {
        Column::ALL
            .into_iter()
            .filter(|&column| self.visible(column))
            .map(|column| {
                let weight = self
                    .weights
                    .get(&column)
                    .copied()
                    .filter(|weight| weight.is_finite() && *weight > 0.0)
                    .unwrap_or_else(|| column.default_weight());
                (column, weight)
            })
    }

    pub fn toggle(&mut self, column: Column) {
        if self.visible.is_empty() {
            self.visible.insert(Column::Title);
        }
        if self.visible.contains(&column) {
            if self.visible.len() > 1 {
                self.visible.remove(&column);
                if self.order.column == column {
                    self.order = TrackOrder::default();
                }
            }
        } else {
            self.visible.insert(column);
        }
    }

    pub fn resize(&mut self, columns: [(Column, f32); 2]) {
        self.weights.extend(columns);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ColumnContext {
    Library,
    Artist,
    Album,
    Playlist,
    Queue,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct TableLayouts {
    library: Columns,
    artist: Columns,
    album: Columns,
    playlist: Columns,
    queue: Columns,
}

impl Default for TableLayouts {
    fn default() -> Self {
        use Column::*;
        Self {
            library: Columns::new([Title, Artist, Album, Duration]),
            artist: Columns::new([Title, Artist, Album, Duration]),
            album: Columns::new([TrackNumber, Title, Artist, Duration]),
            playlist: Columns::new([Position, Title, Artist, Album, Duration]),
            queue: Columns::new([Position, Title, Artist, Album, Duration]),
        }
    }
}

impl TableLayouts {
    pub fn get(&self, context: ColumnContext) -> &Columns {
        match context {
            ColumnContext::Library => &self.library,
            ColumnContext::Artist => &self.artist,
            ColumnContext::Album => &self.album,
            ColumnContext::Playlist => &self.playlist,
            ColumnContext::Queue => &self.queue,
        }
    }

    pub fn get_mut(&mut self, context: ColumnContext) -> &mut Columns {
        match context {
            ColumnContext::Library => &mut self.library,
            ColumnContext::Artist => &mut self.artist,
            ColumnContext::Album => &mut self.album,
            ColumnContext::Playlist => &mut self.playlist,
            ColumnContext::Queue => &mut self.queue,
        }
    }
}
