//! Philippine ECE Licensure Exam (PECE / EELE) Table of Specifications (TOS)
//! static specification + official PRC EE2022-10 item/difficulty breakdown +
//! weighted checklist progress math (10% Review, 20% Refresher, 70% Self-Review).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

const TOS_ITEMS_JSON: &str = include_str!("tos_items.json");

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TosDifficulty {
    pub easy: u16,      // K + C
    pub moderate: u16,  // A
    pub difficult: u16, // An + S + E
    pub k: u16,
    pub c: u16,
    pub a: u16,
    pub an: u16,
    pub s: u16,
    pub e: u16,
}

impl TosDifficulty {
    pub fn total(&self) -> u16 {
        self.easy + self.moderate + self.difficult
    }
}

#[derive(Debug, Clone)]
pub struct TosItemRow {
    pub label: String,
    pub items: u16,
    pub difficulty: TosDifficulty,
}

#[derive(Debug, Clone)]
pub struct TosTopicSpec {
    pub id: String,
    pub name: String,
    pub items: u16,
    pub difficulty: TosDifficulty,
    pub rows: Vec<TosItemRow>,
}

#[derive(Debug, Clone)]
pub struct TosSubjectSpec {
    pub code: String,
    pub label: String,
    pub weight_pct: u8,
    pub total_items: u16,
    pub difficulty: TosDifficulty,
    pub topics: Vec<TosTopicSpec>,
}

#[derive(Debug, Clone)]
pub struct FlatTosSubtopic {
    pub id: String,                // e.g. "MATH-1.1"
    pub subject: &'static str,     // e.g. "MATH"
    pub code: String,              // e.g. "1.1"
    pub name: &'static str,        // e.g. "1.1 Functions, Continuity, Limits"
    pub parent_topic_id: &'static str,
    pub parent_topic_name: &'static str,
}

/// Computes canonical subtopic ID matching Electron `tosClassification.ts` (e.g. `"MATH-1.1"`).
pub fn subtopic_id(subject_code: &str, subtopic_name: &str) -> String {
    let code = subtopic_name
        .split_whitespace()
        .next()
        .unwrap_or(subtopic_name);
    format!("{subject_code}-{code}")
}

/// Returns all PRC ToS decimal subtopics across all 4 subjects in canonical order.
pub fn all_tos_subtopics() -> Vec<FlatTosSubtopic> {
    let mut out = Vec::with_capacity(200);
    for subj in TOS_DATA {
        for topic in subj.topics {
            for &sub in topic.subtopics {
                let code = sub.split_whitespace().next().unwrap_or("").to_string();
                let id = format!("{}-{}", subj.code, code);
                out.push(FlatTosSubtopic {
                    id,
                    subject: subj.code,
                    code,
                    name: sub,
                    parent_topic_id: topic.id,
                    parent_topic_name: topic.name,
                });
            }
        }
    }
    out
}

#[derive(Deserialize, Default)]
struct RawLevels {
    #[serde(default, rename = "K")]
    k: u16,
    #[serde(default, rename = "C")]
    c: u16,
    #[serde(default, rename = "A")]
    a: u16,
    #[serde(default, rename = "An")]
    an: u16,
    #[serde(default, rename = "S")]
    s: u16,
    #[serde(default, rename = "E")]
    e: u16,
}

impl RawLevels {
    fn to_diff(&self) -> TosDifficulty {
        TosDifficulty {
            easy: self.k + self.c,
            moderate: self.a,
            difficult: self.an + self.s + self.e,
            k: self.k,
            c: self.c,
            a: self.a,
            an: self.an,
            s: self.s,
            e: self.e,
        }
    }
}

#[derive(Deserialize)]
struct RawRow {
    label: String,
    #[serde(default)]
    items: Option<u16>,
    #[serde(default)]
    levels: Option<RawLevels>,
}

#[derive(Deserialize)]
struct RawTopic {
    id: String,
    name: String,
    #[serde(default)]
    items: Option<u16>,
    #[serde(default, rename = "derivedLevels")]
    derived_levels: Option<RawLevels>,
    #[serde(default)]
    rows: Vec<RawRow>,
}

#[derive(Deserialize, Default)]
struct RawTierTotals {
    #[serde(default, rename = "easy_KC")]
    easy_kc: u16,
    #[serde(default, rename = "moderate_A")]
    moderate_a: u16,
    #[serde(default, rename = "difficult_AnSE")]
    difficult_anse: u16,
}

#[derive(Deserialize)]
struct RawSubject {
    label: String,
    #[serde(rename = "weightPct")]
    weight_pct: u8,
    #[serde(rename = "totalItems")]
    total_items: u16,
    #[serde(default, rename = "pdfTotals")]
    pdf_totals: Option<RawLevels>,
    #[serde(default, rename = "pdfTierTotals")]
    pdf_tier_totals: Option<RawTierTotals>,
    topics: Vec<RawTopic>,
}

#[derive(Deserialize)]
struct RawTosRoot {
    subjects: HashMap<String, RawSubject>,
}

static EXAM_SPECS: OnceLock<Vec<TosSubjectSpec>> = OnceLock::new();

/// Parses and caches the official PRC EE2022-10 Table of Specifications item & difficulty matrix.
pub fn tos_exam_specs() -> &'static [TosSubjectSpec] {
    EXAM_SPECS
        .get_or_init(|| {
            let parsed: RawTosRoot =
                serde_json::from_str(TOS_ITEMS_JSON).expect("embedded tos_items.json must parse");
            let order = ["MATH", "ELECS", "GEAS", "EST"];
            let mut out = Vec::with_capacity(4);
            for code in order {
                if let Some(raw) = parsed.subjects.get(code) {
                    let topics: Vec<TosTopicSpec> = raw
                        .topics
                        .iter()
                        .map(|t| {
                            let rows: Vec<TosItemRow> = t
                                .rows
                                .iter()
                                .map(|r| TosItemRow {
                                    label: r.label.clone(),
                                    items: r.items.unwrap_or(0),
                                    difficulty: r
                                        .levels
                                        .as_ref()
                                        .map(RawLevels::to_diff)
                                        .unwrap_or_default(),
                                })
                                .collect();
                            let diff = t
                                .derived_levels
                                .as_ref()
                                .map(RawLevels::to_diff)
                                .unwrap_or_default();
                            TosTopicSpec {
                                id: t.id.clone(),
                                name: t.name.clone(),
                                items: t.items.unwrap_or_else(|| diff.total()),
                                difficulty: diff,
                                rows,
                            }
                        })
                        .collect();
                    let subject_diff = if let Some(ref pt) = raw.pdf_totals {
                        pt.to_diff()
                    } else if let Some(ref tt) = raw.pdf_tier_totals {
                        TosDifficulty {
                            easy: tt.easy_kc,
                            moderate: tt.moderate_a,
                            difficult: tt.difficult_anse,
                            ..Default::default()
                        }
                    } else {
                        let mut sum = TosDifficulty::default();
                        for t in &topics {
                            sum.easy += t.difficulty.easy;
                            sum.moderate += t.difficulty.moderate;
                            sum.difficult += t.difficulty.difficult;
                        }
                        sum
                    };
                    out.push(TosSubjectSpec {
                        code: code.to_string(),
                        label: raw.label.clone(),
                        weight_pct: raw.weight_pct,
                        total_items: raw.total_items,
                        difficulty: subject_diff,
                        topics,
                    });
                }
            }
            out
        })
        .as_slice()
}

pub fn tos_subject_spec(code: &str) -> Option<&'static TosSubjectSpec> {
    tos_exam_specs().iter().find(|s| s.code == code)
}

pub fn tos_topic_spec(topic_id: &str) -> Option<&'static TosTopicSpec> {
    tos_exam_specs()
        .iter()
        .flat_map(|s| s.topics.iter())
        .find(|t| t.id == topic_id)
}

#[derive(Debug, Clone, Copy)]
pub struct TosTopic {
    pub id: &'static str,
    pub name: &'static str,
    pub subtopics: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct TosSubject {
    pub code: &'static str,
    pub label: &'static str,
    pub weight: u8,
    pub schedule: &'static str,
    pub topics: &'static [TosTopic],
}

/// Canonical checklist storage key matching Electron `useChecklistStore.ts`:
/// `"${subjectCode}::${subtopicName}"`.
pub fn checklist_key(subject_code: &str, subtopic_name: &str) -> String {
    format!("{subject_code}::{subtopic_name}")
}

/// Computes weighted completion percentage (0.0..=100.0) across a set of `(subject_code, subtopic_name)` pairs:
/// 10% Review + 20% Refresher + 70% Self-Review (exact Electron `TOSTracker.tsx` weights).
pub fn weighted_checklist_progress(
    items: &[(&str, &str)],
    reviewed: &HashMap<String, bool>,
    refresher: &HashMap<String, bool>,
    self_review: &HashMap<String, bool>,
) -> f64 {
    if items.is_empty() {
        return 0.0;
    }
    let mut sum = 0.0;
    for &(code, sub) in items {
        let key = checklist_key(code, sub);
        if reviewed.get(&key).copied().unwrap_or(false) {
            sum += 0.10;
        }
        if refresher.get(&key).copied().unwrap_or(false) {
            sum += 0.20;
        }
        if self_review.get(&key).copied().unwrap_or(false) {
            sum += 0.70;
        }
    }
    (sum / items.len() as f64) * 100.0
}

pub fn subject_weighted_progress(
    subject: &TosSubject,
    reviewed: &HashMap<String, bool>,
    refresher: &HashMap<String, bool>,
    self_review: &HashMap<String, bool>,
) -> f64 {
    let mut pairs = Vec::new();
    for topic in subject.topics {
        for sub in topic.subtopics {
            pairs.push((subject.code, *sub));
        }
    }
    weighted_checklist_progress(&pairs, reviewed, refresher, self_review)
}

pub fn overall_weighted_progress(
    reviewed: &HashMap<String, bool>,
    refresher: &HashMap<String, bool>,
    self_review: &HashMap<String, bool>,
) -> f64 {
    let mut total_weight = 0.0;
    let mut weighted_sum = 0.0;
    for subj in TOS_DATA {
        let w = subj.weight as f64;
        total_weight += w;
        weighted_sum += subject_weighted_progress(subj, reviewed, refresher, self_review) * w;
    }
    if total_weight > 0.0 {
        weighted_sum / total_weight
    } else {
        0.0
    }
}

pub fn total_subtopic_count() -> usize {
    TOS_DATA
        .iter()
        .flat_map(|s| s.topics.iter())
        .map(|t| t.subtopics.len())
        .sum()
}

pub const TOS_DATA: &[TosSubject] = &[
    TosSubject {
        code: "MATH",
        label: "Mathematics",
        weight: 20,
        schedule: "Day 1 · AM",
        topics: &[
            TosTopic {
                id: "MATH-1.0",
                name: "1.0 Differential Calculus",
                subtopics: &[
                    "1.1 Functions, Continuity, Limits",
                    "1.2 Derivatives and Its Applications",
                    "1.3 Higher-Order Derivatives",
                    "1.4 Parametric Equations",
                    "1.5 Partial Differentiation",
                ],
            },
            TosTopic {
                id: "MATH-2.0",
                name: "2.0 Integral Calculus",
                subtopics: &[
                    "2.1 Integration Concepts/Formulas",
                    "2.2 Integration Techniques",
                    "2.3 Improper Integrals",
                    "2.4 Application of Integral",
                    "2.5 Multiple Integration and its Application",
                ],
            },
            TosTopic {
                id: "MATH-3.0",
                name: "3.0 Differential Equation",
                subtopics: &[
                    "3.1 First-Order, First-Degree ODE and its Application",
                    "3.2 Higher-Order ODE and its Application",
                    "3.3 Laplace Transforms, Inverses, and its Applications",
                ],
            },
            TosTopic {
                id: "MATH-4.0",
                name: "4.0 Advanced Engineering Mathematics for ECE",
                subtopics: &[
                    "4.1 Complex Numbers and its Applications",
                    "4.2 Series and Transforms (Power Series, Bessel, Legendre, Fourier Series; Fourier Transforms)",
                    "4.3 Partial Differential Equations",
                    "4.4 Simultaneous Linear and Non-Linear Equations",
                    "4.5 Numerical Differentiation, Integration and Optimization",
                ],
            },
            TosTopic {
                id: "MATH-5.0",
                name: "5.0 Engineering Data Analysis",
                subtopics: &[
                    "5.1 Obtaining Data",
                    "5.2 Statistical Sampling, Distribution, and Intervals",
                    "5.3 Test of Hypothesis",
                    "5.4 Regression and Correlation",
                    "5.5 Design of Experiments",
                ],
            },
            TosTopic {
                id: "MATH-6.0",
                name: "6.0 Electromagnetics",
                subtopics: &[
                    "6.1 Vector Analysis",
                    "6.2 Directional Derivative, Gradient, Divergence, Curl",
                    "6.3 Integral Theorems (Green's, Divergence, Stokes')",
                ],
            },
            TosTopic {
                id: "MATH-7.0",
                name: "7.0 Signals, Spectra & Signal Processing",
                subtopics: &["7.1 Z-Transforms", "7.2 Convolution", "7.3 Correlation"],
            },
            TosTopic {
                id: "MATH-8.0",
                name: "8.0 Feedback and Control Systems",
                subtopics: &[
                    "8.1 Pole and Zero Determination",
                    "8.2 Transient Response",
                    "8.3 Block Diagram and Signal Flow",
                ],
            },
        ],
    },
    TosSubject {
        code: "ELECS",
        label: "Electronics Engineering",
        weight: 30,
        schedule: "Day 1 · PM",
        topics: &[
            TosTopic {
                id: "ELECS-1.0",
                name: "1.0 DC Electrical Circuits",
                subtopics: &[
                    "1.1 Resistive Network",
                    "1.2 Mesh and Node Equations",
                    "1.3 Network Theorems",
                    "1.4 Transient Analysis",
                    "1.5 Solution to DC Network Problems",
                ],
            },
            TosTopic {
                id: "ELECS-2.0",
                name: "2.0 AC Electrical Circuits",
                subtopics: &[
                    "2.1 Solution to AC Network Problems",
                    "2.2 Impedance and Admittance",
                    "2.3 Resonance",
                    "2.4 Power in AC Circuits",
                    "2.5 Two-Port Network Parameters and Transfer Function",
                ],
            },
            TosTopic {
                id: "ELECS-3.0",
                name: "3.0 Electromagnetics",
                subtopics: &[
                    "3.1 Steady Electric and Magnetic Fields",
                    "3.2 Dielectric and Magnetic Materials",
                    "3.3 Coupled and Magnetic Circuits",
                    "3.4 Time-Varying Fields and Maxwell's Equations",
                ],
            },
            TosTopic {
                id: "ELECS-4.0",
                name: "4.0 Electronic Devices and Circuits",
                subtopics: &[
                    "4.1 Diode Wave Shaping and Special Diode Applications",
                    "4.2 BJT and FET Small Signal Analysis",
                    "4.3 Diode Equivalent Circuits",
                    "4.4 Voltage Multipliers, Power Supply, Voltage Regulation",
                    "4.5 Bipolar Junction Transistor and FET",
                ],
            },
            TosTopic {
                id: "ELECS-5.0",
                name: "5.0 Electronic Circuit Analysis and Design",
                subtopics: &[
                    "5.1 BJT and FET Frequency Response",
                    "5.2 Cascade and Cascode Connections",
                    "5.3 Current Mirrors and Current Sources",
                    "5.4 Differential and Operational Amplifiers",
                    "5.5 Feedback Systems, Oscillators, and Filters",
                ],
            },
            TosTopic {
                id: "ELECS-6.0",
                name: "6.0 Electronic Systems and Design",
                subtopics: &[
                    "6.1 SCRs, UJT, PUT, TRIAC, DIAC, and Thyristors",
                    "6.2 Optoelectronic Devices and Sensors",
                    "6.3 Transducers, Data Acquisition, and Interfacing",
                    "6.4 Programmable Logic Controllers",
                    "6.5 Building Management Systems and HVAC Controls",
                    "6.6 Security, Safety, and Surveillance Systems",
                ],
            },
            TosTopic {
                id: "ELECS-7.0",
                name: "7.0 Logic Circuits and Switching Theory",
                subtopics: &[
                    "7.1 Boolean Algebra and Logic Gates",
                    "7.2 Minimization of Combinational Logic Circuits",
                    "7.3 Sequential Logic Circuits",
                    "7.4 Algorithmic State Machine (ASM)",
                    "7.5 Asynchronous Sequential Logic",
                ],
            },
            TosTopic {
                id: "ELECS-8.0",
                name: "8.0 Microprocessor and Microcontroller Systems",
                subtopics: &[
                    "8.1 Microprocessor Unit",
                    "8.2 Memory Subsystem",
                    "8.3 I/O Subsystem",
                    "8.4 Instruction Set Architecture and Assembly Programming",
                    "8.5 Microcontrollers",
                ],
            },
            TosTopic {
                id: "ELECS-9.0",
                name: "9.0 Feedback and Control Systems",
                subtopics: &[
                    "9.1 Block Diagram and Signal Flow Graphs",
                    "9.2 LTI Systems and Transient Analysis",
                    "9.3 System Modeling and Transfer Function",
                    "9.4 Poles, Zeros, Root Locus, and Stability Analysis",
                    "9.5 Steady State Analysis and Frequency Response",
                ],
            },
        ],
    },
    TosSubject {
        code: "GEAS",
        label: "General Engineering & Applied Sciences",
        weight: 20,
        schedule: "Day 2 · AM",
        topics: &[
            TosTopic {
                id: "GEAS-1.0",
                name: "1.0 Chemistry for Engineers",
                subtopics: &[
                    "1.1 Energy",
                    "1.2 Chemistry of Engineering Materials",
                    "1.3 Chemistry of Nanomaterials",
                    "1.4 Chemistry of the Environment",
                ],
            },
            TosTopic {
                id: "GEAS-2.0",
                name: "2.0 Physics for Engineers",
                subtopics: &[
                    "2.1 Work, Energy and Power",
                    "2.2 Impulse and Momentum",
                    "2.3 Kinematics",
                    "2.4 Dynamics",
                    "2.5 Rotation and Dynamic of Rotation",
                    "2.6 Elasticity",
                    "2.7 Oscillations and Waves",
                    "2.8 Fluids",
                    "2.9 Heat Transfer",
                    "2.10 Electrostatics, Electricity, Magnetism, Optics",
                ],
            },
            TosTopic {
                id: "GEAS-3.0",
                name: "3.0 Engineering Economics",
                subtopics: &[
                    "3.1 Engineering Economics Terms",
                    "3.2 Money-Time Relationship and Equivalence",
                    "3.3 Basic Economy Study Methods",
                    "3.4 Decisions Under Certainty",
                    "3.5 Decisions Recognizing Risk",
                    "3.6 Decision Admitting Uncertainty",
                ],
            },
            TosTopic {
                id: "GEAS-4.0",
                name: "4.0 Engineering Management",
                subtopics: &[
                    "4.1 Evolution of Management Theory",
                    "4.2 Management and Its Functions",
                    "4.3 Planning, Leading, Organizing, Controlling",
                    "4.4 Managing Product and Service Operations",
                    "4.5 Managing Marketing and Finance Functions",
                ],
            },
            TosTopic {
                id: "GEAS-5.0",
                name: "5.0 Technopreneurship 101",
                subtopics: &[
                    "5.1 Introduction, Ethics, Social Responsibility",
                    "5.2 Customers and Value Proposition",
                    "5.3 Market Identification and Analysis",
                    "5.4 Creating Competitive Advantage",
                    "5.5 Business Models and Intellectual Property",
                    "5.6 Execution and Business Plan",
                    "5.7 Financial Analysis and Accounting Basics",
                    "5.8 Raising Capital",
                ],
            },
            TosTopic {
                id: "GEAS-6.0",
                name: "6.0 Physics 2",
                subtopics: &[
                    "6.1 Thermodynamics",
                    "6.2 Electricity and Magnetism",
                    "6.3 EM Induction and Inductance",
                    "6.4 AC Circuits",
                    "6.5 Optics and Atomic/Nuclear Physics",
                ],
            },
            TosTopic {
                id: "GEAS-7.0",
                name: "7.0 Materials Science and Engineering",
                subtopics: &[
                    "7.1 Atomic Structure and Interatomic Bonding",
                    "7.2 Structure of Crystalline Materials",
                    "7.3 Imperfections in Solids",
                    "7.4 Diffusion in Solids",
                    "7.5 Mechanical Properties of Metals",
                    "7.6 Metal Alloys, Ceramics, Polymers, Composites",
                    "7.7 Electrical, Dielectric, Magnetic, Optical Properties",
                ],
            },
            TosTopic {
                id: "GEAS-8.0",
                name: "8.0 Computer Programming",
                subtopics: &[
                    "8.1 Object Oriented Programming and UML",
                    "8.2 Object Oriented Analysis and Design",
                    "8.3 Programming Language Fundamentals",
                    "8.4 Exception Handling",
                    "8.5 Graphical User Interface Programming",
                ],
            },
            TosTopic {
                id: "GEAS-9.0",
                name: "9.0 Environment Science and Engineering",
                subtopics: &[
                    "9.1 Nature and Ecology",
                    "9.2 Natural Systems and Resources",
                    "9.3 Environmental Concerns and Crises",
                    "9.4 Environmental Impact Assessment",
                    "9.5 Sustainable Development",
                ],
            },
            TosTopic {
                id: "GEAS-10.0",
                name: "10.0 ECE Laws, Contracts, Ethics, Standards and Safety",
                subtopics: &[
                    "10.1 Laws, Obligations and Contracts",
                    "10.2 Pledge of ECE and CSC Guidelines",
                    "10.3 Board Examination Rules",
                    "10.4 Regulating the ECE Profession (PRC)",
                    "10.5 Other ECE Related Statutes",
                    "10.6 Safety Standards and PEC Codes",
                ],
            },
            TosTopic {
                id: "GEAS-11.0",
                name: "11.0 CAD",
                subtopics: &[
                    "11.1 Introduction to CAD Software",
                    "11.2 Snapping and Construction Elements",
                    "11.3 Dimensioning, Plotting and Image Input",
                ],
            },
        ],
    },
    TosSubject {
        code: "EST",
        label: "Electronics Systems & Technologies",
        weight: 30,
        schedule: "Day 2 · PM",
        topics: &[
            TosTopic {
                id: "EST-1.0",
                name: "1.0 Signals, Spectra, Signal Processing",
                subtopics: &[
                    "1.1 Classification and Characteristics of Signals",
                    "1.2 Sampling Theorem and Aliasing",
                    "1.3 Difference Equations for FIR and IIR Filters",
                    "1.4 Convolution and Correlation",
                    "1.5 Z-Transforms and Pole-Zero-Gain Filters",
                    "1.6 Fourier Transforms and Filtering",
                ],
            },
            TosTopic {
                id: "EST-2.0",
                name: "2.0 Principles of Communications",
                subtopics: &[
                    "2.1 Introduction to Communications Systems",
                    "2.2 Noise and Amplitude Modulation",
                    "2.3 Single-Sideband Techniques",
                    "2.4 Frequency Modulation",
                    "2.5 Radio Receivers",
                    "2.6 Radiation and Propagation of Waves",
                    "2.7 Pulse Modulation and Digital Modulation",
                    "2.8 Broadband Communication Systems",
                ],
            },
            TosTopic {
                id: "EST-3.0",
                name: "3.0 Digital Communications",
                subtopics: &[
                    "3.1 Introduction to Digital Communications",
                    "3.2 Digital Transmission",
                    "3.3 PAM, PWM, PPM, Pulse Code Modulation",
                    "3.4 ASK, FSK, PSK, QAM",
                    "3.5 Basics of Information Theory and Error Detection",
                    "3.6 FDM, TDM, WDM, FDMA, CDMA, TDMA",
                ],
            },
            TosTopic {
                id: "EST-4.0",
                name: "4.0 Transmission and Antenna Systems",
                subtopics: &[
                    "4.1 Transmission Line Circuits",
                    "4.2 Losses, Parameters, and Matching",
                    "4.3 Smith Chart",
                    "4.4 Radio Wave Propagation",
                    "4.5 Power Density and Field Strength Calculations",
                    "4.6 Antenna Systems",
                    "4.7 Waveguides and Fiber Optics",
                ],
            },
            TosTopic {
                id: "EST-5.0",
                name: "5.0 Electronics 3: Electronic Systems and Design",
                subtopics: &[
                    "5.1 SCRs, UJT, PUT, TRIAC, DIAC, and Thyristors",
                    "5.2 Optoelectronic Devices and Sensors",
                    "5.3 Transducers and Interfacing Techniques",
                    "5.4 Programmable Logic Controllers",
                    "5.5 Building Management Systems (HVAC, Security, Audio-Video, Fire and Life Safety, SCADA)",
                ],
            },
            TosTopic {
                id: "EST-6.0",
                name: "6.0 Data Communications",
                subtopics: &[
                    "6.1 Introduction and Categories of Data Communications",
                    "6.2 Configurations and Network Topology",
                    "6.3 Transmission Modes and Synchronization",
                    "6.4 Network Components (Terminals, Multiplexers, Concentrators, FEP, Serial Interface)",
                    "6.5 Security and Cryptography",
                    "6.6 OSI Model and TCP/IP Architecture",
                    "6.7 SNA, Character and Bit-Oriented Protocols",
                    "6.8 LAN, MAN, WAN, GAN, ISDN, B-ISDN",
                ],
            },
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tos_weights_sum_to_100_and_checklist_math_matches() {
        let weight_sum: u32 = TOS_DATA.iter().map(|s| s.weight as u32).sum();
        assert_eq!(weight_sum, 100);
        assert!(total_subtopic_count() >= 150);

        let specs = tos_exam_specs();
        assert_eq!(specs.len(), 4);
        for s in specs {
            assert_eq!(s.total_items, 100, "{} total items", s.code);
            assert_eq!(s.difficulty.total(), 100, "{} difficulty sum", s.code);
        }
        assert_eq!(all_tos_subtopics().len(), total_subtopic_count());

        let mut rev = HashMap::new();
        let mut refr = HashMap::new();
        let mut self_r = HashMap::new();
        let k = checklist_key("MATH", "1.1 Functions, Continuity, Limits");
        rev.insert(k.clone(), true);
        refr.insert(k.clone(), true);
        self_r.insert(k, true);
        let pct = weighted_checklist_progress(
            &[("MATH", "1.1 Functions, Continuity, Limits")],
            &rev,
            &refr,
            &self_r,
        );
        assert!((pct - 100.0).abs() < 1e-6);
    }
}
