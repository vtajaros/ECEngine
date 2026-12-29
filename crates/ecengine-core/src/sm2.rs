use chrono::{Duration, Local};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sm2Result {
    pub interval: i64,
    pub repetitions: i64,
    pub ease_factor: f64,
}

const MAX_SM2_INTERVAL_DAYS: i64 = 36_500;

/// Exact port of `src/lib/sm2.ts` `calculateSM2`, hardened against overflow and non-finite inputs.
/// `quality`: 1 = Again, 2 = Hard, 3 = Good, 4 = Easy.
pub fn calculate_sm2(
    quality: i64,
    repetitions: i64,
    previous_interval: i64,
    previous_ease_factor: f64,
) -> Sm2Result {
    let quality = quality.clamp(1, 4);
    let repetitions = repetitions.max(0);
    let previous_interval = previous_interval.clamp(1, MAX_SM2_INTERVAL_DAYS);
    let prev_ef = if previous_ease_factor.is_finite() {
        previous_ease_factor.clamp(1.3, 4.0)
    } else {
        2.5
    };

    let q = quality as f64;
    let mut ease_factor = prev_ef + (0.1 - (5.0 - q) * (0.08 + (5.0 - q) * 0.02));
    if !ease_factor.is_finite() || ease_factor < 1.3 {
        ease_factor = 1.3;
    }

    let (interval, next_repetitions) = if quality == 1 {
        (1, 0)
    } else if quality == 2 {
        (
            ((previous_interval as f64) * 0.8)
                .round()
                .clamp(1.0, MAX_SM2_INTERVAL_DAYS as f64) as i64,
            repetitions,
        )
    } else {
        let next_iv = if repetitions == 0 {
            1
        } else if repetitions == 1 {
            6
        } else {
            ((previous_interval as f64) * ease_factor)
                .round()
                .clamp(1.0, MAX_SM2_INTERVAL_DAYS as f64) as i64
        };
        (next_iv, repetitions.saturating_add(1))
    };

    if quality == 4 {
        ease_factor = (ease_factor + 0.15).min(4.0);
    }

    Sm2Result {
        interval: interval.clamp(1, MAX_SM2_INTERVAL_DAYS),
        repetitions: next_repetitions,
        ease_factor,
    }
}

pub fn next_review_date_str(interval_days: i64) -> String {
    let clamped = interval_days.clamp(1, MAX_SM2_INTERVAL_DAYS);
    let today = Local::now().date_naive();
    let next = Duration::try_days(clamped)
        .and_then(|d| today.checked_add_signed(d))
        .unwrap_or(today);
    next.format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sm2_matches_ts_formula() {
        let r_again = calculate_sm2(1, 3, 15, 2.5);
        assert_eq!(r_again.repetitions, 0);
        assert_eq!(r_again.interval, 1);

        let r_hard = calculate_sm2(2, 3, 10, 2.5);
        assert_eq!(r_hard.repetitions, 3);
        assert_eq!(r_hard.interval, 8);

        let r_good0 = calculate_sm2(3, 0, 1, 2.5);
        assert_eq!(r_good0.repetitions, 1);
        assert_eq!(r_good0.interval, 1);

        let r_good1 = calculate_sm2(3, 1, 1, 2.5);
        assert_eq!(r_good1.repetitions, 2);
        assert_eq!(r_good1.interval, 6);

        let r_easy = calculate_sm2(4, 2, 6, 2.5);
        assert_eq!(r_easy.repetitions, 3);
        assert!(r_easy.ease_factor > 2.6);
    }

    #[test]
    fn sm2_handles_extreme_intervals_nan_and_invalid_quality() {
        // Repeated Easy reviews cap safely at 36_500 days and never panic on date formatting
        let mut ivl = 1;
        let mut reps = 0;
        let mut ef = 2.5;
        for _ in 0..25 {
            let r = calculate_sm2(4, reps, ivl, ef);
            ivl = r.interval;
            reps = r.repetitions;
            ef = r.ease_factor;
            assert!(ivl <= MAX_SM2_INTERVAL_DAYS);
            let _ = next_review_date_str(ivl);
        }
        assert_eq!(ivl, MAX_SM2_INTERVAL_DAYS);
        assert_eq!(next_review_date_str(i64::MAX).len(), 10);

        // NaN / Inf ease factor sanitized cleanly
        let r_nan = calculate_sm2(3, 2, 10, f64::NAN);
        assert!(r_nan.ease_factor.is_finite());
        assert!(r_nan.interval >= 1);

        // quality <= 0 clamped to 1 (Again)
        let r_zero = calculate_sm2(0, 5, 30, 2.5);
        assert_eq!(r_zero.repetitions, 0);
        assert_eq!(r_zero.interval, 1);
    }
}
