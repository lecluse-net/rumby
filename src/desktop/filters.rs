use std::collections::BTreeSet;

use super::library::Item;

#[derive(Clone, Copy)]
pub enum Filter {
    Artist,
    Album,
    Genre,
    Year,
    Search,
}

impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Artist => "Artiste",
            Self::Album => "Album",
            Self::Genre => "Genre",
            Self::Year => "Année",
            Self::Search => "Recherche",
        }
    }
}

#[derive(Clone, Default, Hash, PartialEq, Eq)]
pub struct PlaylistFilters {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub search: String,
}

impl PlaylistFilters {
    pub fn is_empty(&self) -> bool {
        self.artist.is_none()
            && self.album.is_none()
            && self.genre.is_none()
            && self.year.is_none()
            && self.search.is_empty()
    }

    pub fn matches(&self, item: &Item, search: &str) -> bool {
        self.artist
            .as_ref()
            .is_none_or(|artist| artists(item).any(|name| artist == name))
            && self
                .album
                .as_ref()
                .is_none_or(|album| item.album.as_ref() == Some(album))
            && self.genre.as_ref().is_none_or(|genre| {
                item.genres
                    .iter()
                    .flatten()
                    .any(|value| value.trim() == genre)
            })
            && self.year.is_none_or(|year| item.year() == Some(year))
            && (search.is_empty()
                || item.name.to_lowercase().contains(search)
                || item
                    .album
                    .as_ref()
                    .is_some_and(|album| album.to_lowercase().contains(search))
                || artists(item).any(|artist| artist.to_lowercase().contains(search)))
    }
}

fn artists(item: &Item) -> impl Iterator<Item = &str> {
    let names = item.artists.as_deref().unwrap_or_default();
    names
        .iter()
        .map(String::as_str)
        .chain(item.album_artist.as_deref().filter(|_| names.is_empty()))
}

#[derive(Default)]
pub struct PlaylistFacets {
    pub artists: Vec<String>,
    pub albums: Vec<String>,
    pub genres: Vec<String>,
    pub years: Vec<u32>,
}

impl PlaylistFacets {
    pub fn from_items(items: &[Item]) -> Self {
        let mut names = BTreeSet::new();
        let mut albums = BTreeSet::new();
        let mut genres = BTreeSet::new();
        let mut years = BTreeSet::new();
        for item in items {
            names.extend(artists(item).filter(|name| !name.is_empty()));
            albums.extend(item.album.as_deref().filter(|name| !name.is_empty()));
            genres.extend(
                item.genres
                    .iter()
                    .flatten()
                    .map(|genre| genre.trim())
                    .filter(|genre| !genre.is_empty()),
            );
            years.extend(item.year());
        }
        Self {
            artists: names.into_iter().map(str::to_owned).collect(),
            albums: albums.into_iter().map(str::to_owned).collect(),
            genres: genres.into_iter().map(str::to_owned).collect(),
            years: years.into_iter().rev().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_filters_combine_before_and_after_changes() {
        let item = Item {
            name: "Une chanson".into(),
            artists: Some(vec!["Artiste invité".into(), "Voix principale".into()]),
            album: Some("Un album".into()),
            genres: Some(vec!["Jazz".into(), "Blues ".into()]),
            production_year: Some(1986),
            ..Default::default()
        };
        let facets = PlaylistFacets::from_items(std::slice::from_ref(&item));
        assert_eq!(facets.artists, ["Artiste invité", "Voix principale"]);
        assert_eq!(facets.genres, ["Blues", "Jazz"]);
        let mut filters = PlaylistFilters {
            artist: Some("Artiste invité".into()),
            album: Some("Un album".into()),
            genre: Some("Blues".into()),
            year: Some(1990),
            search: "CHANSON".into(),
        };
        let search = filters.search.to_lowercase();
        assert!(!filters.matches(&item, &search));
        filters.year = None;
        assert!(filters.matches(&item, &search));
        assert_eq!(filters.artist.as_deref(), Some("Artiste invité"));
        assert_eq!(filters.genre.as_deref(), Some("Blues"));
        assert_eq!(filters.search, "CHANSON");
    }
}
