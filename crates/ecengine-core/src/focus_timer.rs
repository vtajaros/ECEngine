//! Cross-platform, pure-Rust Focus Timer & Pomodoro engine for ECEngine.
//!
//! Brings Tether's practical study-review workflow (Classic & Progressive Pomodoro,
//! quick countdown timers, natural-language quick command bar, and daily focus stats)
//! natively into ECEngine with zero OS daemons or external crate dependencies.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PomoMode {
    #[default]
    Classic,
    Progressive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomoPhase {
    Idle,
    Focus,
    /// Progressive mode reached a chunk boundary below the soft cap (`10m`, `20m`, ...).
    Checkpoint,
    /// Progressive mode reached or exceeded the soft cap (`30m`).
    SoftCap,
    Break,
}

/// Persisted Pomodoro settings and today's focus stats (stored in `ui_state.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusTimerPersisted {
    #[serde(default)]
    pub mode: PomoMode,
    #[serde(default = "default_classic_work_mins")]
    pub classic_work_mins: u32,
    #[serde(default = "default_classic_break_mins")]
    pub classic_break_mins: u32,
    #[serde(default = "default_prog_chunk_mins")]
    pub prog_chunk_mins: u32,
    #[serde(default = "default_prog_cap_mins")]
    pub prog_cap_mins: u32,
    #[serde(default = "default_prog_break_mins")]
    pub prog_break_mins: u32,
    #[serde(default)]
    pub stats_day: String,
    #[serde(default)]
    pub completed_pomos_today: u32,
    #[serde(default)]
    pub focus_seconds_today: u64,
}

fn default_classic_work_mins() -> u32 {
    25
}
fn default_classic_break_mins() -> u32 {
    5
}
fn default_prog_chunk_mins() -> u32 {
    10
}
fn default_prog_cap_mins() -> u32 {
    30
}
fn default_prog_break_mins() -> u32 {
    5
}

impl Default for FocusTimerPersisted {
    fn default() -> Self {
        Self {
            mode: PomoMode::Classic,
            classic_work_mins: default_classic_work_mins(),
            classic_break_mins: default_classic_break_mins(),
            prog_chunk_mins: default_prog_chunk_mins(),
            prog_cap_mins: default_prog_cap_mins(),
            prog_break_mins: default_prog_break_mins(),
            stats_day: String::new(),
            completed_pomos_today: 0,
            focus_seconds_today: 0,
        }
    }
}

/// Events emitted on a 1-second tick so the UI can play audio chimes, auto-open the
/// drawer, or persist daily stats.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FocusTickEvents {
    pub pomo_chime: bool,
    pub timer_alarm: bool,
    pub auto_open_drawer: bool,
    pub stats_changed: bool,
    pub alert_message: Option<String>,
}

/// A single countdown timer in the Timers tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountdownTimer {
    pub id: u64,
    pub label: String,
    pub total_secs: u64,
    pub remaining_secs: u64,
    pub running: bool,
    pub ringing: bool,
    pub overdue_secs: u64,
}

impl CountdownTimer {
    pub fn progress_fraction(&self) -> f32 {
        if self.total_secs == 0 {
            return 1.0;
        }
        let elapsed = self.total_secs.saturating_sub(self.remaining_secs);
        (elapsed as f32 / self.total_secs as f32).clamp(0.0, 1.0)
    }
}

/// In-memory runtime state for both the Pomodoro engine and concurrent quick timers.
#[derive(Debug, Clone)]
pub struct FocusEngine {
    pub prefs: FocusTimerPersisted,
    pub phase: PomoPhase,
    pub running: bool,
    pub phase_total_secs: u64,
    pub remaining_secs: u64,
    /// Cumulative focus seconds spent in the current Progressive session.
    pub prog_session_focus_secs: u64,
    /// Number of Classic focus cycles completed in the current streak.
    pub cycle_count: u32,
    pub timers: Vec<CountdownTimer>,
    next_timer_id: u64,
}

impl FocusEngine {
    pub fn from_persisted(mut prefs: FocusTimerPersisted, today: &str) -> Self {
        if prefs.stats_day != today {
            prefs.stats_day = today.to_string();
            prefs.completed_pomos_today = 0;
            prefs.focus_seconds_today = 0;
        }
        let initial_secs = match prefs.mode {
            PomoMode::Classic => (prefs.classic_work_mins.max(1) as u64) * 60,
            PomoMode::Progressive => (prefs.prog_chunk_mins.max(1) as u64) * 60,
        };
        Self {
            prefs,
            phase: PomoPhase::Idle,
            running: false,
            phase_total_secs: initial_secs,
            remaining_secs: initial_secs,
            prog_session_focus_secs: 0,
            cycle_count: 0,
            timers: Vec::new(),
            next_timer_id: 1,
        }
    }

    pub fn ensure_today(&mut self, today: &str) -> bool {
        if self.prefs.stats_day != today {
            self.prefs.stats_day = today.to_string();
            self.prefs.completed_pomos_today = 0;
            self.prefs.focus_seconds_today = 0;
            return true;
        }
        false
    }

    pub fn set_mode(&mut self, mode: PomoMode) {
        if self.prefs.mode == mode && self.phase == PomoPhase::Idle {
            return;
        }
        self.prefs.mode = mode;
        self.reset_pomo();
    }

    pub fn adjust_classic_work(&mut self, delta_mins: i32) {
        let next = (self.prefs.classic_work_mins as i32 + delta_mins).clamp(5, 180) as u32;
        self.prefs.classic_work_mins = next;
        if self.prefs.mode == PomoMode::Classic && self.phase == PomoPhase::Idle {
            let secs = (next as u64) * 60;
            self.phase_total_secs = secs;
            self.remaining_secs = secs;
        }
    }

    pub fn adjust_classic_break(&mut self, delta_mins: i32) {
        let next = (self.prefs.classic_break_mins as i32 + delta_mins).clamp(1, 60) as u32;
        self.prefs.classic_break_mins = next;
    }

    pub fn adjust_prog_chunk(&mut self, delta_mins: i32) {
        let next = (self.prefs.prog_chunk_mins as i32 + delta_mins).clamp(5, 60) as u32;
        self.prefs.prog_chunk_mins = next;
        if self.prefs.prog_cap_mins < next {
            self.prefs.prog_cap_mins = next;
        }
        if self.prefs.mode == PomoMode::Progressive && self.phase == PomoPhase::Idle {
            let secs = (next as u64) * 60;
            self.phase_total_secs = secs;
            self.remaining_secs = secs;
        }
    }

    pub fn adjust_prog_cap(&mut self, delta_mins: i32) {
        let min_cap = self.prefs.prog_chunk_mins.max(5) as i32;
        let next = (self.prefs.prog_cap_mins as i32 + delta_mins).clamp(min_cap, 180) as u32;
        self.prefs.prog_cap_mins = next;
    }

    pub fn adjust_prog_break(&mut self, delta_mins: i32) {
        let next = (self.prefs.prog_break_mins as i32 + delta_mins).clamp(1, 60) as u32;
        self.prefs.prog_break_mins = next;
    }

    pub fn start_or_toggle_pomo(&mut self) {
        match self.phase {
            PomoPhase::Idle => {
                let secs = match self.prefs.mode {
                    PomoMode::Classic => (self.prefs.classic_work_mins.max(1) as u64) * 60,
                    PomoMode::Progressive => (self.prefs.prog_chunk_mins.max(1) as u64) * 60,
                };
                self.phase = PomoPhase::Focus;
                self.phase_total_secs = secs;
                self.remaining_secs = secs;
                self.prog_session_focus_secs = 0;
                self.running = true;
            }
            PomoPhase::Focus | PomoPhase::Break => {
                self.running = !self.running;
            }
            PomoPhase::Checkpoint => {
                self.continue_progressive_chunk();
            }
            PomoPhase::SoftCap => {
                self.start_break();
            }
        }
    }

    pub fn continue_progressive_chunk(&mut self) {
        let secs = (self.prefs.prog_chunk_mins.max(1) as u64) * 60;
        self.phase = PomoPhase::Focus;
        self.phase_total_secs = secs;
        self.remaining_secs = secs;
        self.running = true;
    }

    pub fn start_break(&mut self) {
        let break_mins = match self.prefs.mode {
            PomoMode::Classic => self.prefs.classic_break_mins.max(1),
            PomoMode::Progressive => self.prefs.prog_break_mins.max(1),
        };
        let secs = (break_mins as u64) * 60;
        self.phase = PomoPhase::Break;
        self.phase_total_secs = secs;
        self.remaining_secs = secs;
        self.prog_session_focus_secs = 0;
        self.running = true;
    }

    pub fn reset_pomo(&mut self) {
        self.phase = PomoPhase::Idle;
        self.running = false;
        self.prog_session_focus_secs = 0;
        let secs = match self.prefs.mode {
            PomoMode::Classic => (self.prefs.classic_work_mins.max(1) as u64) * 60,
            PomoMode::Progressive => (self.prefs.prog_chunk_mins.max(1) as u64) * 60,
        };
        self.phase_total_secs = secs;
        self.remaining_secs = secs;
    }

    pub fn skip_phase(&mut self) {
        match self.phase {
            PomoPhase::Focus | PomoPhase::Checkpoint | PomoPhase::SoftCap => {
                self.start_break();
            }
            PomoPhase::Break | PomoPhase::Idle => {
                self.reset_pomo();
                self.start_or_toggle_pomo();
            }
        }
    }

    pub fn pomo_progress_fraction(&self) -> f32 {
        if self.phase == PomoPhase::Idle || self.phase_total_secs == 0 {
            return 0.0;
        }
        if matches!(self.phase, PomoPhase::Checkpoint | PomoPhase::SoftCap) {
            return 1.0;
        }
        let elapsed = self.phase_total_secs.saturating_sub(self.remaining_secs);
        (elapsed as f32 / self.phase_total_secs as f32).clamp(0.0, 1.0)
    }

    pub fn add_timer(&mut self, duration_secs: u64, label: impl Into<String>) -> u64 {
        let secs = duration_secs.max(1);
        let id = self.next_timer_id;
        self.next_timer_id += 1;
        let lbl = label.into();
        let clean_label = if lbl.trim().is_empty() {
            format!("Timer {}", format_duration_compact(secs))
        } else {
            lbl.trim().to_string()
        };
        self.timers.insert(
            0,
            CountdownTimer {
                id,
                label: clean_label,
                total_secs: secs,
                remaining_secs: secs,
                running: true,
                ringing: false,
                overdue_secs: 0,
            },
        );
        id
    }

    pub fn toggle_timer(&mut self, id: u64) {
        if let Some(t) = self.timers.iter_mut().find(|t| t.id == id) {
            if t.ringing {
                t.ringing = false;
                t.running = false;
            } else {
                t.running = !t.running;
            }
        }
    }

    pub fn adjust_timer(&mut self, id: u64, delta_secs: i64) {
        if let Some(t) = self.timers.iter_mut().find(|t| t.id == id) {
            if t.ringing {
                return;
            }
            let next = (t.remaining_secs as i64 + delta_secs).max(5) as u64;
            t.remaining_secs = next;
            if next > t.total_secs {
                t.total_secs = next;
            }
        }
    }

    pub fn reset_timer(&mut self, id: u64) {
        if let Some(t) = self.timers.iter_mut().find(|t| t.id == id) {
            t.remaining_secs = t.total_secs;
            t.running = false;
            t.ringing = false;
            t.overdue_secs = 0;
        }
    }

    pub fn dismiss_or_remove_timer(&mut self, id: u64) {
        self.timers.retain(|t| t.id != id);
    }

    pub fn dismiss_all_ringing(&mut self) -> bool {
        let had_ringing = self.timers.iter().any(|t| t.ringing);
        self.timers.retain(|t| !t.ringing);
        had_ringing
    }

    pub fn has_active_activity(&self) -> bool {
        self.running
            || matches!(self.phase, PomoPhase::Checkpoint | PomoPhase::SoftCap)
            || self.timers.iter().any(|t| t.running || t.ringing)
    }

    pub fn has_ringing_or_checkpoint(&self) -> bool {
        matches!(self.phase, PomoPhase::Checkpoint | PomoPhase::SoftCap)
            || self.timers.iter().any(|t| t.ringing)
    }

    /// Returns a compact status badge for the left sidebar dock when any timer/Pomodoro is active.
    /// `(countdown_text, phase_tag, tone)` where tone is `"focus" | "break" | "alert" | "timer"`.
    pub fn sidebar_status(&self) -> Option<(String, String, &'static str)> {
        if let Some(ringing) = self.timers.iter().find(|t| t.ringing) {
            return Some((
                format!("+{}", format_mm_ss(ringing.overdue_secs)),
                "DONE!".to_string(),
                "alert",
            ));
        }
        match self.phase {
            PomoPhase::Checkpoint => {
                let mins = self.prog_session_focus_secs / 60;
                return Some((format!("{mins}m"), "CHECKPOINT".to_string(), "alert"));
            }
            PomoPhase::SoftCap => {
                let mins = self.prog_session_focus_secs / 60;
                return Some((format!("{mins}m"), "SOFT CAP".to_string(), "alert"));
            }
            PomoPhase::Focus if self.running => {
                return Some((
                    format_mm_ss(self.remaining_secs),
                    "FOCUS".to_string(),
                    "focus",
                ));
            }
            PomoPhase::Break if self.running => {
                return Some((
                    format_mm_ss(self.remaining_secs),
                    "BREAK".to_string(),
                    "break",
                ));
            }
            _ => {}
        }
        if let Some(next_timer) = self
            .timers
            .iter()
            .filter(|t| t.running)
            .min_by_key(|t| t.remaining_secs)
        {
            return Some((
                format_mm_ss(next_timer.remaining_secs),
                "TIMER".to_string(),
                "timer",
            ));
        }
        if self.phase == PomoPhase::Focus || self.phase == PomoPhase::Break {
            return Some((
                format_mm_ss(self.remaining_secs),
                "PAUSED".to_string(),
                "timer",
            ));
        }
        None
    }

    /// Advances all running timers & Pomodoro by 1 second.
    pub fn tick_one_sec(&mut self, today: &str) -> FocusTickEvents {
        let mut ev = FocusTickEvents::default();
        if self.ensure_today(today) {
            ev.stats_changed = true;
        }

        // 1. Pomodoro tick
        if self.running && matches!(self.phase, PomoPhase::Focus | PomoPhase::Break) {
            if self.phase == PomoPhase::Focus {
                self.prefs.focus_seconds_today += 1;
                if self.prefs.mode == PomoMode::Progressive {
                    self.prog_session_focus_secs += 1;
                }
                if self.prefs.focus_seconds_today.is_multiple_of(30) {
                    ev.stats_changed = true;
                }
            }

            if self.remaining_secs > 1 {
                self.remaining_secs -= 1;
            } else {
                self.remaining_secs = 0;
                match self.phase {
                    PomoPhase::Focus => {
                        self.prefs.completed_pomos_today += 1;
                        self.cycle_count += 1;
                        ev.stats_changed = true;
                        ev.pomo_chime = true;
                        ev.auto_open_drawer = true;

                        match self.prefs.mode {
                            PomoMode::Classic => {
                                ev.alert_message = Some(format!(
                                    "Focus block complete! Starting {}m break.",
                                    self.prefs.classic_break_mins
                                ));
                                self.start_break();
                            }
                            PomoMode::Progressive => {
                                self.running = false;
                                let cap_secs = (self.prefs.prog_cap_mins.max(1) as u64) * 60;
                                if self.prog_session_focus_secs >= cap_secs {
                                    self.phase = PomoPhase::SoftCap;
                                    ev.alert_message = Some(format!(
                                        "Progressive soft cap reached ({}m) — take a break or override +{}m.",
                                        self.prog_session_focus_secs / 60,
                                        self.prefs.prog_chunk_mins
                                    ));
                                } else {
                                    self.phase = PomoPhase::Checkpoint;
                                    ev.alert_message = Some(format!(
                                        "Progressive checkpoint ({}m) — continue +{}m or take a break.",
                                        self.prog_session_focus_secs / 60,
                                        self.prefs.prog_chunk_mins
                                    ));
                                }
                            }
                        }
                    }
                    PomoPhase::Break => {
                        self.running = false;
                        self.reset_pomo();
                        ev.pomo_chime = true;
                        ev.auto_open_drawer = true;
                        ev.alert_message =
                            Some("Break finished — ready for your next focus block.".to_string());
                    }
                    _ => {}
                }
            }
        }

        // 2. Quick countdown timers tick
        for t in &mut self.timers {
            if t.ringing {
                t.overdue_secs += 1;
            } else if t.running {
                if t.remaining_secs > 1 {
                    t.remaining_secs -= 1;
                } else {
                    t.remaining_secs = 0;
                    t.running = false;
                    t.ringing = true;
                    t.overdue_secs = 0;
                    ev.timer_alarm = true;
                    ev.auto_open_drawer = true;
                    ev.alert_message = Some(format!("Timer finished: {}", t.label));
                }
            }
        }

        ev
    }

    /// Executes a parsed quick command (from the Tether-style bottom command bar).
    pub fn execute_quick_command(&mut self, cmd: QuickCommand) -> String {
        match cmd {
            QuickCommand::Timer { secs, label } => {
                let lbl = if label.is_empty() {
                    format!("Timer {}", format_duration_compact(secs))
                } else {
                    label
                };
                self.add_timer(secs, lbl.clone());
                format!("Started {lbl} ({})", format_duration_compact(secs))
            }
            QuickCommand::PomoClassic { work_mins, break_mins } => {
                self.prefs.mode = PomoMode::Classic;
                self.prefs.classic_work_mins = work_mins.clamp(1, 180);
                self.prefs.classic_break_mins = break_mins.clamp(1, 60);
                self.reset_pomo();
                self.start_or_toggle_pomo();
                format!(
                    "Started Classic Pomodoro ({}m / {}m)",
                    self.prefs.classic_work_mins, self.prefs.classic_break_mins
                )
            }
            QuickCommand::PomoProgressive {
                chunk_mins,
                cap_mins,
                break_mins,
            } => {
                self.prefs.mode = PomoMode::Progressive;
                let chunk = chunk_mins.clamp(1, 60);
                let cap = cap_mins.clamp(chunk, 180);
                let brk = break_mins.clamp(1, 60);
                self.prefs.prog_chunk_mins = chunk;
                self.prefs.prog_cap_mins = cap;
                self.prefs.prog_break_mins = brk;
                self.reset_pomo();
                self.start_or_toggle_pomo();
                format!("Started Progressive Pomodoro ({chunk}m → {cap}m / {brk}m)")
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickCommand {
    Timer {
        secs: u64,
        label: String,
    },
    PomoClassic {
        work_mins: u32,
        break_mins: u32,
    },
    PomoProgressive {
        chunk_mins: u32,
        cap_mins: u32,
        break_mins: u32,
    },
}

impl QuickCommand {
    pub fn preview_label(&self) -> String {
        match self {
            Self::Timer { secs, label } => {
                if label.is_empty() {
                    format!("Timer · {}", format_duration_compact(*secs))
                } else {
                    format!("Timer · {} · {label}", format_duration_compact(*secs))
                }
            }
            Self::PomoClassic {
                work_mins,
                break_mins,
            } => format!("Classic Pomo · {work_mins}m focus / {break_mins}m break"),
            Self::PomoProgressive {
                chunk_mins,
                cap_mins,
                break_mins,
            } => format!("Progressive Pomo · {chunk_mins}m → {cap_mins}m / {break_mins}m break"),
        }
    }
}

/// Deterministic Tether-inspired quick-command parser:
/// - `25m`, `5s`, `1h30m`, `1m30s`, `15m math drill`, `timer 10m break`
/// - `pomo`, `pomo 25/5`, `pomo 50/10`, `pomo prog`, `pomo prog 10/30/5`
pub fn parse_quick_command(raw: &str) -> std::result::Result<QuickCommand, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a duration (e.g. 25m, 1h30m math, pomo 50/10)".into());
    }

    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let first_lower = tokens[0].to_ascii_lowercase();

    // Pomodoro commands
    if first_lower == "pomo" || first_lower == "pomodoro" {
        if tokens.len() == 1 {
            return Ok(QuickCommand::PomoClassic {
                work_mins: 25,
                break_mins: 5,
            });
        }
        let second_lower = tokens[1].to_ascii_lowercase();
        if second_lower == "prog" || second_lower == "progressive" {
            if let Some(spec) = tokens.get(2) {
                let parts: Vec<u32> = spec
                    .split('/')
                    .filter_map(|p| p.parse::<u32>().ok())
                    .collect();
                if parts.len() == 3 && parts.iter().all(|&n| n > 0) {
                    return Ok(QuickCommand::PomoProgressive {
                        chunk_mins: parts[0],
                        cap_mins: parts[1],
                        break_mins: parts[2],
                    });
                }
                return Err("Use format: pomo prog 10/30/5".into());
            }
            return Ok(QuickCommand::PomoProgressive {
                chunk_mins: 10,
                cap_mins: 30,
                break_mins: 5,
            });
        }
        if let Some((w, b)) = tokens[1].split_once('/') {
            let work = w
                .parse::<u32>()
                .map_err(|_| "Invalid Pomodoro work minutes".to_string())?;
            let brk = b
                .parse::<u32>()
                .map_err(|_| "Invalid Pomodoro break minutes".to_string())?;
            if work == 0 || brk == 0 {
                return Err("Pomodoro durations must be > 0".into());
            }
            return Ok(QuickCommand::PomoClassic {
                work_mins: work,
                break_mins: brk,
            });
        }
        if let Ok(work) = tokens[1].parse::<u32>() {
            if work > 0 {
                return Ok(QuickCommand::PomoClassic {
                    work_mins: work,
                    break_mins: 5,
                });
            }
        }
        return Err("Use: pomo 25/5 or pomo prog 10/30/5".into());
    }

    // Optional leading "timer" / "in" keyword
    let start_idx = if first_lower == "timer" || first_lower == "t" || first_lower == "in" {
        1
    } else {
        0
    };
    if start_idx >= tokens.len() {
        return Err("Specify a duration after 'timer' (e.g. timer 15m)".into());
    }

    // Consume one or more consecutive duration tokens (e.g. `1h 30m` or `1m30s` or `5 min`)
    let mut total_secs: u64 = 0;
    let mut idx = start_idx;
    while idx < tokens.len() {
        if let Some(secs) = parse_compound_duration_token(tokens[idx]) {
            total_secs = total_secs.saturating_add(secs);
            idx += 1;
            continue;
        }
        // Check pair like `10 min`, `5 sec`, `2 hr`
        if idx + 1 < tokens.len() {
            if let (Ok(num), Some(mult)) = (
                tokens[idx].parse::<u64>(),
                parse_unit_word(tokens[idx + 1]),
            ) {
                total_secs = total_secs.saturating_add(num.saturating_mul(mult));
                idx += 2;
                continue;
            }
        }
        break;
    }

    if total_secs == 0 {
        return Err("Could not parse duration (try 25m, 1h30m, 45s, pomo 50/10)".into());
    }

    let label = tokens[idx..].join(" ");
    Ok(QuickCommand::Timer {
        secs: total_secs,
        label,
    })
}

fn parse_unit_word(w: &str) -> Option<u64> {
    match w.to_ascii_lowercase().as_str() {
        "s" | "sec" | "secs" | "second" | "seconds" => Some(1),
        "m" | "min" | "mins" | "minute" | "minutes" => Some(60),
        "h" | "hr" | "hrs" | "hour" | "hours" => Some(3600),
        _ => None,
    }
}

/// Parses compound duration tokens like `5s`, `25m`, `1h30m`, `1m5s`, `1h30m20s`.
fn parse_compound_duration_token(tok: &str) -> Option<u64> {
    let bytes = tok.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_digit() {
        return None;
    }
    let mut i = 0;
    let mut total: u64 = 0;
    let mut parsed_any = false;
    while i < bytes.len() {
        let num_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == num_start || i >= bytes.len() {
            return None;
        }
        let num: u64 = tok[num_start..i].parse().ok()?;
        let unit_start = i;
        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let mult = parse_unit_word(&tok[unit_start..i])?;
        total = total.saturating_add(num.saturating_mul(mult));
        parsed_any = true;
    }
    if parsed_any && total > 0 {
        Some(total)
    } else {
        None
    }
}

pub fn format_mm_ss(total_secs: u64) -> String {
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn format_duration_compact(total_secs: u64) -> String {
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if h > 0 && m > 0 {
        format!("{h}h {m}m")
    } else if h > 0 {
        format!("{h}h")
    } else if m > 0 && s > 0 {
        format!("{m}m {s}s")
    } else if m > 0 {
        format!("{m}m")
    } else {
        format!("{s}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_command_parser_handles_timers_and_pomodoros() {
        assert_eq!(
            parse_quick_command("25m math drill").unwrap(),
            QuickCommand::Timer {
                secs: 1500,
                label: "math drill".into()
            }
        );
        assert_eq!(
            parse_quick_command("1h30m20s mock").unwrap(),
            QuickCommand::Timer {
                secs: 5420,
                label: "mock".into()
            }
        );
        assert_eq!(
            parse_quick_command("timer 10 min tea").unwrap(),
            QuickCommand::Timer {
                secs: 600,
                label: "tea".into()
            }
        );
        assert_eq!(
            parse_quick_command("pomo 50/10").unwrap(),
            QuickCommand::PomoClassic {
                work_mins: 50,
                break_mins: 10
            }
        );
        assert_eq!(
            parse_quick_command("pomo prog 10/30/5").unwrap(),
            QuickCommand::PomoProgressive {
                chunk_mins: 10,
                cap_mins: 30,
                break_mins: 5
            }
        );
        assert!(parse_quick_command("nonsense").is_err());
    }

    #[test]
    fn progressive_pomodoro_hits_checkpoint_then_soft_cap() {
        let prefs = FocusTimerPersisted {
            mode: PomoMode::Progressive,
            prog_chunk_mins: 1, // 60s chunks
            prog_cap_mins: 2,   // 120s soft cap
            ..Default::default()
        };
        let mut engine = FocusEngine::from_persisted(prefs, "2026-12-27");
        engine.start_or_toggle_pomo();

        // Advance 60 seconds -> Checkpoint (not SoftCap yet)
        let mut last_ev = FocusTickEvents::default();
        for _ in 0..60 {
            last_ev = engine.tick_one_sec("2026-12-27");
        }
        assert_eq!(engine.phase, PomoPhase::Checkpoint);
        assert!(!engine.running);
        assert!(last_ev.pomo_chime);
        assert!(last_ev.auto_open_drawer);
        assert_eq!(engine.prefs.completed_pomos_today, 1);

        // Continue another 60 seconds -> SoftCap at 120s
        engine.continue_progressive_chunk();
        assert_eq!(engine.phase, PomoPhase::Focus);
        for _ in 0..60 {
            last_ev = engine.tick_one_sec("2026-12-27");
        }
        assert_eq!(engine.phase, PomoPhase::SoftCap);
        assert!(last_ev.pomo_chime);
        assert_eq!(engine.prefs.completed_pomos_today, 2);
    }

    #[test]
    fn quick_timer_counts_down_rings_and_tracks_overdue() {
        let mut engine = FocusEngine::from_persisted(FocusTimerPersisted::default(), "2026-12-27");
        let id = engine.add_timer(2, "Sprint");
        let ev1 = engine.tick_one_sec("2026-12-27");
        assert!(!ev1.timer_alarm);
        let ev2 = engine.tick_one_sec("2026-12-27");
        assert!(ev2.timer_alarm);
        assert!(ev2.auto_open_drawer);
        assert!(engine.timers[0].ringing);
        let _ = engine.tick_one_sec("2026-12-27");
        assert_eq!(engine.timers[0].overdue_secs, 1);
        engine.dismiss_or_remove_timer(id);
        assert!(engine.timers.is_empty());
    }
}
