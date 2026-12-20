use std::io::{self, Write};

// Per-channel RMS, ordered as left/right pairs of [bass, treble].
pub(super) type Bands = [[f64; 2]; 2];

pub(super) fn levels([left, right]: [f64; 2], [[bl, tl], [br, tr]]: Bands) {
    // Preserve the combined bands for the existing rhythm detector.
    let rms = |l: f64, r: f64| ((l * l + r * r) * 0.5).sqrt();
    let bass = rms(bl, br);
    let treble = rms(tl, tr);
    println!("@levels {left:.2} {right:.2} {bass:.5} {treble:.5} {bl:.5} {tl:.5} {br:.5} {tr:.5}");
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
                filters: [[0.0; 2]; 2],
                coefficients: [150.0, 4000.0]
                    .map(|hz| 1.0 - (-std::f64::consts::TAU * hz / f64::from(rate.max(1))).exp()),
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

struct PcmMeter {
    partial: Vec<u8>,
    used: usize,
    stereo: bool,
    sample_bytes: usize,
    window: u32,
    frames: u32,
    squares: [f64; 2],
    bands: Bands,
    filters: [[f64; 2]; 2],
    coefficients: [f64; 2],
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
        for (sum, sample) in self.squares.iter_mut().zip(samples) {
            *sum += sample * sample;
        }
        // Keep stereo energy even when the channels are out of phase.
        for (([low, smooth], [bass, treble]), sample) in
            self.filters.iter_mut().zip(&mut self.bands).zip(samples)
        {
            *low += self.coefficients[0] * (sample - *low);
            *smooth += self.coefficients[1] * (sample - *smooth);
            *bass += *low * *low;
            *treble += (sample - *smooth).powi(2);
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
            report(dbfs, bands);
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
    fn light_bands_separate_bass_and_treble() {
        let measure = |hz: f64| {
            let mut bands = [0.0; 2];
            let mut sink = MeteredSink::new(io::sink(), 48000, 1, 2, |_, values| {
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
    fn simultaneous_low_left_and_high_right_remain_separate() {
        let mut bands = [[0.; 2]; 2];
        let mut sink = MeteredSink::new(io::sink(), 48000, 2, 2, |_, v| bands = v);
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
