//! How sure a count makes a suggestion: one function for every layer that offers what the project "usually" writes.
//!
//! The layers count sightings (what followed these words, what this call usually takes, what comes after this statement)
//! and offer the leader when it holds a large enough share. The share alone says nothing about **how much** was seen:
//! 3 out of 3 and 300 out of 300 are both 1.0, and the first is three coincidences as often as it is a habit. The replay
//! (`flc_quality`) showed it: the layers with few sightings per key were the ones drawing confident wrong lines.
//!
//! [`confidence`] turns `(share, count)` into the **Wilson lower bound** of the share — what the share is at least, with
//! the uncertainty a small count carries — with z = 1, 3/3 → 0.75, 10/10 → 0.91, 30/30 → 0.97, 8/10 → 0.66. The layers keep
//! their own gates on the raw share (whether there is a habit at all); this only decides how much the habit is trusted,
//! which is what the editor's threshold compares.
//!
//! **z = 0.6** by default, chosen on the replay (`flc_quality`, written in order, four projects, with the locality boost and the
//! per-line refusals): at the editor's default threshold of 90% the wrong ghosts fell from 5.3 to 1.3 per 100 lines for a quarter
//! fewer characters saved. A stronger bound silenced too much at that threshold, and the threshold is shared with the model, whose
//! confidence is not a count. The strength is process-wide so the harness can compare it with the raw share on one build.

use std::sync::atomic::{AtomicU32, Ordering};

/// `z` × 100; 0 = the raw share. See [`set_strength`].
static Z_CENTI: AtomicU32 = AtomicU32::new(60);

/// How strongly a small count is distrusted: `z` of the Wilson bound (0.6 by default); `0.0` gives back the raw share.
pub fn set_strength(z: f32) {
    Z_CENTI.store((z.max(0.0) * 100.0).round() as u32, Ordering::Relaxed);
}

/// The confidence a layer reports for a leader that holds `share` of the sightings and was seen `count` times.
pub fn confidence(share: f32, count: u32) -> f32 {
    let z = Z_CENTI.load(Ordering::Relaxed) as f32 / 100.0;
    if z == 0.0 || count == 0 || share <= 0.0 {
        return share;
    }
    // the total the share was taken over; never below the count, whatever rounding the share went through
    let n = (count as f32 / share).round().max(count as f32);
    let p = count as f32 / n;
    let z2 = z * z;
    let centre = p + z2 / (2.0 * n);
    let margin = z * ((p * (1.0 - p) + z2 / (4.0 * n)) / n).sqrt();
    ((centre - margin) / (1.0 + z2 / n)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_count_is_trusted_less_than_a_large_one_with_the_same_share() {
        set_strength(1.0);
        let few = confidence(1.0, 3);
        let many = confidence(1.0, 30);
        assert!(few < many, "{few} {many}");
        assert!((few - 0.75).abs() < 0.01, "{few}");
        assert!(many > 0.96 && many < 1.0, "{many}");
    }

    #[test]
    fn the_bound_never_exceeds_the_share() {
        set_strength(1.0);
        for (share, count) in [(0.5, 2), (0.8, 8), (0.66, 4), (1.0, 1)] {
            assert!(confidence(share, count) <= share + 1e-6);
        }
    }
}
