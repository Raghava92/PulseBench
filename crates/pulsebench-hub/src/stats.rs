//! Summary statistics. Raw samples are always published next to these; no
//! sample is ever dropped.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Summary {
    pub n: usize,
    pub min: f64,
    pub p50: f64,
    pub p95: Option<f64>,
    /// `None` means N/A: too few samples for the percentile to mean anything.
    pub p99: Option<f64>,
    pub max: f64,
    pub method: &'static str,
}

/// Nearest-rank percentile of an ascending slice.
fn nearest_rank(sorted: &[f64], percentile: f64) -> f64 {
    let rank = (percentile / 100.0 * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// `None` for an empty sample. p95 needs 20 samples and p99 needs 100.
pub fn summarize(samples: &[f64]) -> Option<Summary> {
    if samples.is_empty() {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    Some(Summary {
        n: sorted.len(),
        min: sorted[0],
        p50: nearest_rank(&sorted, 50.0),
        p95: (sorted.len() >= 20).then(|| nearest_rank(&sorted, 95.0)),
        p99: (sorted.len() >= 100).then(|| nearest_rank(&sorted, 99.0)),
        max: sorted[sorted.len() - 1],
        method: "nearest-rank, no outlier removal",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_samples_mark_tail_percentiles_not_available() {
        let s = summarize(&[3.0, 1.0, 2.0]).unwrap();
        assert_eq!((s.n, s.min, s.p50, s.max), (3, 1.0, 2.0, 3.0));
        assert_eq!((s.p95, s.p99), (None, None));
        assert!(summarize(&[]).is_none());
    }

    #[test]
    fn nearest_rank_on_one_to_hundred() {
        let samples: Vec<f64> = (1..=100).map(f64::from).collect();
        let s = summarize(&samples).unwrap();
        assert_eq!((s.p50, s.p95, s.p99), (50.0, Some(95.0), Some(99.0)));
    }
}
