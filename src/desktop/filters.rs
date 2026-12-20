use crate::desktop::i18n::{msg, tr};
use std::collections::BTreeSet;

use super::library::Item;

#[derive(Clone, Copy)]
pub enum Filter {
    Artist,
    Album,
    Genre,
    Year,
    Quality,
    Search,
}

impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Artist => tr("Artiste"),
            Self::Album => tr("Album"),
            Self::Genre => tr("Genre"),
            Self::Year => tr("Année"),
            Self::Quality => tr("Qualité"),
            Self::Search => tr("Recherche"),
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialOrd, Ord, PartialEq, Eq)]
pub enum AudioFormat {
    Mp3,
    Ogg,
    Aac,
    Wma,
    Flac,
    Alac,
    Wav,
    Aiff,
    WmaLossless,
    Ape,
    WavPack,
    Other,
    Unknown,
}

impl AudioFormat {
    fn from_item(item: &Item) -> Self {
        Self::from_metadata(
            item.audio_codec().unwrap_or_default(),
            item.container.as_deref().unwrap_or_default(),
        )
    }

    fn from_metadata(codec: &str, container: &str) -> Self {
        let codec = codec.trim();
        match codec.to_ascii_lowercase().as_str() {
            "mp3" => return Self::Mp3,
            "aac" | "aac_latm" | "mp4a" => return Self::Aac,
            "wma" | "wmav1" | "wmav2" | "wmapro" | "wmavoice" => return Self::Wma,
            "wmalossless" => return Self::WmaLossless,
            "flac" => return Self::Flac,
            "alac" => return Self::Alac,
            "ape" => return Self::Ape,
            "wavpack" => return Self::WavPack,
            _ => {}
        }
        let container = container.trim();
        container
            .split(',')
            .find_map(|name| match name.trim().to_ascii_lowercase().as_str() {
                "mp3" => Some(Self::Mp3),
                "ogg" | "oga" | "opus" => Some(Self::Ogg),
                "aac" | "adts" => Some(Self::Aac),
                "wma" => Some(Self::Wma),
                "flac" => Some(Self::Flac),
                "alac" => Some(Self::Alac),
                "wav" | "wave" => Some(Self::Wav),
                "aiff" | "aif" | "aifc" => Some(Self::Aiff),
                "ape" => Some(Self::Ape),
                "wv" | "wavpack" => Some(Self::WavPack),
                _ => None,
            })
            .unwrap_or(if codec.is_empty() && container.is_empty() {
                Self::Unknown
            } else {
                Self::Other
            })
    }

    fn label(self) -> &'static str {
        match self {
            Self::Mp3 => "MP3",
            Self::Ogg => "OGG",
            Self::Aac => "AAC",
            Self::Wma => "WMA",
            Self::Flac => "FLAC",
            Self::Alac => "ALAC",
            Self::Wav => "WAV",
            Self::Aiff => "AIFF",
            Self::WmaLossless => "WMA Lossless",
            Self::Ape => "APE",
            Self::WavPack => "WavPack",
            Self::Other => tr("Autres formats"),
            Self::Unknown => tr("Format inconnu"),
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialOrd, Ord, PartialEq, Eq)]
pub enum BitrateBand {
    Low,
    Medium,
    High,
}

impl BitrateBand {
    const LOW_LIMIT: u64 = 140_000;
    const HIGH_LIMIT: u64 = 260_000;

    fn from_bitrate(bitrate: u64) -> Self {
        match bitrate {
            ..Self::LOW_LIMIT => Self::Low,
            ..=Self::HIGH_LIMIT => Self::Medium,
            _ => Self::High,
        }
    }

    fn label(self) -> String {
        let low = Self::LOW_LIMIT / 1_000;
        let high = Self::HIGH_LIMIT / 1_000;
        match self {
            Self::Low => msg!("Bas · < {low} kb/s", [low]),
            Self::Medium => msg!("Moyen · {low}–{high} kb/s", [low, high]),
            Self::High => msg!("Élevé · > {high} kb/s", [high]),
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialOrd, Ord, PartialEq, Eq)]
pub enum QualityCriteria {
    FormatOnly,
    Bitrate(BitrateBand),
    Resolution {
        bit_depth: Option<u32>,
        sample_rate: Option<u32>,
    },
}

#[derive(Clone, Copy, Debug, Hash, PartialOrd, Ord, PartialEq, Eq)]
pub struct QualityFilter {
    pub format: AudioFormat,
    pub criteria: QualityCriteria,
}

impl QualityFilter {
    pub fn from_item(item: &Item) -> Self {
        let (depth, rate) = item.audio_resolution();
        Self::from_metadata(
            item.audio_codec().unwrap_or_default(),
            item.container.as_deref().unwrap_or_default(),
            item.audio_bitrate(),
            depth,
            rate,
        )
    }

    pub fn from_metadata(
        codec: &str,
        container: &str,
        bitrate: Option<u64>,
        bit_depth: Option<u32>,
        sample_rate: Option<u32>,
    ) -> Self {
        let format = AudioFormat::from_metadata(codec, container);
        let criteria = match format {
            AudioFormat::Mp3 | AudioFormat::Ogg | AudioFormat::Aac | AudioFormat::Wma => bitrate
                .map(BitrateBand::from_bitrate)
                .map_or(QualityCriteria::FormatOnly, QualityCriteria::Bitrate),
            AudioFormat::Flac
            | AudioFormat::Alac
            | AudioFormat::Wav
            | AudioFormat::Aiff
            | AudioFormat::WmaLossless
            | AudioFormat::Ape
            | AudioFormat::WavPack
                if bit_depth.is_some() || sample_rate.is_some() =>
            {
                QualityCriteria::Resolution {
                    bit_depth,
                    sample_rate,
                }
            }
            _ => QualityCriteria::FormatOnly,
        };
        Self { format, criteria }
    }

    pub fn options(items: &[Item]) -> Vec<Self> {
        let mut options = BTreeSet::new();
        for item in items {
            let Self { format, criteria } = Self::from_item(item);
            let mut add = |criteria| options.insert(Self { format, criteria });
            add(QualityCriteria::FormatOnly);
            add(criteria);
            if let QualityCriteria::Resolution {
                bit_depth: Some(depth),
                sample_rate: Some(rate),
            } = criteria
            {
                add(QualityCriteria::Resolution {
                    bit_depth: Some(depth),
                    sample_rate: None,
                });
                add(QualityCriteria::Resolution {
                    bit_depth: None,
                    sample_rate: Some(rate),
                });
            }
        }
        options.into_iter().collect()
    }

    pub fn matches(self, item: &Item) -> bool {
        if self.format != AudioFormat::from_item(item) {
            return false;
        }
        match self.criteria {
            QualityCriteria::FormatOnly => true,
            QualityCriteria::Bitrate(band) => item
                .audio_bitrate()
                .is_some_and(|bitrate| BitrateBand::from_bitrate(bitrate) == band),
            QualityCriteria::Resolution {
                bit_depth,
                sample_rate,
            } => {
                let (depth, rate) = item.audio_resolution();
                bit_depth.is_none_or(|bits| depth == Some(bits))
                    && sample_rate.is_none_or(|hz| rate == Some(hz))
            }
        }
    }

    pub fn label(self) -> String {
        let format = self.format.label();
        match self.criteria {
            QualityCriteria::FormatOnly => format.into(),
            QualityCriteria::Bitrate(band) => format!("{format} · {}", band.label()),
            QualityCriteria::Resolution {
                bit_depth,
                sample_rate,
            } => {
                let mut label = format.to_owned();
                if let Some(bits) = bit_depth {
                    label.push_str(&format!(" {bits} bits"));
                }
                if let Some(rate) = sample_rate {
                    label.push_str(if bit_depth.is_some() { " · " } else { " " });
                    label.push_str(&super::khz(rate));
                }
                label
            }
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
    fn playing_quality_selects_the_same_resolution_as_the_catalogue() {
        let item: Item = serde_json::from_value(serde_json::json!({
            "Id": "track", "Name": "Track", "Container": "flac",
            "MediaStreams": [
                {"Type": "Audio", "Codec": "flac", "BitDepth": 24, "SampleRate": 96_000}
            ]
        }))
        .unwrap();
        let quality = QualityFilter::from_metadata("flac", "flac", None, Some(24), Some(96_000));
        assert_eq!(quality, QualityFilter::from_item(&item));
        assert!(QualityFilter::options(std::slice::from_ref(&item)).contains(&quality));
        assert!(quality.matches(&item));
    }

    #[test]
    fn lossy_formats_show_only_the_bitrate_bands_with_tracks() {
        for (container, format) in [
            ("MP3", AudioFormat::Mp3),
            ("oga", AudioFormat::Ogg),
            ("adts", AudioFormat::Aac),
            ("wma", AudioFormat::Wma),
        ] {
            for (bitrate, expected) in [
                (128_000, BitrateBand::Low),
                (140_000, BitrateBand::Medium),
                (192_000, BitrateBand::Medium),
                (256_000, BitrateBand::Medium),
                (260_000, BitrateBand::Medium),
                (260_001, BitrateBand::High),
                (320_000, BitrateBand::High),
            ] {
                let item: Item = serde_json::from_value(serde_json::json!({
                    "Id": "track", "Name": "Track", "Container": container, "Bitrate": 128_000,
                    "MediaStreams": [
                        {"Type": "Video", "BitRate": 1_000_000},
                        {"Type": "Audio", "BitRate": bitrate, "BitDepth": 16, "SampleRate": 44_100}
                    ]
                }))
                .unwrap();
                let options = QualityFilter::options(std::slice::from_ref(&item));
                assert_eq!(
                    options,
                    [
                        QualityFilter {
                            format,
                            criteria: QualityCriteria::FormatOnly
                        },
                        QualityFilter {
                            format,
                            criteria: QualityCriteria::Bitrate(expected)
                        },
                    ]
                );
                for band in [BitrateBand::Low, BitrateBand::Medium, BitrateBand::High] {
                    let quality = QualityFilter {
                        format,
                        criteria: QualityCriteria::Bitrate(band),
                    };
                    assert_eq!(
                        quality.matches(&item),
                        band == expected,
                        "{container} {bitrate}"
                    );
                }
            }
        }
    }

    #[test]
    fn lossless_profiles_use_only_the_resolution_present_on_each_track() {
        let items: Vec<Item> = serde_json::from_value(serde_json::json!([
            {"Id": "cd", "Name": "CD", "Container": "flac", "Bitrate": 640_000,
             "MediaStreams": [{"Type": "Audio", "BitDepth": 16, "SampleRate": 44_100}]},
            {"Id": "hi", "Name": "Hi", "Container": "flac", "Bitrate": 2_500_000,
             "MediaStreams": [{"Type": "Audio", "BitDepth": 24, "SampleRate": 96_000}]},
            {"Id": "hi-2", "Name": "Hi 2", "Container": "flac", "Bitrate": 640_000,
             "MediaStreams": [{"Type": "Audio", "BitDepth": 24, "SampleRate": 96_000}]},
            {"Id": "partial", "Name": "Partial", "Container": "flac",
             "MediaStreams": [{"Type": "Audio", "BitDepth": null, "SampleRate": 48_000}]}
        ]))
        .unwrap();
        let options = QualityFilter::options(&items);
        let labels: Vec<_> = options.iter().map(|option| option.label()).collect();
        assert_eq!(
            labels,
            [
                "FLAC",
                "FLAC 44,1 kHz",
                "FLAC 48 kHz",
                "FLAC 96 kHz",
                "FLAC 16 bits",
                "FLAC 16 bits · 44,1 kHz",
                "FLAC 24 bits",
                "FLAC 24 bits · 96 kHz",
            ]
        );
        let hi_res = options.last().unwrap();
        assert_eq!(
            items
                .iter()
                .filter(|item| hi_res.matches(item))
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["hi", "hi-2"]
        );
    }

    #[test]
    fn the_audio_codec_distinguishes_shared_containers_and_other_formats() {
        let items: Vec<Item> = serde_json::from_value(serde_json::json!([
            {"Id": "aac", "Name": "AAC", "Container": "m4a", "AudioCodec": "AAC", "Bitrate": 256_000},
            {"Id": "alac", "Name": "ALAC", "Container": "mov,mp4,m4a",
             "MediaStreams": [{"Type": "Audio", "Codec": "alac", "BitDepth": 24, "SampleRate": 48_000}]},
            {"Id": "wma", "Name": "WMA", "Container": "asf", "AudioCodec": "wmav2", "Bitrate": 128_000},
            {"Id": "wmalossless", "Name": "WMA Lossless", "Container": "asf",
             "MediaStreams": [{"Type": "Audio", "Codec": "wmalossless", "BitDepth": 16, "SampleRate": 44_100}]},
            {"Id": "other", "Name": "Other", "Container": "dsf", "AudioCodec": "dsd_lsbf_planar"},
            {"Id": "unknown", "Name": "Unknown"}
        ])).unwrap();
        let formats = [
            AudioFormat::Aac,
            AudioFormat::Alac,
            AudioFormat::Wma,
            AudioFormat::WmaLossless,
            AudioFormat::Other,
            AudioFormat::Unknown,
        ];
        let options = QualityFilter::options(&items);
        for (item, format) in items.iter().zip(formats) {
            let only = QualityFilter {
                format,
                criteria: QualityCriteria::FormatOnly,
            };
            assert!(options.contains(&only));
            assert!(only.matches(item));
            assert_eq!(items.iter().filter(|item| only.matches(item)).count(), 1);
        }
        assert!(
            options
                .iter()
                .any(|option| option.label() == "ALAC 24 bits · 48 kHz")
        );
        assert!(
            options
                .iter()
                .any(|option| option.label() == "WMA Lossless 16 bits · 44,1 kHz")
        );
        assert!(QualityFilter::options(&[]).is_empty());
    }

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
