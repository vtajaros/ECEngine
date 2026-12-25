use chrono::{Duration, Local};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sm2Result {
    pub interval: i64,
    pub repetitions: i64,
    pub ease_factor: f64,
}

/// Exact port of `src/lib/sm2.ts` `calculateSM2`.
/// `quality`: 1 = Again, 2 = Hard, 3 = Good, 4 = Easy.
pub fn calculate_sm2(
    quality: i64,
    repetitions: i64,
    previous_interval: i64,
    previous_ease_factor: f64,
) -> Sm2Result {
    let q = quality as f64;
    let mut ease_factor = previous_ease_factor + (0.1 - (5.0 - q) * (0.08 + (5.0 - q) * 0.02));
    if ease_factor < 1.3 {
        ease_factor = 1.3;
    }

    let (interval, next_repetitions) = if quality == 1 {
        (1, 0)
    } else if quality == 2 {
        (
            ((previous_interval as f64) * 0.8).round().max(1.0) as i64,
            repetitions,
        )
    } else {
        let next_iv = if repetitions == 0 {
            1
        } else if repetitions == 1 {
            6
        } else {
            ((previous_interval as f64) * ease_factor).round() as i64
        };
        (next_iv, repetitions + 1)
    };

    if quality == 4 {
        ease_factor = (ease_factor + 0.15).min(4.0);
    }

    Sm2Result {
        interval,
        repetitions: next_repetitions,
        ease_factor,
    }
}

pub fn next_review_date_str(interval_days: i64) -> String {
    (Local::now().date_naive() + Duration::days(interval_days))
        .format("%Y-%m-%d")
        .to_string()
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
}
