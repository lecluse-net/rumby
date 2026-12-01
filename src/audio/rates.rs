const STANDARD_RATES: [u32; 22] = [
    5512, 6000, 8000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 64_000,
    88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 705_600, 768_000, 1_411_200, 1_536_000,
];

pub(super) fn highest_supported_rate(
    extra: impl IntoIterator<Item = u32>,
    mut supports: impl FnMut(u32) -> bool,
) -> Option<u32> {
    candidate_rates(extra)
        .into_iter()
        .find(|&rate| supports(rate))
}

pub(super) fn candidate_rates(extra: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut rates = Vec::from(STANDARD_RATES);
    rates.extend(
        extra
            .into_iter()
            .filter(|&rate| (1..=i32::MAX as u32 / 3).contains(&rate)),
    );
    rates.sort_unstable_by(|a, b| b.cmp(a));
    rates.dedup();
    rates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_the_highest_supported_rate_on_different_devices() {
        for supported in [
            vec![44_100, 48_000],
            vec![44_100, 96_000],
            vec![44_100, 192_000],
            vec![48_000, 384_000],
            vec![48_000, 768_000],
        ] {
            assert_eq!(
                highest_supported_rate([], |rate| supported.contains(&rate)),
                supported.last().copied()
            );
        }
        assert_eq!(highest_supported_rate([], |_| false), None);
    }

    #[test]
    fn checks_advertised_custom_rates_and_ignores_invalid_boundaries() {
        let mut probed = Vec::new();
        let rate = highest_supported_rate([0, u32::MAX, 501_000, 500_000, 501_000], |rate| {
            probed.push(rate);
            rate == 500_000
        });
        assert_eq!(rate, Some(500_000));
        assert_eq!(&probed[probed.len() - 2..], &[501_000, 500_000]);
        assert!(!probed.contains(&u32::MAX));
    }
}
