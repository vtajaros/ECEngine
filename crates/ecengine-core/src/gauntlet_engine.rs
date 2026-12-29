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

/// Rebalanced 7-tier Gauntlet Elo ladder with smooth progressive gaps
/// (200 -> 250 -> 300 -> 350 -> 400 -> 400 -> Apex 2400+).
pub const GAUNTLET_RANKS: &[GauntletRank] = &[
    GauntletRank {
        name: "INSULATOR",
        min_elo: 500,
        next_elo: Some(700),
        color_hex: 0x00FF41_FF,
        description: "Foundational state. Early calibration phase with forgiving wrong penalties.",
    },
    GauntletRank {
        name: "SEMICONDUCTOR",
        min_elo: 700,
        next_elo: Some(950),
        color_hex: 0xFACC15_FF,
        description: "Transitional state. Controlled conduction emerging with developing consistency.",
    },
    GauntletRank {
        name: "CONDUCTOR",
        min_elo: 950,
        next_elo: Some(1250),
        color_hex: 0xC084FC_FF,
        description: "Free-flowing charge. Solid baseline competency across core topics.",
    },
    GauntletRank {
        name: "COPPER",
        min_elo: 1250,
        next_elo: Some(1600),
        color_hex: 0xF97316_FF,
        description: "High conductivity. Rapid pattern recognition and reliable recall under pressure.",
    },
    GauntletRank {
        name: "SILVER",
        min_elo: 1600,
        next_elo: Some(2000),
        color_hex: 0xE2E8F0_FF,
        description: "Superior connectivity. Elite board exam readiness and sustained accuracy.",
    },
    GauntletRank {
        name: "SUPERCONDUCTOR",
        min_elo: 2000,
        next_elo: Some(2400),
        color_hex: 0x38BDF8_FF,
        description: "Zero resistance. High-speed arena mastery and top-tier precision.",
    },
    GauntletRank {
        name: "QUANTUM",
        min_elo: 2400,
        next_elo: None,
        color_hex: 0xE879F9_FF,
        description: "Apex state. Board-topnotcher mastery demanding relentless speed and accuracy.",
    },
];

pub fn rank_for_elo(elo: f64) -> GauntletRank {
    if !elo.is_finite() || elo < 700.0 {
        GAUNTLET_RANKS[0]
    } else if elo < 950.0 {
        GAUNTLET_RANKS[1]
    } else if elo < 1250.0 {
        GAUNTLET_RANKS[2]
    } else if elo < 1600.0 {
        GAUNTLET_RANKS[3]
    } else if elo < 2000.0 {
        GAUNTLET_RANKS[4]
    } else if elo < 2400.0 {
        GAUNTLET_RANKS[5]
    } else {
        GAUNTLET_RANKS[6]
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
    let lives_m = if lives <= 0 {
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
    let player_elo = if player_elo.is_finite() {
        player_elo.max(100.0)
    } else {
        500.0
    };
    let score_mult = if score_mult.is_finite() {
        score_mult.max(0.0)
    } else {
        1.0
    };
    let elo_mult = if elo_mult.is_finite() {
        elo_mult.max(0.0)
    } else {
        1.0
    };
    let streak_before = streak_before.max(0);
    let weight = difficulty_weight(par_ms);
    let speed = speed_multiplier(time_ms, par_ms);
    let speed_norm = (speed - 0.5).clamp(0.0, 1.0);
    // Progressive rank-scaled curve:
    // - Insulator/Semiconductor (<950): ~55% break-even, forgiving wrong penalty
    // - Conductor/Copper (950..1600): ~60% break-even, steady climb
    // - Silver (1600..2000): ~68% break-even, tighter K
    // - Superconductor/Quantum (2000+): ~75% break-even, apex precision
    let (base_k, rank_expected_shift, wrong_rank_mult) = if player_elo < 950.0 {
        (if answered_count < 25 { 48.0 } else { 42.0 }, -0.08, 0.72)
    } else if player_elo < 1600.0 {
        (36.0, -0.02, 0.85)
    } else if player_elo < 2000.0 {
        (30.0, 0.08, 1.0)
    } else {
        (24.0, 0.16, 1.15)
    };
    let card_elo = player_elo + (weight - 1.0) * 320.0;
    let expected = (1.0 / (1.0 + 10.0_f64.powf((card_elo - player_elo) / 400.0)) + rank_expected_shift)
        .clamp(0.22, 0.82);
    let k = base_k * elo_mult;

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
            let s_val = 0.78 + 0.22 * speed_norm;
            let streak_elo_bonus = if streak_after >= 3 {
                ((streak_after - 2).min(5) as f64) * 0.6 * elo_mult
            } else {
                0.0
            };
            let delta = if elo_mult <= 0.0 {
                0.0
            } else {
                (k * (s_val - expected) + streak_elo_bonus).max(1.5 * elo_mult)
            };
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
            let fw_mult = if fast_wrong { 1.25 } else { 1.0 };
            let pts = -(50.0 * (2.0 - weight) * fw_mult * wrong_rank_mult).round() as i64;
            let delta = k * (0.0 - expected) * fw_mult * wrong_rank_mult;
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

        // Verify 7-tier ladder including QUANTUM at 2400+
        assert_eq!(GAUNTLET_RANKS.len(), 7);
        assert_eq!(rank_for_elo(500.0).name, "INSULATOR");
        assert_eq!(rank_for_elo(700.0).name, "SEMICONDUCTOR");
        assert_eq!(rank_for_elo(950.0).name, "CONDUCTOR");
        assert_eq!(rank_for_elo(1250.0).name, "COPPER");
        assert_eq!(rank_for_elo(1600.0).name, "SILVER");
        assert_eq!(rank_for_elo(2000.0).name, "SUPERCONDUCTOR");
        assert_eq!(rank_for_elo(2400.0).name, "QUANTUM");
        assert!(next_rank_for_elo(2400.0).is_none());

        // Progressive rank scaling: early rank gains more / loses less than apex rank
        let early_c = score_gauntlet_answer(GauntletOutcome::Correct, 6000, 10000, 0, 1, 600.0, 5, 1.0, 1.0);
        let apex_c = score_gauntlet_answer(GauntletOutcome::Correct, 6000, 10000, 0, 1, 2200.0, 50, 1.0, 1.0);
        assert!(early_c.elo_delta > apex_c.elo_delta);
        let early_w = score_gauntlet_answer(GauntletOutcome::Wrong, 6000, 10000, 0, 1, 600.0, 5, 1.0, 1.0);
        let apex_w = score_gauntlet_answer(GauntletOutcome::Wrong, 6000, 10000, 0, 1, 2200.0, 50, 1.0, 1.0);
        assert!(early_w.elo_delta.abs() < apex_w.elo_delta.abs());
    }
}
