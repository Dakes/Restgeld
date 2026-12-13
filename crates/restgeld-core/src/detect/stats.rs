//! Small integer statistics on cent amounts (magnitudes), and the confidence formula (D3).

use super::key::KeyStrength;

/// Median of cent values; the mean of the two middle values (rounded down) for even counts.
pub(crate) fn median(values: &[i64]) -> i64 {
    assert!(!values.is_empty(), "median of nothing");
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 { sorted[mid] } else { (sorted[mid - 1] + sorted[mid]).div_euclid(2) }
}

/// Mean rounded half away from zero to whole cents.
pub(crate) fn mean(values: &[i64]) -> i64 {
    assert!(!values.is_empty(), "mean of nothing");
    let sum: i128 = values.iter().map(|&v| i128::from(v)).sum();
    let n = values.len() as i128;
    let rounded = if sum >= 0 { (2 * sum + n) / (2 * n) } else { -((-2 * sum + n) / (2 * n)) };
    rounded as i64
}

/// Nearest-rank percentile (`p` in 1..=100) of the values.
pub(crate) fn percentile(values: &[i64], p: usize) -> i64 {
    assert!(!values.is_empty(), "percentile of nothing");
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = (p * sorted.len()).div_ceil(100).max(1);
    sorted[rank - 1]
}

/// Coefficient of variation (population standard deviation / mean); 0 for a zero mean.
pub(crate) fn coefficient_of_variation(values: &[i64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let n = values.len() as f64;
    let mean = values.iter().map(|&v| v as f64).sum::<f64>() / n;
    if mean == 0.0 {
        return 0.0;
    }
    let variance = values.iter().map(|&v| (v as f64 - mean).powi(2)).sum::<f64>() / n;
    variance.sqrt() / mean.abs()
}

/// All values within 5 % of each other: `(max − min) · 100 ≤ 5 · min`.
pub(crate) fn within_five_percent(values: &[i64]) -> bool {
    match (values.iter().min(), values.iter().max()) {
        (Some(&min), Some(&max)) => (max - min) * 100 <= 5 * min,
        _ => true,
    }
}

/// Confidence weights (design D3). Tuning changes these constants and the pinned test values.
pub mod weights {
    pub const KEY_MANDATE: f64 = 1.0;
    pub const KEY_IBAN: f64 = 0.9;
    pub const KEY_NAME: f64 = 0.75;
    pub const REGULARITY: f64 = 0.40;
    pub const AMOUNT: f64 = 0.30;
    pub const COUNT: f64 = 0.30;
    /// Occurrences beyond this many (n − 1) add no confidence.
    pub const COUNT_SATURATION: f64 = 5.0;
    /// Highest score of a series that does not meet the certain rule.
    pub const MAX_UNCERTAIN: u8 = 99;
}

impl KeyStrength {
    /// Factor K of the confidence formula.
    pub fn factor(self) -> f64 {
        match self {
            KeyStrength::Mandate => weights::KEY_MANDATE,
            KeyStrength::Iban => weights::KEY_IBAN,
            KeyStrength::Name => weights::KEY_NAME,
        }
    }
}

/// `round(100 · K · (0.40·R + 0.30·A + 0.30·C))`, capped at 99 unless `certain` (then 100).
/// `regularity` is R, `cv` the coefficient of variation behind A = 1 − min(1, cv), `count` the n
/// behind C = min(1, (n − 1) / 5).
pub fn confidence(key: KeyStrength, regularity: f64, cv: f64, count: usize, certain: bool) -> u8 {
    if certain {
        return 100;
    }
    let a = 1.0 - cv.min(1.0);
    let c = ((count.saturating_sub(1)) as f64 / weights::COUNT_SATURATION).min(1.0);
    let r = regularity.clamp(0.0, 1.0);
    let score = 100.0 * key.factor() * (weights::REGULARITY * r + weights::AMOUNT * a + weights::COUNT * c);
    (score.round().clamp(0.0, 100.0) as u8).min(weights::MAX_UNCERTAIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_statistics() {
        assert_eq!(median(&[5, 1, 3]), 3);
        assert_eq!(median(&[1, 2, 3, 4]), 2);
        assert_eq!(mean(&[1, 2]), 2, "1.5 rounds up");
        assert_eq!(mean(&[-1, -2]), -2);
        assert_eq!(percentile(&[10, 20, 30, 40, 50], 80), 40);
        assert_eq!(percentile(&[10, 20, 30, 40, 50], 20), 10);
        assert_eq!(percentile(&[7], 80), 7);
        assert!(within_five_percent(&[345_000, 362_000]));
        assert!(!within_five_percent(&[100, 106]));
        assert!(coefficient_of_variation(&[5, 5, 5]).abs() < 1e-12);
    }

    #[test]
    fn pinned_confidence_scores() {
        // Tuning the weights must update these on purpose.
        assert_eq!(confidence(KeyStrength::Mandate, 1.0, 0.0, 12, false), 99, "capped below 100");
        assert_eq!(confidence(KeyStrength::Mandate, 1.0, 0.0, 12, true), 100);
        assert_eq!(confidence(KeyStrength::Iban, 1.0, 0.0, 6, false), 90);
        assert_eq!(confidence(KeyStrength::Name, 1.0, 0.0, 4, false), 66);
        assert_eq!(confidence(KeyStrength::Name, 0.5, 0.1, 4, false), 49);
        assert_eq!(confidence(KeyStrength::Mandate, 10.0 / 11.0, 0.0, 12, false), 96);
    }
}
