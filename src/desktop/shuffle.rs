use std::collections::HashSet;

use super::filters::PlaylistFilters;
use super::library::{Item, Query};
use super::{RepeatMode, random_index};

#[derive(PartialEq, Eq)]
pub(super) struct Selection {
    pub query: Query,
    pub filters: Option<PlaylistFilters>,
}

impl Selection {
    fn candidates<'a>(&self, items: &'a [Item]) -> impl Iterator<Item = &'a Item> + Clone {
        let search = self
            .filters
            .as_ref()
            .map_or_else(String::new, |filters| filters.search.to_lowercase());
        items.iter().filter(move |item| {
            item.is_audio()
                && self
                    .filters
                    .as_ref()
                    .is_none_or(|filters| filters.matches(item, &search))
        })
    }
}

#[derive(Default)]
pub(super) struct Shuffle {
    selection: Option<Selection>,
    played: HashSet<String>,
}

impl Shuffle {
    pub fn can_advance(
        &self,
        selection: &Selection,
        items: &[Item],
        current: Option<&str>,
        repeat: RepeatMode,
    ) -> bool {
        let same = self.selection.as_ref() == Some(selection);
        selection.candidates(items).any(|item| {
            repeat == RepeatMode::All
                || (Some(item.id.as_str()) != current && (!same || !self.played.contains(&item.id)))
        })
    }

    pub fn choose<'a>(
        &mut self,
        selection: Selection,
        items: &'a [Item],
        current: Option<&str>,
        repeat: RepeatMode,
    ) -> Option<&'a Item> {
        if self.selection.as_ref() != Some(&selection) {
            self.played.clear();
            self.selection = Some(selection);
        }
        if let Some(current) = current {
            self.played.insert(current.to_owned());
        }
        let candidates = self.selection.as_ref()?.candidates(items);
        let mut eligible: Vec<_> = candidates
            .clone()
            .filter(|item| !self.played.contains(&item.id))
            .collect();
        if eligible.is_empty() && repeat == RepeatMode::All {
            self.played.clear();
            eligible.extend(candidates);
            if eligible
                .iter()
                .any(|item| Some(item.id.as_str()) != current)
            {
                eligible.retain(|item| Some(item.id.as_str()) != current);
            }
        }
        let item = (!eligible.is_empty()).then(|| eligible[random_index(eligible.len())])?;
        self.played.insert(item.id.clone());
        Some(item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playlist(album: Option<&str>) -> Selection {
        Selection {
            query: Query::Playlist("playlist".into()),
            filters: album.map(|album| PlaylistFilters {
                album: Some(album.into()),
                ..Default::default()
            }),
        }
    }

    #[test]
    fn narrowing_and_clearing_a_filter_change_the_next_selection() {
        let items = [
            Item {
                id: "first".into(),
                album: Some("Album A".into()),
                ..Default::default()
            },
            Item {
                id: "second".into(),
                album: Some("Album A".into()),
                ..Default::default()
            },
            Item {
                id: "other".into(),
                album: Some("Album B".into()),
                ..Default::default()
            },
            Item {
                id: "video".into(),
                media_type: Some("Video".into()),
                ..Default::default()
            },
        ];
        let mut shuffle = Shuffle::default();
        assert_eq!(
            shuffle
                .choose(
                    playlist(Some("Album A")),
                    &items,
                    Some("first"),
                    RepeatMode::Off
                )
                .unwrap()
                .id,
            "second"
        );
        assert!(
            shuffle
                .choose(
                    playlist(Some("Album A")),
                    &items,
                    Some("second"),
                    RepeatMode::Off
                )
                .is_none()
        );
        assert_eq!(
            shuffle
                .choose(
                    playlist(Some("Album B")),
                    &items,
                    Some("second"),
                    RepeatMode::Off
                )
                .unwrap()
                .id,
            "other"
        );
        let selected = shuffle
            .choose(playlist(None), &items, Some("other"), RepeatMode::Off)
            .unwrap();
        assert!(["first", "second"].contains(&selected.id.as_str()));
        let next = shuffle
            .choose(playlist(None), &items, Some(&selected.id), RepeatMode::Off)
            .unwrap();
        assert_ne!(next.id, selected.id);
        assert!(
            shuffle
                .choose(playlist(None), &items, Some(&next.id), RepeatMode::Off)
                .is_none()
        );
        assert_ne!(
            shuffle
                .choose(playlist(None), &items, Some(&next.id), RepeatMode::All)
                .unwrap()
                .id,
            next.id
        );
    }
}
