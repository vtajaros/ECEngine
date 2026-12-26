use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone};
use ecengine_core::db::{get_flashcard_schedule, FlashcardSchedule};
use ecengine_core::gauntlet::{
    get_gauntlet_eda_stats, get_ratings, GauntletEloTrajectoryPoint, GauntletRatingRow,
};
use ecengine_core::gauntlet_engine::rank_for_elo;
use ecengine_core::progress::{
    delete_exam_session, get_activity_history, get_exam_sessions, ActivityHistoryRow,
    ExamSessionRow,
};
use ecengine_core::stats::{
    get_accuracy_trend_all, get_accuracy_trend_subject, get_dashboard_stats, get_global_stats,
    get_subject_breakdown, get_subject_progress, AccuracyTrendRow, DashboardStats, GlobalStats,
    SubjectBreakdownRow, SubjectProgressRow,
};
use ecengine_core::tos::overall_weighted_progress;
use gpui::{
    canvas, div, fill, point, prelude::FluentBuilder, px, relative, rgba, size, Bounds, Context,
    FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, PathBuilder,
    StatefulInteractiveElement, Styled,
};
use serde_json::Value;

use crate::app::{EcEngineApp, NavTab};
use crate::components::{
    accent_left_card, icon, lab_button, render_multi_line_chart, subject_badge,
    subject_filter_pill, BtnVariant, ChartSeries,
};
use crate::theme::{
    accent_glow_shadow, c, danger_glow_shadow, font_display, font_ui, subject_badge_colors,
    subtle_card_shadows, ACCENT, ACCENT_TINT, BG_BUTTON_DARK, BG_SURFACE, BG_SURFACE_ALT,
    BORDER_ACCENT, BORDER_DEFAULT, BORDER_SUBTLE, DANGER, DANGER_TINT, FONT_MONO, INFO, INFO_TINT,
    SUBJ_ELECS, SUBJ_EST, SUBJ_GEAS, SUBJ_MATH, TEXT_MUTED, TEXT_ON_LIGHT, TEXT_PRIMARY,
    TEXT_SECONDARY, WARN,
};

const SUBJECTS: &[&str] = &["MATH", "GEAS", "ELECS", "EST"];
const TREND_FILTERS: &[(&str, Option<&str>)] = &[
    ("All", None),
    ("MATH", Some("MATH")),
    ("GEAS", Some("GEAS")),
    ("ELECS", Some("ELECS")),
    ("EST", Some("EST")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartTab {
    Accuracy,
    GauntletElo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrendGranularity {
    Day,
    Week,
    Month,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionModeFilter {
    All,
    Learn,
    Test,
}

struct AggTrendPoint {
    label: String,
    correct: i64,
    total: i64,
}

struct LineChartPoint {
    label: String,
    value: f64,
}

pub struct DashboardState {
    pub loaded: bool,
    pub stats: DashboardStats,
    pub global: GlobalStats,
    pub subject_breakdown: Vec<SubjectBreakdownRow>,
    pub subject_progress: Vec<SubjectProgressRow>,
    pub schedule: FlashcardSchedule,
    pub activity_history: Vec<ActivityHistoryRow>,
    pub exam_sessions: Vec<ExamSessionRow>,
    pub accuracy_trend: Vec<AccuracyTrendRow>,
    pub ratings: Vec<GauntletRatingRow>,
    pub elo_trajectory: Vec<GauntletEloTrajectoryPoint>,
    pub trend_subject: Option<String>,
    pub chart_tab: ChartTab,
    pub granularity: TrendGranularity,
    pub heatmap_year: i32,
    pub hovered_heatmap_cell: Option<String>,
    pub session_mode_filter: SessionModeFilter,
    pub sessions_limit: usize,
}

impl Default for DashboardState {
    fn default() -> Self {
        Self::new()
    }
}

impl DashboardState {
    pub fn new() -> Self {
        let now = Local::now();
        Self {
            loaded: false,
            stats: DashboardStats {
                total_studied: 0,
                due_today: 0,
                accuracy: None,
                dates: Vec::new(),
            },
            global: GlobalStats {
                total_decks: 0,
                total_cards: 0,
                internalized: 0,
                flashcard_count: 0,
                mcq_count: 0,
                mcq_answered: 0,
            },
            subject_breakdown: Vec::new(),
            subject_progress: Vec::new(),
            schedule: FlashcardSchedule {
                today: now.format("%Y-%m-%d").to_string(),
                total: 0,
                new: 0,
                due: 0,
                future: 0,
                days: Vec::new(),
                later: 0,
            },
            activity_history: Vec::new(),
            exam_sessions: Vec::new(),
            accuracy_trend: Vec::new(),
            ratings: Vec::new(),
            elo_trajectory: Vec::new(),
            trend_subject: None,
            chart_tab: ChartTab::Accuracy,
            granularity: TrendGranularity::Day,
            heatmap_year: now.year(),
            hovered_heatmap_cell: None,
            session_mode_filter: SessionModeFilter::All,
            sessions_limit: 8,
        }
    }
}

/// GPU-rendered circular Subject Distribution donut chart matching Electron's SubjectDonutChart.
fn render_subject_donut_chart(segments: Vec<(Hsla, f32)>, center_value: String) -> gpui::Div {
    let total: f32 = segments.iter().map(|(_, v)| *v).sum();
    let draw_segments = segments;
    let donut_canvas = canvas(
        |bounds, _window, _cx| bounds,
        move |bounds, _, window, _cx| {
            let cx_pt = bounds.origin.x.as_f32() + bounds.size.width.as_f32() * 0.5;
            let cy_pt = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
            let r_outer = (bounds.size.width.as_f32().min(bounds.size.height.as_f32()) * 0.5 - 3.0)
                .max(24.0);
            let r_inner = r_outer * 0.62;

            let paint_ring_arc = |window: &mut gpui::Window,
                                  start_rad: f32,
                                  end_rad: f32,
                                  color: Hsla| {
                let sweep = (end_rad - start_rad).max(0.0);
                if sweep < 0.01 {
                    return;
                }
                let steps = ((sweep / 0.12).ceil() as usize).max(4);
                let mut pb = PathBuilder::fill();
                for i in 0..=steps {
                    let a = start_rad + sweep * (i as f32 / steps as f32);
                    let pt = point(px(cx_pt + r_outer * a.cos()), px(cy_pt + r_outer * a.sin()));
                    if i == 0 {
                        pb.move_to(pt);
                    } else {
                        pb.line_to(pt);
                    }
                }
                for i in (0..=steps).rev() {
                    let a = start_rad + sweep * (i as f32 / steps as f32);
                    pb.line_to(point(
                        px(cx_pt + r_inner * a.cos()),
                        px(cy_pt + r_inner * a.sin()),
                    ));
                }
                pb.close();
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
            };

            if total <= 0.0 {
                paint_ring_arc(
                    window,
                    0.0,
                    std::f32::consts::TAU,
                    c(BORDER_SUBTLE),
                );
                return;
            }

            let gap_rad = 0.045f32;
            let mut cursor = -std::f32::consts::FRAC_PI_2;
            for (color, val) in &draw_segments {
                if *val <= 0.0 {
                    continue;
                }
                let frac = (*val / total).clamp(0.0, 1.0);
                let sweep = frac * std::f32::consts::TAU;
                let a0 = cursor + gap_rad * 0.5;
                let a1 = cursor + (sweep - gap_rad * 0.5).max(0.02);
                paint_ring_arc(window, a0, a1, *color);
                cursor += sweep;
            }
        },
    )
    .size(px(124.0));

    div()
        .relative()
        .size(px(124.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(donut_canvas)
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .font_family(font_display())
                        .text_size(px(18.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child(center_value),
                )
                .child(
                    div()
                        .font_family(font_ui())
                        .text_size(px(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_MUTED))
                        .child("DECKS"),
                ),
        )
}

fn normalize_subject_code(raw: &str) -> &'static str {
    match raw.trim() {
        "MATH" | "Mathematics" => "MATH",
        "GEAS" | "General Engineering & Applied Sciences" => "GEAS",
        "ELECS" | "Electronics Engineering" => "ELECS",
        "EST" | "Electronics Systems & Technologies" => "EST",
        _ => "MATH",
    }
}

fn accuracy_color(pct: f64) -> Hsla {
    if pct >= 80.0 {
        c(ACCENT)
    } else if pct >= 60.0 {
        c(WARN)
    } else {
        c(DANGER)
    }
}

fn parse_naive_date(raw: Option<&str>) -> Option<NaiveDate> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let slice = &s[..s.len().min(10)];
    NaiveDate::parse_from_str(slice, "%Y-%m-%d").ok()
}

fn compute_study_streak(dates: &[String], activity: &[ActivityHistoryRow]) -> i64 {
    let mut active_days: HashSet<NaiveDate> = HashSet::new();
    for d in dates {
        if let Some(nd) = parse_naive_date(Some(d)) {
            active_days.insert(nd);
        }
    }
    for row in activity {
        if row.count > 0 || row.time_spent > 0.0 {
            if let Some(nd) = parse_naive_date(Some(&row.day)) {
                active_days.insert(nd);
            }
        }
    }
    if active_days.is_empty() {
        return 0;
    }

    let today = Local::now().date_naive();
    let mut cursor = if active_days.contains(&today) {
        today
    } else if active_days.contains(&(today - Duration::days(1))) {
        today - Duration::days(1)
    } else {
        return 0;
    };

    let mut streak = 0i64;
    while active_days.contains(&cursor) {
        streak += 1;
        cursor -= Duration::days(1);
    }
    streak
}

fn format_study_time(total_minutes: f64) -> String {
    let mins = total_minutes.round().max(0.0) as i64;
    if mins < 60 {
        format!("{mins}m")
    } else {
        let h = mins / 60;
        let m = mins % 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    }
}

fn format_session_date(finished: Option<&Value>, started: Option<&Value>) -> String {
    let val = finished.or(started);
    let Some(v) = val else {
        return "--".to_string();
    };
    match v {
        Value::String(s) => {
            if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
                return dt.with_timezone(&Local).format("%b %d, %H:%M").to_string();
            }
            if let Some(nd) = parse_naive_date(Some(s)) {
                return nd.format("%b %d, %Y").to_string();
            }
            s.chars().take(16).collect()
        }
        Value::Number(n) => {
            if let Some(raw) = n.as_i64() {
                let ts_ms = if raw > 1_000_000_000_000 {
                    raw
                } else {
                    raw.saturating_mul(1000)
                };
                if let chrono::LocalResult::Single(dt) = Local.timestamp_millis_opt(ts_ms) {
                    return dt.format("%b %d, %H:%M").to_string();
                }
            }
            "--".to_string()
        }
        _ => "--".to_string(),
    }
}

fn short_weekday(date_str: &str) -> String {
    parse_naive_date(Some(date_str))
        .map(|d| match d.weekday() {
            chrono::Weekday::Mon => "Mon",
            chrono::Weekday::Tue => "Tue",
            chrono::Weekday::Wed => "Wed",
            chrono::Weekday::Thu => "Thu",
            chrono::Weekday::Fri => "Fri",
            chrono::Weekday::Sat => "Sat",
            chrono::Weekday::Sun => "Sun",
        })
        .unwrap_or("--")
        .to_string()
}

fn short_month_name(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "--",
    }
}

fn aggregate_accuracy_trend(
    rows: &[AccuracyTrendRow],
    granularity: TrendGranularity,
) -> Vec<AggTrendPoint> {
    if rows.is_empty() {
        return Vec::new();
    }

    match granularity {
        TrendGranularity::Day => {
            let mut map: BTreeMap<NaiveDate, (i64, i64)> = BTreeMap::new();
            for row in rows {
                if row.total <= 0 {
                    continue;
                }
                if let Some(nd) = parse_naive_date(Some(&row.day)) {
                    let entry = map.entry(nd).or_insert((0, 0));
                    entry.0 += row.correct;
                    entry.1 += row.total;
                }
            }
            let all: Vec<AggTrendPoint> = map
                .into_iter()
                .map(|(nd, (correct, total))| AggTrendPoint {
                    label: nd.format("%m/%d").to_string(),
                    correct,
                    total,
                })
                .collect();
            let skip = all.len().saturating_sub(14);
            all.into_iter().skip(skip).collect()
        }
        TrendGranularity::Week => {
            let mut map: BTreeMap<(i32, u32), (i64, i64)> = BTreeMap::new();
            for row in rows {
                if row.total <= 0 {
                    continue;
                }
                if let Some(nd) = parse_naive_date(Some(&row.day)) {
                    let iso = nd.iso_week();
                    let entry = map.entry((iso.year(), iso.week())).or_insert((0, 0));
                    entry.0 += row.correct;
                    entry.1 += row.total;
                }
            }
            let all: Vec<AggTrendPoint> = map
                .into_iter()
                .map(|((_yr, wk), (correct, total))| AggTrendPoint {
                    label: format!("W{wk:02}"),
                    correct,
                    total,
                })
                .collect();
            let skip = all.len().saturating_sub(12);
            all.into_iter().skip(skip).collect()
        }
        TrendGranularity::Month => {
            let mut map: BTreeMap<(i32, u32), (i64, i64)> = BTreeMap::new();
            for row in rows {
                if row.total <= 0 {
                    continue;
                }
                if let Some(nd) = parse_naive_date(Some(&row.day)) {
                    let entry = map.entry((nd.year(), nd.month())).or_insert((0, 0));
                    entry.0 += row.correct;
                    entry.1 += row.total;
                }
            }
            let years: HashSet<i32> = map.keys().map(|(y, _)| *y).collect();
            let multi_year = years.len() > 1;
            let all: Vec<AggTrendPoint> = map
                .into_iter()
                .map(|((yr, mo), (correct, total))| {
                    let label = if multi_year {
                        format!("{} '{:02}", short_month_name(mo), yr % 100)
                    } else {
                        short_month_name(mo).to_string()
                    };
                    AggTrendPoint {
                        label,
                        correct,
                        total,
                    }
                })
                .collect();
            let skip = all.len().saturating_sub(12);
            all.into_iter().skip(skip).collect()
        }
    }
}

/// Electron `ReviewHeatmap.tsx` exact study-time color scale (in minutes):
/// 0m = empty, <=30m = #003311, <=60m = #006E21, <=90m = #00A630, >90m = #00FF41.
fn heatmap_cell_color(_count: i64, time_spent_mins: f64) -> Hsla {
    if time_spent_mins <= 0.0 {
        return c(0x1E222A_FF);
    }
    if time_spent_mins > 90.0 {
        c(ACCENT)
    } else if time_spent_mins > 60.0 {
        c(0x00A630_FF)
    } else if time_spent_mins > 30.0 {
        c(0x006E21_FF)
    } else {
        c(0x003311_FF)
    }
}

fn dashboard_card() -> gpui::Div {
    div()
        .w_full()
        .min_w_0()
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(c(BG_SURFACE))
        .border_1()
        .border_color(c(BORDER_DEFAULT))
        .shadow(subtle_card_shadows())
        .flex()
        .flex_col()
        .gap(px(12.0))
}

fn card_title_row(title: &'static str, icon_name: &'static str) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(7.0))
        .min_w_0()
        .child(icon(icon_name, 14.0, c(ACCENT)))
        .child(
            div()
                .text_xs()
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(c(TEXT_PRIMARY))
                .truncate()
                .child(title),
        )
}

fn segmented_pill(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(9.0))
        .py(px(4.0))
        .rounded(px(5.0))
        .bg(if active {
            c(ACCENT)
        } else {
            rgba(0x000000_00).into()
        })
        .text_size(px(10.0))
        .font_family(FONT_MONO)
        .font_weight(if active {
            FontWeight::BOLD
        } else {
            FontWeight::SEMIBOLD
        })
        .text_color(if active {
            c(TEXT_ON_LIGHT)
        } else {
            c(TEXT_MUTED)
        })
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| {
            if !active {
                s.bg(c(BG_SURFACE)).text_color(c(TEXT_PRIMARY))
            } else {
                s
            }
        })
        .on_click(on_click)
        .child(label)
}

fn mini_stat_pill(label: &'static str, val: i64, color: Hsla) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(c(BG_SURFACE_ALT))
        .border_1()
        .border_color(c(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(9.0))
                .font_family(FONT_MONO)
                .text_color(c(TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(color)
                .child(format!("{val}")),
        )
}

fn legend_sq(bg: Hsla) -> gpui::Div {
    div()
        .size(px(9.0))
        .rounded(px(2.0))
        .bg(bg)
        .border_1()
        .border_color(c(BORDER_SUBTLE))
}

fn line_chart_color_for_subject(subject: Option<&str>) -> Hsla {
    match subject {
        Some(code) => subject_badge_colors(code).0,
        None => c(ACCENT),
    }
}

fn thin_x_labels(labels: &[String], max_labels: usize) -> Vec<String> {
    let n = labels.len();
    if n == 0 {
        return Vec::new();
    }
    if n <= max_labels {
        return labels.to_vec();
    }
    let last = n - 1;
    let slots = max_labels.max(2);
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[last] = true;
    let interior = slots - 2;
    for i in 1..=interior {
        let idx = ((i * last) as f64 / (interior + 1) as f64).round() as usize;
        keep[idx.min(last)] = true;
    }
    labels
        .iter()
        .enumerate()
        .map(|(i, l)| if keep[i] { l.clone() } else { String::new() })
        .collect()
}

fn render_line_chart(
    points: Vec<LineChartPoint>,
    y_min: f64,
    y_max: f64,
    y_ticks: Vec<(f64, String)>,
    line_color: Hsla,
    summary_left: String,
    summary_right: String,
    empty_msg: &'static str,
) -> gpui::Div {
    if points.is_empty() {
        return div()
            .w_full()
            .h(px(192.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(c(BORDER_SUBTLE))
            .text_xs()
            .font_family(FONT_MONO)
            .text_color(c(TEXT_MUTED))
            .child(empty_msg);
    }

    let raw_labels: Vec<String> = points.iter().map(|p| p.label.clone()).collect();
    let x_labels = thin_x_labels(&raw_labels, 8);
    let draw_values: Vec<f64> = points.iter().map(|p| p.value).collect();
    let tick_values: Vec<f64> = y_ticks.iter().map(|(v, _)| *v).collect();
    let span = (y_max - y_min).max(1.0);

    let mut y_labels_col = div()
        .w(px(38.0))
        .h_full()
        .py(px(6.0))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .justify_between();
    for (_, tick_label) in &y_ticks {
        y_labels_col = y_labels_col.child(
            div()
                .text_right()
                .text_size(px(9.0))
                .font_family(FONT_MONO)
                .text_color(c(TEXT_MUTED))
                .child(tick_label.clone()),
        );
    }

    let plot_canvas = canvas(
        |bounds, _window, _cx| bounds,
        move |bounds, _, window, _cx| {
            let x0 = bounds.origin.x.as_f32() + 8.0;
            let x1 = (bounds.origin.x + bounds.size.width).as_f32() - 8.0;
            let y0 = bounds.origin.y.as_f32() + 12.0;
            let y1 = (bounds.origin.y + bounds.size.height).as_f32() - 12.0;
            let w = (x1 - x0).max(1.0);
            let h = (y1 - y0).max(1.0);

            let y_for = |val: f64| -> f32 {
                let frac = ((val - y_min) / span).clamp(0.0, 1.0) as f32;
                y1 - frac * h
            };

            // Horizontal dashed Y-axis gridlines (0xFFFFFF_12)
            let grid_color: Hsla = rgba(0xFFFFFF_12).into();
            for &tv in &tick_values {
                let gy = y_for(tv);
                let mut dash_x = x0;
                let dash_w = 5.0;
                let gap_w = 4.0;
                while dash_x < x1 {
                    let seg_end = (dash_x + dash_w).min(x1);
                    let mut pb = PathBuilder::stroke(px(1.0));
                    pb.move_to(point(px(dash_x), px(gy)));
                    pb.line_to(point(px(seg_end), px(gy)));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, grid_color);
                    }
                    dash_x += dash_w + gap_w;
                }
            }

            let coords: Vec<(f32, f32)> = if draw_values.len() == 1 {
                vec![(x0 + w * 0.5, y_for(draw_values[0]))]
            } else {
                let denom = (draw_values.len() - 1) as f32;
                draw_values
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| (x0 + (i as f32 / denom) * w, y_for(v)))
                    .collect()
            };

            if coords.len() == 1 {
                let (cx_pt, cy_pt) = coords[0];
                // Subtle horizontal guide line for single-point datasets
                let mut pb = PathBuilder::stroke(px(1.5));
                pb.move_to(point(px(x0), px(cy_pt)));
                pb.line_to(point(px(x1), px(cy_pt)));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, line_color.alpha(0.35));
                }

                let r_halo = 7.0;
                window.paint_quad(
                    fill(
                        Bounds::new(
                            point(px(cx_pt - r_halo), px(cy_pt - r_halo)),
                            size(px(r_halo * 2.0), px(r_halo * 2.0)),
                        ),
                        line_color.alpha(0.25),
                    )
                    .corner_radii(px(r_halo)),
                );
                let r_outer = 4.5;
                window.paint_quad(
                    fill(
                        Bounds::new(
                            point(px(cx_pt - r_outer), px(cy_pt - r_outer)),
                            size(px(r_outer * 2.0), px(r_outer * 2.0)),
                        ),
                        line_color,
                    )
                    .corner_radii(px(r_outer)),
                );
                let r_inner = 2.0;
                window.paint_quad(
                    fill(
                        Bounds::new(
                            point(px(cx_pt - r_inner), px(cy_pt - r_inner)),
                            size(px(r_inner * 2.0), px(r_inner * 2.0)),
                        ),
                        c(TEXT_PRIMARY),
                    )
                    .corner_radii(px(r_inner)),
                );
            } else {
                // Translucent area fill beneath the line (~12% alpha)
                let mut area = PathBuilder::fill();
                area.move_to(point(px(coords[0].0), px(y1)));
                for &(px_x, px_y) in &coords {
                    area.line_to(point(px(px_x), px(px_y)));
                }
                if let Some(&(last_x, _)) = coords.last() {
                    area.line_to(point(px(last_x), px(y1)));
                }
                area.close();
                if let Ok(path) = area.build() {
                    window.paint_path(path, line_color.alpha(0.12));
                }

                // Crisp anti-aliased line stroke
                let mut stroke = PathBuilder::stroke(px(2.25));
                stroke.move_to(point(px(coords[0].0), px(coords[0].1)));
                for &(px_x, px_y) in &coords[1..] {
                    stroke.line_to(point(px(px_x), px(px_y)));
                }
                if let Ok(path) = stroke.build() {
                    window.paint_path(path, line_color);
                }

                // Circular data point markers (colored outer ring + bright inner dot)
                let last_idx = coords.len() - 1;
                for (i, &(px_x, px_y)) in coords.iter().enumerate() {
                    let is_last = i == last_idx;
                    if is_last {
                        let r_halo = 6.5;
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(px(px_x - r_halo), px(px_y - r_halo)),
                                    size(px(r_halo * 2.0), px(r_halo * 2.0)),
                                ),
                                line_color.alpha(0.28),
                            )
                            .corner_radii(px(r_halo)),
                        );
                    }
                    let r_outer = if is_last { 4.25 } else { 3.5 };
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(px(px_x - r_outer), px(px_y - r_outer)),
                                size(px(r_outer * 2.0), px(r_outer * 2.0)),
                            ),
                            line_color,
                        )
                        .corner_radii(px(r_outer)),
                    );
                    let r_inner = if is_last { 2.0 } else { 1.5 };
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(px(px_x - r_inner), px(px_y - r_inner)),
                                size(px(r_inner * 2.0), px(r_inner * 2.0)),
                            ),
                            c(TEXT_PRIMARY),
                        )
                        .corner_radii(px(r_inner)),
                    );
                }
            }
        },
    )
    .w_full()
    .h_full();

    let mut x_axis_row = div()
        .w_full()
        .pl(px(46.0))
        .pr(px(8.0))
        .flex()
        .items_center();
    if x_labels.len() == 1 {
        x_axis_row = x_axis_row.justify_center().child(
            div()
                .text_size(px(9.0))
                .font_family(FONT_MONO)
                .text_color(c(TEXT_MUTED))
                .child(x_labels[0].clone()),
        );
    } else {
        x_axis_row = x_axis_row.justify_between();
        for lbl in x_labels {
            if lbl.is_empty() {
                continue;
            }
            x_axis_row = x_axis_row.child(
                div()
                    .text_size(px(9.0))
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .whitespace_nowrap()
                    .child(lbl),
            );
        }
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().size(px(7.0)).rounded_full().bg(line_color))
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(line_color)
                                .child(summary_left),
                        ),
                )
                .child(
                    div()
                        .text_size(px(9.5))
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child(summary_right),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(154.0))
                .flex()
                .items_stretch()
                .gap(px(4.0))
                .child(y_labels_col)
                .child(div().flex_1().min_w_0().h_full().child(plot_canvas)),
        )
        .child(x_axis_row)
}

fn session_summary_card(label: &'static str, value: String, value_color: Hsla) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .px(px(12.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .bg(c(BG_SURFACE_ALT))
        .border_1()
        .border_color(c(BORDER_SUBTLE))
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .text_size(px(9.0))
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(c(TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .text_sm()
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(value_color)
                .truncate()
                .child(value),
        )
}

impl EcEngineApp {
    pub fn dashboard_refresh(&mut self) {
        let trend_subject = self.dashboard.trend_subject.clone();
        let fetched = self.services.db.call_blocking(move |conn| {
            let stats = get_dashboard_stats(conn)?;
            let global = get_global_stats(conn)?;
            let subject_breakdown = get_subject_breakdown(conn)?;
            let subject_progress = get_subject_progress(conn)?;
            let schedule = get_flashcard_schedule(conn, None)?;
            let activity_history = get_activity_history(conn)?;
            let exam_sessions = get_exam_sessions(conn, 60)?;
            let lookback = Value::from(365i64);
            let accuracy_trend = match trend_subject.as_deref() {
                Some(subj) if !subj.is_empty() && subj != "ALL" => {
                    get_accuracy_trend_subject(conn, subj, Some(&lookback))?
                }
                _ => get_accuracy_trend_all(conn, Some(&lookback))?,
            };
            let ratings = get_ratings(conn).unwrap_or_default();
            let elo_trajectory = get_gauntlet_eda_stats(conn)
                .map(|eda| eda.elo_trajectory)
                .unwrap_or_default();
            Ok((
                stats,
                global,
                subject_breakdown,
                subject_progress,
                schedule,
                activity_history,
                exam_sessions,
                accuracy_trend,
                ratings,
                elo_trajectory,
            ))
        });

        if let Ok((
            stats,
            global,
            subject_breakdown,
            subject_progress,
            schedule,
            activity_history,
            exam_sessions,
            accuracy_trend,
            ratings,
            elo_trajectory,
        )) = fetched
        {
            self.dashboard.stats = stats;
            self.dashboard.global = global;
            self.dashboard.subject_breakdown = subject_breakdown;
            self.dashboard.subject_progress = subject_progress;
            self.dashboard.schedule = schedule;
            self.dashboard.activity_history = activity_history;
            self.dashboard.exam_sessions = exam_sessions;
            self.dashboard.accuracy_trend = accuracy_trend;
            self.dashboard.ratings = ratings;
            self.dashboard.elo_trajectory = elo_trajectory;
            self.dashboard.loaded = true;
        }
    }

    pub fn render_dashboard(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let d = &self.dashboard;
        let today = Local::now().date_naive();
        let current_year = today.year();

        let exam_date = parse_naive_date(self.config.exam_date.as_deref());
        let preboard_date = parse_naive_date(self.config.preboard_date.as_deref());
        let streak = compute_study_streak(&d.stats.dates, &d.activity_history);
        let tos_pct = overall_weighted_progress(
            &self.ui_state.checklist_reviewed,
            &self.ui_state.checklist_refresher,
            &self.ui_state.checklist_self_review,
        );

        let mut breakdown_map: HashMap<&'static str, i64> = HashMap::new();
        for row in &d.subject_breakdown {
            *breakdown_map
                .entry(normalize_subject_code(&row.subject))
                .or_insert(0) += row.count;
        }
        let _total_decks_sum: i64 = breakdown_map.values().sum::<i64>().max(1);

        let mut progress_map: HashMap<&'static str, Option<f64>> = HashMap::new();
        for row in &d.subject_progress {
            progress_map.insert(normalize_subject_code(&row.subject), row.accuracy);
        }

        let mut rating_map: HashMap<&'static str, &GauntletRatingRow> = HashMap::new();
        for row in &d.ratings {
            rating_map.insert(normalize_subject_code(&row.subject), row);
        }

        // ── 0. Compact Header ────────────────────────────────────────────────
        let header = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .child(icon("home", 19.0, c(ACCENT)))
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Dashboard"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!(
                                "{} decks · {} cards · {} mastered",
                                d.global.total_decks, d.global.total_cards, d.global.internalized
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(lab_button(
                        "dash-btn-looksfam",
                        "Study LooksFam",
                        Some("book-open"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| this.switch_nav(NavTab::LooksFam, cx)),
                    ))
                    .child(lab_button(
                        "dash-btn-flashcards",
                        "Flashcards",
                        Some("layers"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| this.switch_nav(NavTab::Flashcards, cx)),
                    ))
                    .child(lab_button(
                        "dash-btn-gauntlet",
                        "Gauntlet",
                        Some("zap"),
                        BtnVariant::Primary,
                        cx.listener(|this, _, _, cx| this.switch_nav(NavTab::Gauntlet, cx)),
                    ))
                    .child(lab_button(
                        "dash-btn-refresh",
                        "",
                        Some("refresh"),
                        BtnVariant::Ghost,
                        cx.listener(|this, _, _, cx| {
                            this.dashboard_refresh();
                            cx.notify();
                        }),
                    )),
            );

        // ── 0b. Prominent Board Exam Countdown Strip (Always Visible) ────────
        let readiness_pills = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(8.0))
            .flex_shrink_0()
            .child(
                div()
                    .px(px(9.0))
                    .py(px(4.5))
                    .rounded(px(6.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(if streak > 0 {
                        c(BORDER_ACCENT)
                    } else {
                        c(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(icon(
                        "flame",
                        12.0,
                        if streak > 0 { c(ACCENT) } else { c(TEXT_MUTED) },
                    ))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(if streak > 0 {
                                c(ACCENT)
                            } else {
                                c(TEXT_SECONDARY)
                            })
                            .child(format!("{streak}d streak")),
                    ),
            )
            .child(
                div()
                    .px(px(9.0))
                    .py(px(4.5))
                    .rounded(px(6.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(icon("target", 12.0, c(INFO)))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child(format!("ToS {tos_pct:.0}%")),
                    ),
            )
            .child(lab_button(
                "dash-countdown-edit",
                "Edit",
                Some("edit"),
                BtnVariant::Ghost,
                cx.listener(|this, _, _, cx| this.switch_nav(NavTab::Settings, cx)),
            ));

        let countdown_inner = if exam_date.is_some() || preboard_date.is_some() {
            let mut left = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(22.0))
                .min_w_0();

            if let Some(target) = exam_date {
                let days_left = (target - today).num_days();
                let weeks_left = (days_left.max(0)) / 7;
                let (days_str, days_col) = if days_left > 30 {
                    (format!("{days_left} DAYS"), c(ACCENT))
                } else if days_left > 0 {
                    (format!("{days_left} DAYS"), c(WARN))
                } else if days_left == 0 {
                    ("TODAY".to_string(), c(ACCENT))
                } else {
                    (format!("{}d ago", days_left.abs()), c(TEXT_MUTED))
                };
                left = left.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .min_w_0()
                        .child(
                            div()
                                .size(px(40.0))
                                .rounded(px(9.0))
                                .bg(c(ACCENT_TINT))
                                .border_1()
                                .border_color(c(BORDER_ACCENT))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .child(icon("calendar", 18.0, c(ACCENT))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_MUTED))
                                        .child("BOARD EXAM COUNTDOWN"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_baseline()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .font_family(font_display())
                                                .text_2xl()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(days_col)
                                                .child(days_str),
                                        )
                                        .when(days_left > 0, |this| {
                                            this.child(
                                                div()
                                                    .text_xs()
                                                    .font_family(FONT_MONO)
                                                    .text_color(c(TEXT_SECONDARY))
                                                    .child(format!("({weeks_left}w)")),
                                            )
                                        })
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .text_color(c(TEXT_MUTED))
                                                .child(format!("· {}", target.format("%b %d, %Y"))),
                                        ),
                                ),
                        ),
                );
            }

            if let Some(target) = preboard_date {
                let days_left = (target - today).num_days();
                let (days_str, days_col) = if days_left > 14 {
                    (format!("{days_left}d"), c(INFO))
                } else if days_left > 0 {
                    (format!("{days_left}d"), c(WARN))
                } else if days_left == 0 {
                    ("TODAY".to_string(), c(ACCENT))
                } else {
                    (format!("{}d ago", days_left.abs()), c(TEXT_MUTED))
                };
                if exam_date.is_some() {
                    left = left.child(
                        div()
                            .w(px(1.0))
                            .h(px(32.0))
                            .bg(c(BORDER_SUBTLE))
                            .flex_shrink_0(),
                    );
                }
                left = left.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(9.5))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_MUTED))
                                .child("PRE-BOARD"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_lg()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(days_col)
                                        .child(days_str),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_MUTED))
                                        .child(format!("· {}", target.format("%b %d, %Y"))),
                                ),
                        ),
                );
            }

            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(left)
                .child(readiness_pills)
        } else {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .min_w_0()
                        .child(icon("calendar", 16.0, c(TEXT_MUTED)))
                        .child(
                            div()
                                .text_sm()
                                .text_color(c(TEXT_SECONDARY))
                                .child("Set your target Board Exam date to activate the countdown."),
                        ),
                )
                .child(readiness_pills)
        };

        let countdown_banner = accent_left_card(c(ACCENT), c(BG_SURFACE), countdown_inner);

        // ── ROW 1 (Subject Distribution Donut + 7-Day Schedule) ──────────────
        // 1A. Subject Distribution (Circular Donut + Legend & Elo Ranks)
        let mut donut_segments: Vec<(Hsla, f32)> = Vec::new();
        let mut subject_rows = div().flex().flex_col().gap(px(7.0)).flex_1().min_w_0();
        for &code in SUBJECTS {
            let (fg, _bg, _border) = subject_badge_colors(code);
            let deck_count = breakdown_map.get(code).copied().unwrap_or(0);
            donut_segments.push((fg, deck_count as f32));
            let elo_pill = if let Some(r) = rating_map.get(code).copied() {
                let rank = rank_for_elo(r.rating);
                div()
                    .px(px(6.0))
                    .py(px(1.5))
                    .rounded(px(4.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .flex_shrink_0()
                    .child(div().size(px(5.0)).rounded_full().bg(c(rank.color_hex)))
                    .child(
                        div()
                            .text_size(px(9.5))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(rank.color_hex))
                            .child(format!("{:.0}", r.rating)),
                    )
                    .child(
                        div()
                            .text_size(px(8.5))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(rank.name),
                    )
            } else {
                div()
                    .px(px(6.0))
                    .py(px(1.5))
                    .rounded(px(4.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .text_size(px(9.0))
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .flex_shrink_0()
                    .child("Unrated")
            };

            subject_rows = subject_rows.child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .min_w_0()
                            .child(subject_badge(code))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(format!("{deck_count}d")),
                            ),
                    )
                    .child(elo_pill),
            );
        }

        let subject_dist_card = dashboard_card()
            .child(card_title_row("Subject Distribution", "trophy"))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .child(render_subject_donut_chart(
                        donut_segments,
                        d.global.total_decks.to_string(),
                    ))
                    .child(subject_rows),
            )
            .child(
                div()
                    .pt(px(6.0))
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(10.0))
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child(format!("{} decks", d.global.total_decks))
                    .child(format!("{} cards", d.global.total_cards)),
            );

        // 1B. 7-Day SM-2 Flashcard Schedule
        let max_sched = d
            .schedule
            .days
            .iter()
            .map(|day| day.count)
            .max()
            .unwrap_or(0)
            .max(1);
        let mut sched_bars = div()
            .w_full()
            .h(px(130.0))
            .flex()
            .items_end()
            .gap(px(6.0))
            .pt(px(6.0));

        if d.schedule.days.is_empty() {
            sched_bars = sched_bars.child(
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child("No SM-2 flashcards scheduled."),
            );
        } else {
            for (i, day) in d.schedule.days.iter().enumerate() {
                let is_today = i == 0;
                let bar_px = if day.count == 0 {
                    4.0
                } else {
                    (day.count as f32 / max_sched as f32 * 82.0).max(8.0)
                };
                let bar_col = if is_today && day.count > 0 {
                    c(ACCENT)
                } else if day.count > 0 {
                    c(INFO)
                } else {
                    c(BORDER_SUBTLE)
                };

                sched_bars = sched_bars.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_end()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(9.5))
                                .font_family(FONT_MONO)
                                .font_weight(if is_today {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_today && day.count > 0 {
                                    c(ACCENT)
                                } else if day.count > 0 {
                                    c(TEXT_PRIMARY)
                                } else {
                                    c(TEXT_MUTED)
                                })
                                .child(format!("{}", day.count)),
                        )
                        .child(
                            div()
                                .w_full()
                                .max_w(px(34.0))
                                .h(px(bar_px))
                                .rounded_t(px(4.0))
                                .rounded_b(px(2.0))
                                .bg(bar_col)
                                .when(is_today && day.count > 0, |this| {
                                    this.shadow(accent_glow_shadow())
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(9.0))
                                .font_family(FONT_MONO)
                                .font_weight(if is_today {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_today {
                                    c(ACCENT)
                                } else {
                                    c(TEXT_MUTED)
                                })
                                .child(if is_today {
                                    "Today".to_string()
                                } else {
                                    short_weekday(&day.date)
                                }),
                        ),
                );
            }
        }

        let schedule_card = dashboard_card()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(card_title_row("7-Day Schedule", "layers"))
                    .child(lab_button(
                        "dash-sched-open",
                        "Review",
                        Some("arrow-right"),
                        BtnVariant::Primary,
                        cx.listener(|this, _, _, cx| this.switch_nav(NavTab::Flashcards, cx)),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .child(mini_stat_pill("DUE", d.schedule.due, c(WARN)))
                    .child(mini_stat_pill("NEW", d.schedule.new, c(INFO)))
                    .child(mini_stat_pill("LATER", d.schedule.later, c(TEXT_SECONDARY))),
            )
            .child(sched_bars);

        // ── ROW 1B: Full-Width 52-Week GitHub Square-Pill Activity Heatmap ───
        let mut available_years: BTreeSet<i32> = BTreeSet::new();
        available_years.insert(current_year);
        for row in &d.activity_history {
            if let Some(nd) = parse_naive_date(Some(&row.day)) {
                available_years.insert(nd.year());
            }
        }
        let selected_year = if available_years.contains(&d.heatmap_year) {
            d.heatmap_year
        } else {
            current_year
        };

        let mut year_pills = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(px(6.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_SUBTLE));
        for yr in &available_years {
            let y_val = *yr;
            let is_active = y_val == selected_year;
            year_pills = year_pills.child(
                div()
                    .id(("dash-hm-yr", y_val as usize))
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(if is_active {
                        c(ACCENT)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .text_size(px(9.5))
                    .font_family(FONT_MONO)
                    .font_weight(if is_active {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if is_active {
                        c(TEXT_ON_LIGHT)
                    } else {
                        c(TEXT_MUTED)
                    })
                    .cursor_pointer()
                    .hover(|s| {
                        if !is_active {
                            s.text_color(c(TEXT_PRIMARY))
                        } else {
                            s
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dashboard.heatmap_year = y_val;
                        this.dashboard.hovered_heatmap_cell = None;
                        cx.notify();
                    }))
                    .child(format!("{y_val}")),
            );
        }

        let mut activity_map: HashMap<NaiveDate, (i64, f64)> = HashMap::new();
        let mut earliest_active: Option<NaiveDate> = None;
        let mut latest_active: Option<NaiveDate> = None;
        for row in &d.activity_history {
            if let Some(nd) = parse_naive_date(Some(&row.day)) {
                activity_map.insert(nd, (row.count, row.time_spent));
                if nd.year() == selected_year && (row.time_spent > 0.0 || row.count > 0) {
                    earliest_active = Some(earliest_active.map_or(nd, |p| p.min(nd)));
                    latest_active = Some(latest_active.map_or(nd, |p| p.max(nd)));
                }
            }
        }

        // Electron ReviewHeatmap.tsx compact range: start at the 1st of the first active month
        // in `selected_year` (no empty wasted months), extending through today & exam/preboard target!
        let first_of_active_month = earliest_active
            .and_then(|d0| NaiveDate::from_ymd_opt(d0.year(), d0.month(), 1))
            .unwrap_or_else(|| {
                if selected_year == current_year {
                    today - Duration::days(112)
                } else {
                    NaiveDate::from_ymd_opt(selected_year, 1, 1).unwrap_or(today)
                }
            });
        let mut range_end = if selected_year == current_year {
            let mut end = today;
            if let Some(ex) = exam_date {
                if ex > end && (ex - first_of_active_month).num_days() <= 365 {
                    end = ex;
                }
            }
            if let Some(pb) = preboard_date {
                if pb > end && (pb - first_of_active_month).num_days() <= 365 {
                    end = pb;
                }
            }
            end
        } else {
            latest_active.unwrap_or_else(|| {
                NaiveDate::from_ymd_opt(selected_year, 12, 31).unwrap_or(today)
            })
        };
        // Ensure at least ~24 weeks so the full-width card looks balanced and crisp
        if (range_end - first_of_active_month).num_days() < 168 {
            range_end = first_of_active_month + Duration::days(168);
        }

        let start_dow = first_of_active_month.weekday().num_days_from_sunday() as i64;
        let grid_start_sun = first_of_active_month - Duration::days(start_dow);
        let end_dow = range_end.weekday().num_days_from_sunday() as i64;
        let grid_end_sat = range_end + Duration::days(6 - end_dow);
        let total_days = ((grid_end_sat - grid_start_sun).num_days() + 1).max(7);
        let num_weeks = ((total_days as usize) / 7).clamp(16, 53);

        let mut total_time = 0.0f64;
        let mut total_active_days = 0i64;
        let mut total_reviews = 0i64;
        for w in 0..num_weeks {
            for day_idx in 0..7 {
                let date = grid_start_sun + Duration::days((w * 7 + day_idx) as i64);
                if date <= today {
                    if let Some(&(cnt, ts)) = activity_map.get(&date) {
                        total_time += ts;
                        total_reviews += cnt;
                        if ts > 0.0 || cnt > 0 {
                            total_active_days += 1;
                        }
                    }
                }
            }
        }

        const MONTHS_SHORT: [&str; 12] = [
            "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
        ];

        let cell_px = if num_weeks <= 36 { 15.0 } else { 13.0 };

        // Month header row aligned with week columns (minimum 3-column spacing prevents label collision)
        let mut month_row = div()
            .w_full()
            .pl(px(30.0))
            .flex()
            .flex_row()
            .justify_between()
            .items_center();
        let mut last_month = 0u32;
        let mut last_label_col: Option<usize> = None;
        for w in 0..num_weeks {
            let col_sun = grid_start_sun + Duration::days((w * 7) as i64);
            let m = col_sun.month();
            let spaced_ok = last_label_col.map(|c_idx| w >= c_idx + 3).unwrap_or(true);
            let label = if m != last_month && spaced_ok {
                last_month = m;
                last_label_col = Some(w);
                if m == 1 && col_sun.year() != selected_year {
                    format!("JAN '{:02}", col_sun.year() % 100)
                } else {
                    MONTHS_SHORT[(m - 1) as usize].to_string()
                }
            } else {
                String::new()
            };
            month_row = month_row.child(
                div()
                    .w(px(cell_px))
                    .font_family(font_display())
                    .text_size(px(8.5))
                    .text_color(c(TEXT_MUTED))
                    .whitespace_nowrap()
                    .child(label),
            );
        }

        // Day-of-week left labels (Sun..Sat, showing Mon / Wed / Fri like GitHub)
        let mut dow_col = div()
            .w(px(26.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .mr(px(4.0));
        for d_idx in 0..7 {
            let lbl = match d_idx {
                1 => "Mon",
                3 => "Wed",
                5 => "Fri",
                _ => "",
            };
            dow_col = dow_col.child(
                div()
                    .h(px(cell_px))
                    .flex()
                    .items_center()
                    .font_family(font_ui())
                    .text_size(px(10.0))
                    .text_color(c(TEXT_MUTED))
                    .child(lbl),
            );
        }

        let mut weeks_grid = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_row()
            .justify_between()
            .items_start();
        for w in 0..num_weeks {
            let mut col = div().flex().flex_col().gap(px(4.0));
            for day_idx in 0..7 {
                let cell_idx = w * 7 + day_idx;
                let date = grid_start_sun + Duration::days(cell_idx as i64);
                let in_future = date > today;
                let (cnt, ts) = if in_future {
                    (0, 0.0)
                } else {
                    activity_map.get(&date).copied().unwrap_or((0, 0.0))
                };
                let is_today = date == today;
                let is_exam = exam_date.map(|ex| ex == date).unwrap_or(false);
                let is_preboard = preboard_date.map(|pb| pb == date).unwrap_or(false);

                let (cell_bg, cell_border) = if is_exam {
                    (c(DANGER), c(DANGER))
                } else if is_preboard {
                    (c(WARN), c(WARN))
                } else if in_future {
                    (c(0x161920_FF), c(0x2A303C_FF))
                } else {
                    (
                        heatmap_cell_color(cnt, ts),
                        if is_today {
                            c(ACCENT)
                        } else if ts <= 0.0 {
                            c(0x363D4A_FF)
                        } else {
                            c(BORDER_SUBTLE)
                        },
                    )
                };

                let mut tags: Vec<&'static str> = Vec::new();
                if is_today {
                    tags.push("Today");
                }
                if is_exam {
                    tags.push("Board Exam");
                }
                if is_preboard {
                    tags.push("Pre-Board");
                }
                let tag_suffix = if tags.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", tags.join(" · "))
                };
                let tooltip_txt = format!(
                    "{}{} · {} study time · {} cards",
                    date.format("%b %d, %Y"),
                    tag_suffix,
                    format_study_time(ts),
                    cnt,
                );

                col = col.child(
                    div()
                        .id(("hm-cell", cell_idx))
                        .size(px(cell_px))
                        .rounded(px(2.5))
                        .bg(cell_bg)
                        .border_1()
                        .border_color(cell_border)
                        .when(is_today, |el| el.shadow(accent_glow_shadow()))
                        .when(is_exam, |el| el.shadow(danger_glow_shadow()))
                        .hover(|s| s.border_color(c(TEXT_PRIMARY)))
                        .on_hover(cx.listener(move |this, hovering: &bool, _, cx| {
                            if *hovering {
                                this.dashboard.hovered_heatmap_cell = Some(tooltip_txt.clone());
                            } else if this.dashboard.hovered_heatmap_cell.as_deref()
                                == Some(tooltip_txt.as_str())
                            {
                                this.dashboard.hovered_heatmap_cell = None;
                            }
                            cx.notify();
                        })),
                );
            }
            weeks_grid = weeks_grid.child(col);
        }

        let hovered_badge = d.hovered_heatmap_cell.clone();
        let heatmap_card = dashboard_card()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(card_title_row("Activity Heatmap", "sparkles"))
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child(format!(
                                        "{} total · {total_reviews} reviews",
                                        format_study_time(total_time)
                                    )),
                            )
                            .when_some(hovered_badge, |this, tip| {
                                this.child(
                                    div()
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .bg(c(ACCENT_TINT))
                                        .border_1()
                                        .border_color(c(BORDER_ACCENT))
                                        .text_size(px(10.0))
                                        .font_family(FONT_MONO)
                                        .text_color(c(ACCENT))
                                        .child(tip),
                                )
                            }),
                    )
                    .child(year_pills),
            )
            .child(month_row)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_start()
                    .child(dow_col)
                    .child(weeks_grid),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .pt(px(4.0))
                    .text_size(px(10.0))
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_SECONDARY))
                    .child(format!(
                        "{total_active_days} active days · {} · {streak}d streak",
                        format_study_time(total_time)
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .text_color(c(TEXT_MUTED))
                            .child("0H")
                            .child(legend_sq(c(BG_SURFACE_ALT)))
                            .child(legend_sq(c(0x003311_FF)))
                            .child(legend_sq(c(0x006E21_FF)))
                            .child(legend_sq(c(0x00A630_FF)))
                            .child(legend_sq(c(ACCENT)))
                            .child("2H+"),
                    ),
            );

        let row_1 = div()
            .w_full()
            .flex()
            .flex_row()
            .items_stretch()
            .gap(px(14.0))
            .child(div().flex_1().min_w_0().flex().child(subject_dist_card))
            .child(div().flex_1().min_w_0().flex().child(schedule_card));

        // ── ROW 2 (Dual-Tab Chart ~62% + Study Progress ~38%) ────────────────
        let mode_switcher = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(px(7.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .child(segmented_pill(
                "dash-tab-acc",
                "Accuracy Trend",
                d.chart_tab == ChartTab::Accuracy,
                cx.listener(|this, _, _, cx| {
                    this.dashboard.chart_tab = ChartTab::Accuracy;
                    cx.notify();
                }),
            ))
            .child(segmented_pill(
                "dash-tab-elo",
                "Gauntlet Elo",
                d.chart_tab == ChartTab::GauntletElo,
                cx.listener(|this, _, _, cx| {
                    this.dashboard.chart_tab = ChartTab::GauntletElo;
                    cx.notify();
                }),
            ));

        let mut subject_pills = div().flex().items_center().flex_wrap().gap(px(3.0));
        for (idx, &(label, filter_val)) in TREND_FILTERS.iter().enumerate() {
            let is_active = match (filter_val, d.trend_subject.as_deref()) {
                (None, None) => true,
                (Some(a), Some(b)) => a == b,
                _ => false,
            };
            let next_val = filter_val.map(|s| s.to_string());
            subject_pills = subject_pills.child(subject_filter_pill(
                ("dash-trend", idx),
                label,
                is_active,
                cx.listener(move |this, _, _, cx| {
                    this.dashboard.trend_subject = next_val.clone();
                    this.dashboard_refresh();
                    cx.notify();
                }),
            ));
        }

        let granularity_pills = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(px(6.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_SUBTLE))
            .child(segmented_pill(
                "dash-gran-day",
                "Day",
                d.granularity == TrendGranularity::Day,
                cx.listener(|this, _, _, cx| {
                    this.dashboard.granularity = TrendGranularity::Day;
                    cx.notify();
                }),
            ))
            .child(segmented_pill(
                "dash-gran-week",
                "Week",
                d.granularity == TrendGranularity::Week,
                cx.listener(|this, _, _, cx| {
                    this.dashboard.granularity = TrendGranularity::Week;
                    cx.notify();
                }),
            ))
            .child(segmented_pill(
                "dash-gran-month",
                "Month",
                d.granularity == TrendGranularity::Month,
                cx.listener(|this, _, _, cx| {
                    this.dashboard.granularity = TrendGranularity::Month;
                    cx.notify();
                }),
            ));

        let chart_controls = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(mode_switcher)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .when(d.chart_tab == ChartTab::Accuracy, |this| {
                        this.child(granularity_pills)
                    })
                    .child(subject_pills),
            );

        let chart_body = match d.chart_tab {
            ChartTab::Accuracy => {
                let agg_points = aggregate_accuracy_trend(&d.accuracy_trend, d.granularity);
                let line_points: Vec<LineChartPoint> = agg_points
                    .into_iter()
                    .map(|pt| {
                        let pct = if pt.total > 0 {
                            ((pt.correct as f64 / pt.total as f64) * 100.0).clamp(0.0, 100.0)
                        } else {
                            0.0
                        };
                        LineChartPoint {
                            label: pt.label,
                            value: pct,
                        }
                    })
                    .collect();

                let line_color = line_chart_color_for_subject(d.trend_subject.as_deref());
                let y_ticks = vec![
                    (100.0, "100%".to_string()),
                    (75.0, "75%".to_string()),
                    (50.0, "50%".to_string()),
                    (25.0, "25%".to_string()),
                    (0.0, "0%".to_string()),
                ];

                let (summary_left, summary_right) = if line_points.is_empty() {
                    (String::new(), String::new())
                } else {
                    let latest = line_points.last().map(|p| p.value).unwrap_or(0.0);
                    let min_v = line_points
                        .iter()
                        .map(|p| p.value)
                        .fold(f64::INFINITY, f64::min);
                    let max_v = line_points
                        .iter()
                        .map(|p| p.value)
                        .fold(f64::NEG_INFINITY, f64::max);
                    (
                        format!("Latest: {latest:.1}%"),
                        format!(
                            "Min {min_v:.0}% · Max {max_v:.0}% · {} pts",
                            line_points.len()
                        ),
                    )
                };

                render_line_chart(
                    line_points,
                    0.0,
                    100.0,
                    y_ticks,
                    line_color,
                    summary_left,
                    summary_right,
                    "No review data for this filter yet.",
                )
            }
            ChartTab::GauntletElo => {
                let subj_filter = d.trend_subject.as_deref();
                let skip = d.elo_trajectory.len().saturating_sub(24);
                let visible_pts: Vec<&GauntletEloTrajectoryPoint> =
                    d.elo_trajectory.iter().skip(skip).collect();

                if visible_pts.is_empty() {
                    render_multi_line_chart(
                        Vec::new(),
                        Vec::new(),
                        400.0,
                        1600.0,
                        Vec::new(),
                        Some((500.0, "Base 500".into())),
                        154.0,
                        "No Gauntlet runs recorded yet.",
                    )
                } else {
                    let x_labels: Vec<String> = visible_pts
                        .iter()
                        .enumerate()
                        .map(|(i, pt)| {
                            if pt.date.is_empty() {
                                format!("#{}", skip + i + 1)
                            } else {
                                pt.date.clone()
                            }
                        })
                        .collect();

                    let series: Vec<ChartSeries> = match subj_filter {
                        Some("MATH") => vec![ChartSeries {
                            name: "MATH".into(),
                            color: c(SUBJ_MATH),
                            dashed: false,
                            values: visible_pts.iter().map(|p| p.math).collect(),
                        }],
                        Some("GEAS") => vec![ChartSeries {
                            name: "GEAS".into(),
                            color: c(SUBJ_GEAS),
                            dashed: false,
                            values: visible_pts.iter().map(|p| p.geas).collect(),
                        }],
                        Some("ELECS") => vec![ChartSeries {
                            name: "ELECS".into(),
                            color: c(SUBJ_ELECS),
                            dashed: false,
                            values: visible_pts.iter().map(|p| p.elecs).collect(),
                        }],
                        Some("EST") => vec![ChartSeries {
                            name: "EST".into(),
                            color: c(SUBJ_EST),
                            dashed: false,
                            values: visible_pts.iter().map(|p| p.est).collect(),
                        }],
                        _ => vec![
                            ChartSeries {
                                name: "OVERALL".into(),
                                color: c(0xA855F7_FF),
                                dashed: true,
                                values: visible_pts.iter().map(|p| p.overall).collect(),
                            },
                            ChartSeries {
                                name: "MATH".into(),
                                color: c(SUBJ_MATH),
                                dashed: false,
                                values: visible_pts.iter().map(|p| p.math).collect(),
                            },
                            ChartSeries {
                                name: "GEAS".into(),
                                color: c(SUBJ_GEAS),
                                dashed: false,
                                values: visible_pts.iter().map(|p| p.geas).collect(),
                            },
                            ChartSeries {
                                name: "ELECS".into(),
                                color: c(SUBJ_ELECS),
                                dashed: false,
                                values: visible_pts.iter().map(|p| p.elecs).collect(),
                            },
                            ChartSeries {
                                name: "EST".into(),
                                color: c(SUBJ_EST),
                                dashed: false,
                                values: visible_pts.iter().map(|p| p.est).collect(),
                            },
                        ],
                    };

                    let all_vals: Vec<f64> = series
                        .iter()
                        .flat_map(|s| s.values.iter().flatten().copied())
                        .collect();
                    let raw_min = all_vals.iter().copied().fold(f64::INFINITY, f64::min).min(500.0);
                    let raw_max = all_vals.iter().copied().fold(f64::NEG_INFINITY, f64::max).max(600.0);

                    let mut y_min = (((raw_min - 40.0) / 100.0).floor() * 100.0).max(0.0);
                    let mut y_max = ((raw_max + 40.0) / 100.0).ceil() * 100.0;
                    if y_max - y_min < 200.0 {
                        y_min = (y_min - 50.0).max(0.0);
                        y_max = y_min + 200.0;
                    }
                    let step = (((y_max - y_min) / 4.0) / 50.0).ceil() * 50.0;
                    y_max = y_min + step * 4.0;
                    let y_ticks: Vec<(f64, String)> = (0..=4)
                        .rev()
                        .map(|i| {
                            let v = y_min + step * i as f64;
                            (v, format!("{v:.0}"))
                        })
                        .collect();

                    render_multi_line_chart(
                        x_labels,
                        series,
                        y_min,
                        y_max,
                        y_ticks,
                        Some((500.0, "Base 500".into())),
                        154.0,
                        "No Gauntlet runs recorded yet.",
                    )
                }
            }
        };

        let mut elo_footer = div()
            .pt(px(8.0))
            .border_t_1()
            .border_color(c(BORDER_SUBTLE))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.0));

        if d.chart_tab == ChartTab::GauntletElo {
            let mut pills = div().flex().flex_wrap().items_center().gap(px(8.0));
            for &code in SUBJECTS {
                let (fg, bg, border) = subject_badge_colors(code);
                let val_text = rating_map
                    .get(code)
                    .map(|r| format!("{:.0}", r.rating))
                    .unwrap_or_else(|| "--".to_string());
                pills = pills.child(
                    div()
                        .px(px(7.0))
                        .py(px(2.5))
                        .rounded(px(5.0))
                        .bg(bg)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            div()
                                .text_size(px(9.5))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(fg)
                                .child(code),
                        )
                        .child(
                            div()
                                .text_size(px(9.5))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .child(val_text),
                        ),
                );
            }
            elo_footer = elo_footer.child(pills).child(
                div()
                    .text_size(px(9.5))
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child("Current Elo"),
            );
        } else {
            let overall_acc = d
                .stats
                .accuracy
                .map(|a| format!("{:.1}%", (a * 100.0).clamp(0.0, 100.0)))
                .unwrap_or_else(|| "--".to_string());
            let gran_label = match d.granularity {
                TrendGranularity::Day => "Daily",
                TrendGranularity::Week => "Weekly",
                TrendGranularity::Month => "Monthly",
            };
            elo_footer = elo_footer
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child(format!("{gran_label} view · up to 365d lookback")),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_SECONDARY))
                        .child(format!("Overall accuracy: {overall_acc}")),
                );
        }

        let performance_chart_card = dashboard_card()
            .child(chart_controls)
            .child(chart_body)
            .child(elo_footer);

        // Right (~38%): Study Progress Card
        let total_studied_all = d.stats.total_studied + d.global.mcq_answered;
        let total_cards_all = d
            .global
            .total_cards
            .max(d.global.flashcard_count + d.global.mcq_count);
        let covered_pct = if total_cards_all > 0 {
            ((total_studied_all as f64 / total_cards_all as f64) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let mcq_pct = if d.global.mcq_count > 0 {
            ((d.global.mcq_answered as f64 / d.global.mcq_count as f64) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let fc_pct = if d.global.flashcard_count > 0 {
            ((d.stats.total_studied as f64 / d.global.flashcard_count as f64) * 100.0)
                .clamp(0.0, 100.0)
        } else {
            0.0
        };
        let internalize_pct = if total_studied_all > 0 {
            ((d.global.internalized as f64 / total_studied_all as f64) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };

        let mut mastery_bars = div().flex().flex_col().gap(px(8.0)).w_full().min_w_0();
        for &code in SUBJECTS {
            let (fg, _bg, _border) = subject_badge_colors(code);
            let pct = progress_map
                .get(code)
                .copied()
                .flatten()
                .map(|a| (a * 100.0).clamp(0.0, 100.0))
                .unwrap_or(0.0);
            mastery_bars = mastery_bars.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(10.0))
                            .font_family(FONT_MONO)
                            .child(div().text_color(c(TEXT_SECONDARY)).child(code))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(fg)
                                    .child(format!("{pct:.0}%")),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(5.0))
                            .rounded_full()
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(c(BORDER_SUBTLE))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative((pct / 100.0) as f32))
                                    .rounded_full()
                                    .bg(fg),
                            ),
                    ),
            );
        }

        let study_progress_card = dashboard_card()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(card_title_row("Study Progress", "bar-chart"))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(ACCENT))
                            .child(format!("{covered_pct:.0}% covered")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.5))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(10.0))
                                    .font_family(FONT_MONO)
                                    .child(div().text_color(c(TEXT_MUTED)).child("MCQs Studied"))
                                    .child(
                                        div()
                                            .text_color(c(TEXT_SECONDARY))
                                            .child(format!(
                                                "{} / {}",
                                                d.global.mcq_answered, d.global.mcq_count
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(c(BG_BUTTON_DARK))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative((mcq_pct / 100.0) as f32))
                                            .rounded_full()
                                            .bg(c(INFO)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.5))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(10.0))
                                    .font_family(FONT_MONO)
                                    .child(
                                        div()
                                            .text_color(c(TEXT_MUTED))
                                            .child("Flashcards & Formulas"),
                                    )
                                    .child(
                                        div()
                                            .text_color(c(TEXT_SECONDARY))
                                            .child(format!(
                                                "{} / {}",
                                                d.stats.total_studied, d.global.flashcard_count
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(c(BG_BUTTON_DARK))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative((fc_pct / 100.0) as f32))
                                            .rounded_full()
                                            .bg(c(ACCENT)),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .pt(px(6.0))
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(9.5))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_MUTED))
                            .child("SUBJECT MASTERY"),
                    )
                    .child(mastery_bars),
            )
            .child(
                div()
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(10.0))
                            .font_family(FONT_MONO)
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child("Internalization Rate"),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(ACCENT))
                                    .child(format!("{internalize_pct:.0}%")),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(4.0))
                            .rounded_full()
                            .bg(c(BG_BUTTON_DARK))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative((internalize_pct / 100.0) as f32))
                                    .rounded_full()
                                    .bg(c(ACCENT)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(9.0))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child("MCQs correct or flashcards with ≥2 reps count as mastered."),
                    ),
            );

        let row_2 = div()
            .w_full()
            .flex()
            .flex_row()
            .items_stretch()
            .gap(px(14.0))
            .child(
                div()
                    .w(relative(0.60))
                    .min_w_0()
                    .flex()
                    .child(performance_chart_card),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .child(study_progress_card),
            );

        // ── ROW 3: Session History (Electron Parity) ─────────────────────────
        let total_sessions = d.exam_sessions.len();
        let mut learn_sum = 0.0f64;
        let mut learn_cnt = 0usize;
        let mut test_sum = 0.0f64;
        let mut test_cnt = 0usize;
        let mut peak_pct: Option<(f64, i64, i64)> = None;

        for s in &d.exam_sessions {
            let pct = if s.total > 0 {
                ((s.score as f64 / s.total as f64) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            let is_test = s
                .mode
                .as_deref()
                .map(|m| m.eq_ignore_ascii_case("test"))
                .unwrap_or(false);
            if is_test {
                test_sum += pct;
                test_cnt += 1;
            } else {
                learn_sum += pct;
                learn_cnt += 1;
            }
            if s.total > 0 {
                let replace = peak_pct
                    .map(|(best_p, best_s, _)| pct > best_p || (pct == best_p && s.score > best_s))
                    .unwrap_or(true);
                if replace {
                    peak_pct = Some((pct, s.score, s.total));
                }
            }
        }

        let learn_avg_str = if learn_cnt > 0 {
            format!("{:.1}%", learn_sum / learn_cnt as f64)
        } else {
            "--".to_string()
        };
        let test_avg_str = if test_cnt > 0 {
            format!("{:.1}%", test_sum / test_cnt as f64)
        } else {
            "--".to_string()
        };
        let peak_str = peak_pct
            .map(|(p, sc, tot)| format!("{p:.0}% ({sc}/{tot})"))
            .unwrap_or_else(|| "--".to_string());

        let summary_strip = div()
            .w_full()
            .flex()
            .flex_row()
            .gap(px(10.0))
            .child(session_summary_card(
                "TOTAL SESSIONS",
                format!("{total_sessions}"),
                c(TEXT_PRIMARY),
            ))
            .child(session_summary_card(
                "LEARN MODE AVG",
                learn_avg_str,
                c(ACCENT),
            ))
            .child(session_summary_card(
                "TEST MODE AVG",
                test_avg_str,
                rgba(0x00BFFF_FF).into(),
            ))
            .child(session_summary_card(
                "PEAK SCORE",
                peak_str,
                c(WARN),
            ));

        let mode_filter_pills = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(px(7.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .child(segmented_pill(
                "dash-sess-all",
                "ALL MODES",
                d.session_mode_filter == SessionModeFilter::All,
                cx.listener(|this, _, _, cx| {
                    this.dashboard.session_mode_filter = SessionModeFilter::All;
                    this.dashboard.sessions_limit = 8;
                    cx.notify();
                }),
            ))
            .child(segmented_pill(
                "dash-sess-learn",
                "LEARN MODE",
                d.session_mode_filter == SessionModeFilter::Learn,
                cx.listener(|this, _, _, cx| {
                    this.dashboard.session_mode_filter = SessionModeFilter::Learn;
                    this.dashboard.sessions_limit = 8;
                    cx.notify();
                }),
            ))
            .child(segmented_pill(
                "dash-sess-test",
                "TEST MODE",
                d.session_mode_filter == SessionModeFilter::Test,
                cx.listener(|this, _, _, cx| {
                    this.dashboard.session_mode_filter = SessionModeFilter::Test;
                    this.dashboard.sessions_limit = 8;
                    cx.notify();
                }),
            ));

        let filtered_sessions: Vec<&ExamSessionRow> = d
            .exam_sessions
            .iter()
            .filter(|s| {
                let is_test = s
                    .mode
                    .as_deref()
                    .map(|m| m.eq_ignore_ascii_case("test"))
                    .unwrap_or(false);
                match d.session_mode_filter {
                    SessionModeFilter::All => true,
                    SessionModeFilter::Learn => !is_test,
                    SessionModeFilter::Test => is_test,
                }
            })
            .collect();

        let visible_count = filtered_sessions.len().min(d.sessions_limit);
        let remaining = filtered_sessions.len().saturating_sub(visible_count);

        let mut sessions_list = div().flex().flex_col().gap(px(6.0)).w_full().min_w_0();
        if filtered_sessions.is_empty() {
            let empty_txt = match d.session_mode_filter {
                SessionModeFilter::All => {
                    "No exam sessions recorded yet. Complete a Learn or Test session to see history here."
                }
                SessionModeFilter::Learn => "No Learn Mode sessions recorded yet.",
                SessionModeFilter::Test => "No Test Mode sessions recorded yet.",
            };
            sessions_list = sessions_list.child(
                div()
                    .w_full()
                    .py(px(26.0))
                    .rounded(px(8.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child(empty_txt),
            );
        } else {
            sessions_list = sessions_list.child(
                div()
                    .w_full()
                    .px(px(12.0))
                    .py(px(5.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .text_size(px(9.5))
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(TEXT_MUTED))
                    .child(div().w(px(56.0)).flex_shrink_0().child("MODE"))
                    .child(div().flex_1().min_w_0().child("DECK"))
                    .child(div().w(px(62.0)).flex_shrink_0().child("SUBJECT"))
                    .child(div().w(px(64.0)).flex_shrink_0().text_right().child("SCORE"))
                    .child(div().w(px(108.0)).flex_shrink_0().text_right().child("ACCURACY"))
                    .child(div().w(px(102.0)).flex_shrink_0().text_right().child("DATE"))
                    .child(div().w(px(26.0)).flex_shrink_0()),
            );

            for (row_idx, s) in filtered_sessions.iter().take(visible_count).enumerate() {
                let sess_id = s.id.clone();
                let deck_name = s
                    .topic_name
                    .as_deref()
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or("Practice Session")
                    .to_uppercase();
                let subj_code = s
                    .topic_subject
                    .as_deref()
                    .map(normalize_subject_code)
                    .unwrap_or("MATH");
                let mode_str = s.mode.as_deref().unwrap_or("learn").to_uppercase();
                let is_test = mode_str == "TEST";
                let pct = if s.total > 0 {
                    ((s.score as f64 / s.total as f64) * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };
                let pct_col = accuracy_color(pct);
                let date_str = format_session_date(s.finished_at.as_ref(), s.started_at.as_ref());

                sessions_list = sessions_list.child(
                    div()
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .min_w_0()
                        .child(
                            div()
                                .w(px(56.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.5))
                                        .rounded(px(4.0))
                                        .bg(if is_test {
                                            c(DANGER_TINT)
                                        } else {
                                            c(INFO_TINT)
                                        })
                                        .border_1()
                                        .border_color(if is_test {
                                            c(DANGER)
                                        } else {
                                            c(INFO)
                                        })
                                        .text_size(px(9.0))
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if is_test { c(DANGER) } else { c(INFO) })
                                        .child(mode_str),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .text_color(c(TEXT_PRIMARY))
                                .truncate()
                                .child(deck_name),
                        )
                        .child(
                            div()
                                .w(px(62.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .child(subject_badge(subj_code)),
                        )
                        .child(
                            div()
                                .w(px(64.0))
                                .flex_shrink_0()
                                .text_right()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_SECONDARY))
                                .child(format!("{} / {}", s.score, s.total)),
                        )
                        .child(
                            div()
                                .w(px(108.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .h(px(5.0))
                                        .rounded_full()
                                        .bg(c(BG_BUTTON_DARK))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative((pct / 100.0) as f32))
                                                .rounded_full()
                                                .bg(pct_col),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(34.0))
                                        .flex_shrink_0()
                                        .text_right()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(pct_col)
                                        .child(format!("{pct:.0}%")),
                                ),
                        )
                        .child(
                            div()
                                .w(px(102.0))
                                .flex_shrink_0()
                                .text_right()
                                .text_size(px(10.0))
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_MUTED))
                                .child(date_str),
                        )
                        .child(
                            div()
                                .id(("dash-sess-del", row_idx))
                                .w(px(26.0))
                                .h(px(24.0))
                                .flex_shrink_0()
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|st| st.bg(c(DANGER_TINT)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let id = sess_id.clone();
                                    let res = this
                                        .services
                                        .db
                                        .call_blocking(move |conn| delete_exam_session(conn, &id));
                                    match res {
                                        Ok(()) => {
                                            this.dashboard_refresh();
                                            this.set_toast("Session deleted.", false, cx);
                                        }
                                        Err(e) => {
                                            this.set_toast(
                                                format!("Failed to delete session: {e}"),
                                                true,
                                                cx,
                                            );
                                        }
                                    }
                                    cx.notify();
                                }))
                                .child(icon("trash", 13.0, c(TEXT_MUTED))),
                        ),
                );
            }
        }

        let sessions_card = dashboard_card()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(card_title_row("SESSION HISTORY", "clipboard"))
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child(format!("({total_sessions} Recorded)")),
                            ),
                    )
                    .child(mode_filter_pills),
            )
            .child(summary_strip)
            .child(sessions_list)
            .when(remaining > 0, |this| {
                this.child(
                    div().w_full().flex().justify_center().pt(px(2.0)).child(
                        div()
                            .id("dash-sess-more")
                            .px(px(14.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .text_size(px(10.0))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_SECONDARY))
                            .cursor_pointer()
                            .hover(|st| {
                                st.border_color(c(BORDER_ACCENT)).text_color(c(ACCENT))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dashboard.sessions_limit += 10;
                                cx.notify();
                            }))
                            .child(format!("SHOW MORE ({remaining} REMAINING)")),
                    ),
                )
            });

        // ── Root Scrollable Container ────────────────────────────────────────
        div()
            .id("dashboard-scroll")
            .w_full()
            .h_full()
            .overflow_y_scroll()
            .p(px(22.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(header)
            .child(countdown_banner)
            .child(row_1)
            .child(heatmap_card)
            .child(row_2)
            .child(sessions_card)
    }
}
