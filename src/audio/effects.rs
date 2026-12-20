use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Gain {
    #[default]
    Off,
    Track,
    Album,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Effects {
    pub gain: Gain,
    pub enabled: bool,
    pub bands: [i8; 10],
}

pub(crate) const BANDS: [u32; 10] = [31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

impl Effects {
    pub(super) fn filters(&self, rate: u32) -> Vec<String> {
        let mut filters = Vec::new();
        if self.gain != Gain::Off {
            let mode = if self.gain == Gain::Track {
                "track"
            } else {
                "album"
            };
            filters.push(format!(
                "volume=precision=double:replaygain={mode}:replaygain_noclip=1"
            ));
        }
        if self.enabled {
            let bands = BANDS
                .into_iter()
                .zip(self.bands)
                .filter(|(hz, gain)| *hz * 2 < rate && *gain != 0)
                .map(|(hz, gain)| (hz, gain.clamp(-12, 12)));
            let boost = bands
                .clone()
                .map(|(_, gain)| gain)
                .max()
                .unwrap_or_default();
            if boost > 0 {
                filters.push(format!("volume=-{boost}dB:precision=double"))
            }
            for (hz, gain) in bands {
                filters.push(format!("equalizer=f={hz}:t=o:w=1:g={gain}:precision=f64"));
            }
        }
        filters
    }
}

#[test]
fn bypass_headroom_and_nyquist() {
    let mut fx = Effects::default();
    assert!(fx.filters(44100).is_empty());
    fx.enabled = true;
    fx.bands[3] = 6;
    fx.bands[9] = 12;
    fx.gain = Gain::Album;
    let chain = fx.filters(22050);
    assert_eq!(chain.len(), 3);
    assert!(chain[0].contains("replaygain=album"));
    assert!(chain[1].contains("-6dB"));
    assert!(chain[2].contains("f=250"));
}
