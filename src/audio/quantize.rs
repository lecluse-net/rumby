pub(super) struct Quantizer {
    padding: i64,
    noise: Option<u64>,
}

impl Quantizer {
    pub(super) fn new(input_bits: u16, output_bits: u16) -> Self {
        Self {
            padding: (1_i64 << (32 - output_bits)) - 1,
            noise: (input_bits > output_bits).then(|| {
                getrandom::u64()
                    .ok()
                    .filter(|seed| *seed != 0)
                    .unwrap_or(0x9e37_79b9_7f4a_7c15)
            }),
        }
    }

    pub(super) fn sample(&mut self, sample: i32) -> i32 {
        let sample = i64::from(sample);
        let Some(state) = &mut self.noise else {
            return (sample & !self.padding) as i32;
        };

        // The difference of two uniform draws gives triangular dither of one LSB peak.
        let dither = uniform(state, self.padding) - uniform(state, self.padding);
        let rounded = (sample + dither + (self.padding + 1) / 2) & !self.padding;
        rounded.clamp(i64::from(i32::MIN), i64::from(i32::MAX) & !self.padding) as i32
    }
}

fn uniform(state: &mut u64, mask: i64) -> i64 {
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    ((state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as i64) & mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_pcm_and_full_width_output_preserve_every_valid_bit() {
        let mut native = Quantizer::new(24, 24);
        let mut wide = Quantizer::new(32, 32);
        for sample in [i32::MIN, -65536, -256, 0, 256, 65536, i32::MAX & !255] {
            assert_eq!(native.sample(sample), sample);
            assert_eq!(wide.sample(sample | 0x31), sample | 0x31);
        }
    }

    #[test]
    fn reducing_to_24_bits_dithers_and_zeros_padding_without_overflow() {
        let mut quantizer = Quantizer {
            padding: 255,
            noise: Some(1),
        };
        let mut counts = [0_i32; 3];
        for _ in 0..4096 {
            let sample = quantizer.sample(0);
            counts[(sample / 256 + 1) as usize] += 1;
            assert!(matches!(
                quantizer.sample(i32::MIN),
                i32::MIN | -2_147_483_392
            ));
            assert!(matches!(
                quantizer.sample(i32::MAX),
                2_147_483_136 | 2_147_483_392
            ));
        }
        assert!(counts[0] > 300 && counts[2] > 300);
        assert!((counts[0] - counts[2]).abs() < 130);
    }
}
