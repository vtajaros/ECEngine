//! Pure-Rust Gauntlet game mechanics: par-time estimate, speed/streak/lives scoring,
//! Elo updates, and rank tiers (ported from `src/lib/gauntlet.ts`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GauntletMode {
    Survival,
    Timed,
}

impl GauntletMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Survival => "survival",
            Self::Timed => "timed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GauntletOutcome {
    Correct,
    Wrong,
    Skipped,
    Timeout,
}

impl GauntletOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Correct => "correct",
            Self::Wrong => "wrong",
            Self::Skipped => "skipped",
            Self::Timeout => "timeout",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GauntletRank {
    pub name: &'static str,
    pub min_elo: i64,
    pub next_elo: Option<i64>,
    pub color_hex: u32,
    pub description: &'static str,
}

/// Official Electron Gauntlet 6-tier Elo ladder (`src/lib/gauntlet.ts`).
pub const GAUNTLET_RANKS: &[GauntletRank] = &[
    GauntletRank {
        name: "INSULATOR",
        min_elo: 500,
        next_elo: Some(850),
        color_hex: 0x00FF41_FF,
        description: "Foundational state. Early calibration phase with reduced wrong penalties.",
    },
    GauntletRank {
        name: "SEMICONDUCTOR",
        min_elo: 850,
        next_elo: Some(1200),
        color_hex: 0xFACC15_FF,
        description: "Transitional state. Controlled conduction emerging with developing consistency.",
    },
    GauntletRank {
        name: "CONDUCTOR",
        min_elo: 1200,
        next_elo: Some(1500),
        color_hex: 0xC084FC_FF,
        description: "Free-flowing charge. Strong baseline competency across core engineering topics.",
    },
    GauntletRank {
        name: "COPPER",
        min_elo: 1500,
        next_elo: Some(1800),
        color_hex: 0xF97316_FF,
        description: "High conductivity. Rapid pattern recognition and solid recall under pressure.",
    },
    GauntletRank {
        name: "SILVER",
        min_elo: 1800,
        next_elo: Some(2000),
        color_hex: 0xE2E8F0_FF,
        description: "Superior connectivity. Elite board exam readiness and sustained accuracy.",
    },
    GauntletRank {
        name: "SUPERCONDUCTOR",
        min_elo: 2000,
        next_elo: None,
        color_hex: 0x38BDF8_FF,
        description: "Zero resistance. Pinnacle arena mastery, high speed, and board-topnotcher precision.",
    },
];

pub fn rank_for_elo(elo: f64) -> GauntletRank {
    if elo < 850.0 {
        GAUNTLET_RANKS[0]
    } else if elo < 1200.0 {
        GAUNTLET_RANKS[1]
    } else if elo < 1500.0 {
        GAUNTLET_RANKS[2]
    } else if elo < 1800.0 {
        GAUNTLET_RANKS[3]
    } else if elo < 2000.0 {
        GAUNTLET_RANKS[4]
    } else {
        GAUNTLET_RANKS[5]
    }
}

pub fn next_rank_for_elo(elo: f64) -> Option<GauntletRank> {
    let cur = rank_for_elo(elo);
    let idx = GAUNTLET_RANKS.iter().position(|r| r.name == cur.name)?;
    GAUNTLET_RANKS.get(idx + 1).copied()
}

pub fn estimate_par_ms(question: &str, choices: &[String], has_image: bool) -> i64 {
    let stem_len = question.chars().count() as f64;
    let choices_len: f64 = choices.iter().map(|c| c.chars().count() as f64).sum();
    let numeric_count = choices
        .iter()
        .filter(|c| {
            c.trim_start()
                .chars()
                .next()
                .map(|ch| ch.is_ascii_digit() || matches!(ch, '-' | '+' | '$' | '\\' | '('))
                .unwrap_or(false)
        })
        .count();
    let numeric_bonus = if !choices.is_empty() && numeric_count >= (choices.len() / 2).max(2) {
        8.0
    } else {
        0.0
    };
    let img_bonus = if has_image { 3.0 } else { 0.0 };
    let sec = 3.0 + 0.025 * stem_len + 0.012 * choices_len + numeric_bonus + img_bonus;
    (sec * 1000.0).clamp(4000.0, 45000.0).round() as i64
}

pub fn difficulty_weight(par_ms: i64) -> f64 {
    (par_ms as f64 / 6000.0).clamp(0.8, 1.3)
}

pub fn speed_multiplier(time_ms: i64, par_ms: i64) -> f64 {
    let r = time_ms as f64 / par_ms.max(1) as f64;
    (2.0 - r).clamp(0.5, 1.5)
}

pub fn survival_difficulty_multiplier(per_question_sec: i64, lives: i64) -> (f64, f64) {
    let time_m = if per_question_sec <= 0 {
        0.08
    } else if per_question_sec <= 20 {
        1.25
    } else if per_question_sec <= 30 {
        1.0
    } else if per_question_sec <= 45 {
        0.85
    } else if per_question_sec <= 60 {
        0.70
    } else if per_question_sec <= 120 {
        0.50
    } else {
        0.40
    };
    let lives_m = if lives == 0 {
        0.5
    } else if lives <= 3 {
        1.1
    } else if lives <= 5 {
        1.0
    } else {
        0.75
    };
    (time_m * lives_m, time_m)
}

#[derive(Debug, Clone, Copy)]
pub struct ScoreDelta {
    pub points: i64,
    pub streak_after: i64,
    pub streak_bonus: i64,
    pub fast_wrong: bool,
    pub earned_life: bool,
    pub earned_skip: bool,
    pub new_elo: f64,
    pub elo_delta: f64,
}

#[allow(clippy::too_many_arguments)]
pub fn score_gauntlet_answer(
    outcome: GauntletOutcome,
    time_ms: i64,
    par_ms: i64,
    streak_before: i64,
    total_correct_after: i64,
    player_elo: f64,
    answered_count: i64,
    score_mult: f64,
    elo_mult: f64,
) -> ScoreDelta {
    let weight = difficulty_weight(par_ms);
    let speed = speed_multiplier(time_ms, par_ms);
    let speed_norm = (speed - 0.5).clamp(0.0, 1.0);
    let card_elo = player_elo + (weight - 1.0) * 400.0;
    let expected = 1.0 / (1.0 + 10.0_f64.powf((card_elo - player_elo) / 400.0));
    let k = if answered_count < 25 { 50.0 } else { 40.0 } * elo_mult;

    match outcome {
        GauntletOutcome::Correct => {
            let streak_after = streak_before + 1;
            let streak_mult = (1.0 + (streak_after - 1) as f64 * 0.1).min(1.5);
            let streak_bonus = if streak_after > 0 && streak_after % 5 == 0 {
                50
            } else {
                0
            };
            let pts = (100.0 * weight * speed * streak_mult * score_mult).round() as i64
                + streak_bonus;
            let s_val = 0.7 + 0.3 * speed_norm;
            let delta = (k * (s_val - expected)).max(1.0);
            let earned_life = (streak_after > 0 && streak_after % 10 == 0)
                || (total_correct_after > 0 && total_correct_after % 20 == 0);
            let earned_skip = streak_after > 0 && streak_after % 20 == 0;
            ScoreDelta {
                points: pts,
                streak_after,
                streak_bonus,
                fast_wrong: false,
                earned_life,
                earned_skip,
                new_elo: (player_elo + delta).max(100.0),
                elo_delta: delta,
            }
        }
        GauntletOutcome::Wrong | GauntletOutcome::Timeout => {
            let fast_wrong = outcome == GauntletOutcome::Wrong && (time_ms as f64) < (par_ms as f64 * 0.25);
            let fw_mult = if fast_wrong { 1.5 } else { 1.0 };
            let ins_mult = if player_elo < 850.0 { 0.5 } else { 1.0 };
            let pts = -(50.0 * (2.0 - weight) * fw_mult * ins_mult).round() as i64;
            let delta = k * (0.0 - expected) * fw_mult * ins_mult;
            ScoreDelta {
                points: pts,
                streak_after: 0,
                streak_bonus: 0,
                fast_wrong,
                earned_life: false,
                earned_skip: false,
                new_elo: (player_elo + delta).max(100.0),
                elo_delta: delta,
            }
        }
        GauntletOutcome::Skipped => ScoreDelta {
            points: 0,
            streak_after: streak_before,
            streak_bonus: 0,
            fast_wrong: false,
            earned_life: false,
            earned_skip: false,
            new_elo: player_elo,
            elo_delta: 0.0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoring_and_elo_behave_consistently() {
        let par = estimate_par_ms("Compute R_eq", &["10".into(), "20".into(), "30".into(), "40".into()], false);
        assert!((4000..=45000).contains(&par));

        let d = score_gauntlet_answer(GauntletOutcome::Correct, 4000, par, 9, 10, 1000.0, 10, 1.0, 1.0);
        assert!(d.points > 100);
        assert_eq!(d.streak_after, 10);
        assert_eq!(d.streak_bonus, 50);
        assert!(d.earned_life);
        assert!(d.new_elo > 1000.0);

        let w = score_gauntlet_answer(GauntletOutcome::Wrong, 500, par, 5, 10, 1000.0, 10, 1.0, 1.0);
        assert!(w.points < 0);
        assert!(w.fast_wrong);
        assert_eq!(w.streak_after, 0);
        assert!(w.new_elo < 1000.0);
    }
}
