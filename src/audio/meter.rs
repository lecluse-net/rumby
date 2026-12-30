use super::SPECTRUM_BANDS;
use std::io::{self, Write};

// Per-channel RMS, ordered as left/right pairs of [bass, treble].
pub(super) type Bands = ([[f64; 2]; 2], [f64; SPECTRUM_BANDS]);

pub(super) fn levels([left, right]: [f64; 2], ([[bl, tl], [br, tr]], spectrum): Bands) {
    // Preserve the combined bands for the existing rhythm detector.
    let rms = |l: f64, r: f64| ((l * l + r * r) * 0.5).sqrt();
    let bass = rms(bl, br);
    let treble = rms(tl, tr);
    let mut out = io::stdout().lock();
    write!(
        out,
        "@levels {left:.2} {right:.2} {bass:.5} {treble:.5} {bl:.5} {tl:.5} {br:.5} {tr:.5}"
    )
    .unwrap();
    for rms in spectrum {
        write!(out, " {rms:.5}").unwrap();
    }
    writeln!(out).unwrap();
}

pub(super) struct MeteredSink<W, F> {
    sink: W,
    report: F,
    meter: PcmMeter,
}

impl<W, F: FnMut([f64; 2], Bands)> MeteredSink<W, F> {
    pub(super) fn new(sink: W, rate: u32, channels: u8, sample_bytes: u8, report: F) -> Self {
        Self {
            sink,
            report,
            meter: PcmMeter {
                partial: vec![0; usize::from(channels) * usize::from(sample_bytes)],
                used: 0,
                stereo: channels > 1,
                sample_bytes: usize::from(sample_bytes),
                window: (rate / 100).max(1), // 10 ms of audio per RMS reading.
                frames: 0,
                squares: [0.0; 2],
                bands: [[0.0; 2]; 2],
                spectrum: std::array::from_fn(|i| BandPass::new(rate, i)),
                low: [[0.5411961, 1.306563].map(|q| LowPass::new(rate, q)); 2],
                smooth: [0.; 2],
                treble_alpha: 1.0 - (-std::f64::consts::TAU * 4000. / f64::from(rate.max(1))).exp(),
            },
        }
    }
}

impl<W: Write, F: FnMut([f64; 2], Bands)> Write for MeteredSink<W, F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.sink.write(bytes)?;
        self.meter.observe(&bytes[..written], &mut self.report);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.sink.flush()
    }
}

// Two second-order sections form a fourth-order Butterworth at 125 Hz.
// The old single pole passed enough cymbal energy to trigger the kick detector.
// These filters only see the meter's copy of the output samples.
#[derive(Clone, Copy)]
struct LowPass {
    b: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl LowPass {
    fn new(rate: u32, q: f64) -> Self {
        let k = (std::f64::consts::PI * (125. / f64::from(rate.max(1))).min(0.45)).tan();
        let norm = 1. / (1. + k / q + k * k);
        Self {
            b: k * k * norm,
            a1: 2. * (k * k - 1.) * norm,
            a2: (1. - k / q + k * k) * norm,
            z1: 0.,
            z2: 0.,
        }
    }

    fn sample(&mut self, input: f64) -> f64 {
        let x = self.b * input;
        let y = x + self.z1;
        self.z1 = 2. * x - self.a1 * y + self.z2;
        self.z2 = x - self.a2 * y;
        y
    }
}

// Constant-Q biquads, half an octave apart. Sum channel energies after
// filtering so panning and opposite phases cannot move or cancel a band.
struct BandPass {
    b: f64,
    a1: f64,
    a2: f64,
    z1: [f64; 2],
    z2: [f64; 2],
    energy: f64,
}

impl BandPass {
    fn new(rate: u32, index: usize) -> Self {
        let hz = 40. * 2_f64.powf(index as f64 / 2.);
        let normalized = hz / f64::from(rate.max(1));
        let omega = std::f64::consts::TAU * normalized.min(0.49);
        let alpha = omega.sin() / (2. * 2.9);
        let norm = 1. / (1. + alpha);
        Self {
            b: if normalized < 0.5 { alpha * norm } else { 0. },
            a1: -2. * omega.cos() * norm,
            a2: (1. - alpha) * norm,
            z1: [0.; 2],
            z2: [0.; 2],
            energy: 0.,
        }
    }

    fn accumulate(&mut self, samples: [f64; 2]) {
        for (i, sample) in samples.into_iter().enumerate() {
            let x = self.b * sample;
            let y = x + self.z1[i];
            self.z1[i] = self.z2[i] - self.a1 * y;
            self.z2[i] = -x - self.a2 * y;
            self.energy += y * y;
        }
    }
}

struct PcmMeter {
    partial: Vec<u8>,
    used: usize,
    stereo: bool,
    sample_bytes: usize,
    window: u32,
    frames: u32,
    squares: [f64; 2],
    bands: [[f64; 2]; 2],
    spectrum: [BandPass; SPECTRUM_BANDS],
    low: [[LowPass; 2]; 2],
    smooth: [f64; 2],
    treble_alpha: f64,
}

impl PcmMeter {
    fn observe(&mut self, mut bytes: &[u8], report: &mut impl FnMut([f64; 2], Bands)) {
        let frame_size = self.partial.len();
        if self.used != 0 {
            let count = bytes.len().min(frame_size - self.used);
            self.partial[self.used..self.used + count].copy_from_slice(&bytes[..count]);
            self.used += count;
            if self.used < frame_size {
                return;
            }
            let samples = self.samples(&self.partial);
            self.accumulate(samples, report);
            bytes = &bytes[count..];
        }

        let frames = bytes.chunks_exact(frame_size);
        let tail = frames.remainder();
        for frame in frames {
            self.accumulate(self.samples(frame), report);
        }
        self.partial[..tail.len()].copy_from_slice(tail);
        self.used = tail.len();
    }

    fn samples(&self, frame: &[u8]) -> [f64; 2] {
        let mut pair = [0.0; 2];
        for (sample, out) in frame.chunks_exact(self.sample_bytes).zip(&mut pair) {
            *out = if self.sample_bytes == 2 {
                f64::from(i16::from_ne_bytes(sample.try_into().unwrap())) / 32_768.0
            } else {
                f64::from(i32::from_ne_bytes(sample.try_into().unwrap())) / 2_147_483_648.0
            };
        }
        if !self.stereo {
            pair[1] = pair[0];
        }
        pair
    }

    fn accumulate(&mut self, samples: [f64; 2], report: &mut impl FnMut([f64; 2], Bands)) {
        // Keep stereo energy even when the channels are out of phase.
        for (i, sample) in samples.into_iter().enumerate() {
            self.squares[i] += sample * sample;
            let [first, second] = &mut self.low[i];
            let bass = second.sample(first.sample(sample));
            self.smooth[i] += self.treble_alpha * (sample - self.smooth[i]);
            self.bands[i][0] += bass * bass;
            self.bands[i][1] += (sample - self.smooth[i]).powi(2);
        }
        for filter in &mut self.spectrum {
            filter.accumulate(samples);
        }
        self.frames += 1;
        if self.frames == self.window {
            let dbfs = self.squares.map(|square| {
                let mean = square / f64::from(self.frames);
                10.0 * mean.max(1e-9).log10()
            });
            let bands = self
                .bands
                .map(|channel| channel.map(|sum| (sum / f64::from(self.frames)).sqrt()));
            let spectrum = self.spectrum.each_mut().map(|filter| {
                (std::mem::take(&mut filter.energy) / (2. * f64::from(self.frames))).sqrt()
            });
            report(dbfs, (bands, spectrum));
            self.bands = [[0.0; 2]; 2];
            self.frames = 0;
            self.squares = [0.0; 2];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectrum_tracks_frequency_even_in_opposite_phase() {
        for (hz, expected) in [(40., 0), (160., 4), (640., 8), (2560., 12), (10240., 16)] {
            let mut spectrum = [0.; SPECTRUM_BANDS];
            let mut sink =
                MeteredSink::new(io::sink(), 48000, 2, 2, |_, (_, bands)| spectrum = bands);
            for i in 0..9600 {
                let sample =
                    ((std::f64::consts::TAU * hz * i as f64 / 48000.).sin() * 16000.) as i16;
                sink.write_all(&sample.to_ne_bytes()).unwrap();
                sink.write_all(&(-sample).to_ne_bytes()).unwrap();
            }
            assert!(spectrum[expected] > 0.25);
            assert_eq!(
                (0..SPECTRUM_BANDS).max_by(|&a, &b| spectrum[a].total_cmp(&spectrum[b])),
                Some(expected)
            );
        }
    }

    #[test]
    fn light_bands_separate_bass_and_treble() {
        let measure = |hz: f64| {
            let mut bands = [0.0; 2];
            let mut sink = MeteredSink::new(io::sink(), 48000, 1, 2, |_, (values, _)| {
                assert_eq!(values[0], values[1]);
                bands = values[0]
            });
            for i in 0..4800 {
                let wave = (std::f64::consts::TAU * hz * i as f64 / 48000.0).sin();
                sink.write_all(&((wave * 16000.0) as i16).to_ne_bytes())
                    .unwrap();
            }
            bands
        };
        let low = measure(60.0);
        let high = measure(8000.0);
        assert!(low[0] > high[0] * 10.0 && high[1] > low[1] * 10.0);
    }

    #[test]
    fn loud_treble_attacks_stay_below_the_bass_trigger() {
        for rate in [44_100, 48_000, 96_000] {
            let mut windows = Vec::new();
            let mut sink = MeteredSink::new(io::sink(), rate, 2, 2, |_, (v, _)| windows.push(v));
            for i in 0..rate / 5 {
                let t = f64::from(i) / f64::from(rate);
                let phase = std::f64::consts::TAU * t;
                let high = if (i * 100 / rate) % 4 < 2 {
                    0.8 * (4000. * phase).sin()
                } else {
                    0.
                };
                // Identical treble on both sides, with a much quieter
                // low-frequency test signal on the right channel only.
                for sample in [high, high + 0.08 * (60. * phase).sin()] {
                    sink.write_all(&((sample * 32767.) as i16).to_ne_bytes())
                        .unwrap();
                }
            }
            assert!(windows.iter().any(|v| v[0][1] > 0.25));
            for [[left, _], [right, _]] in windows {
                assert!(left < 0.010, "{rate} Hz, treble leakage {left}");
                assert!(right > 0.025, "{rate} Hz, bass level {right}");
            }
        }
    }

    #[test]
    fn simultaneous_low_left_and_high_right_remain_separate() {
        let mut bands = [[0.; 2]; 2];
        let mut sink = MeteredSink::new(io::sink(), 48000, 2, 2, |_, (v, _)| bands = v);
        for i in 0..4800 {
            for hz in [60., 8000.] {
                let angle = std::f64::consts::TAU * hz * i as f64 / 48000.;
                sink.write_all(&((angle.sin() * 16000.) as i16).to_ne_bytes())
                    .unwrap();
            }
        }
        let [[bl, tl], [br, tr]] = bands;
        assert!(bl > br * 10. && tr > tl * 10.);
    }

    #[test]
    fn meters_forward_pcm_unchanged_and_keep_stereo_frames_across_writes() {
        let pcm: Vec<_> = [16_384i16, -8_192, -16_384, 8_192]
            .into_iter()
            .flat_map(i16::to_ne_bytes)
            .collect();
        let mut output = Vec::new();
        let mut levels = Vec::new();
        let mut sink = MeteredSink::new(&mut output, 200, 2, 2, |pair, _| levels.push(pair));
        for chunk in pcm.chunks(3) {
            sink.write_all(chunk).unwrap();
        }
        assert_eq!(output, pcm);
        assert_eq!(levels.len(), 1);
        assert!((levels[0][0] + 6.02).abs() < 0.01);
        assert!((levels[0][1] + 12.04).abs() < 0.01);
    }

    #[test]
    fn thirty_two_bit_mono_uses_the_same_level_on_both_meters() {
        let mut levels = Vec::new();
        let mut sink = MeteredSink::new(io::sink(), 100, 1, 4, |pair, _| levels.push(pair));
        sink.write_all(&i32::MIN.to_ne_bytes()).unwrap();
        sink.write_all(&0i32.to_ne_bytes()).unwrap();
        assert_eq!(levels, [[0.0, 0.0], [-90.0, -90.0]]);
    }

    #[test]
    fn reports_a_ten_millisecond_attack_without_averaging_it_with_later_silence() {
        let mut levels = Vec::new();
        let mut sink = MeteredSink::new(io::sink(), 48_000, 1, 2, |pair, _| levels.push(pair));
        let attack = i16::MIN.to_ne_bytes().repeat(480);
        sink.write_all(&attack).unwrap();
        sink.write_all(&[0; 960]).unwrap();
        assert_eq!(levels, [[0.0, 0.0], [-90.0, -90.0]]);
    }
}
