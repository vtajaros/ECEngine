<div align="center">
  <img src="resources/ecengine_icon.png" alt="ECEngine Logo" width="110" />
  <h1>⚡ ECEngine</h1>
  <p><strong>Native Rust offline-first study command center for the Philippine Electronics Engineering (ECE) &amp; ECT Licensure Exams.</strong></p>

  <p>
    <img src="https://img.shields.io/badge/version-1.0.0-00FF41.svg?style=flat-square" alt="version 1.0.0" />
    <img src="https://img.shields.io/badge/Rust-Pure%20Native-DEA584.svg?style=flat-square&logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/UI-GPUI%200.3-00FF41.svg?style=flat-square" alt="GPUI 0.3" />
    <img src="https://img.shields.io/badge/Math%20%26%20PDF-Typst%200.15%20%2B%20MiTeX-239DAD.svg?style=flat-square" alt="Typst + MiTeX" />
    <img src="https://img.shields.io/badge/SQLite-Local--First%20(v18)-003B57.svg?style=flat-square&logo=sqlite" alt="SQLite" />
    <img src="https://img.shields.io/badge/license-MIT-00FF41.svg?style=flat-square" alt="MIT License" />
  </p>

  <p>
    <a href="#rust-port-progress">Port Progress</a> •
    <a href="#performance-rust-gpui-vs-electron">Performance</a> •
    <a href="#os-compatibility">OS Compatibility</a> •
    <a href="#features--screenshots">Screenshots</a> •
    <a href="#building--running-rust-v100">Build &amp; Run</a> •
    <a href="#architecture">Architecture</a> •
    <a href="#legacy-electron-reference">Legacy Electron</a>
  </p>
</div>

---

**ECEngine `v1.0.0`** is a ground-up **pure-Rust + GPUI** native desktop rewrite of ECEngine—combining spaced-repetition flashcards (SM-2), multiple-choice drills (**LooksFam**), a competitive Elo speed-run arena (**Gauntlet**), official 2022 PRC Table of Specifications (ToS) tracking, statistical EDA, Groq AI explanations, and in-process Typst A4 PDF exam sheets in a single self-contained native binary.

All decks, diagrams, ratings, and study logs live locally in **SQLite (schema v18)**—100% compatible with the legacy Electron app (`v0.1.x`) and the **[ECEngine Companion Mobile App](https://github.com/vtajaros/ECEngine-companion-app)**.

![ECEngine v1.0.0 Rust GPUI Dashboard](resources/screenshots/rust/dashboard.png)

> **Legacy Reference Retained:** The original Electron + React + TypeScript implementation remains in `src/` and `electron/` for functional/visual parity reference and legacy Windows/macOS builds while cross-platform Rust packaging is finalized.

---

## Performance: Rust GPUI vs. Electron

Measured directly on this repository against a real study database (**293 decks / 11,405 cards**) on Linux (Wayland / Hyprland):

| Metric | Legacy Electron (`v0.1.x`) | Native Rust GPUI (`v1.0.0`) | Improvement |
|---|---|---|---|
| **Distributable Binary** | 151 MB AppImage (~431 MB unpacked) | **104 MB** single stripped binary | **−31%** vs AppImage / **−76%** vs unpacked |
| **Runtime Dependencies** | 820 MB `node_modules/` + Chromium + V8 | **0 MB** external runtime (statically linked) | Self-contained native executable |
| **Cold Start to Window** | ~1.5–3.0s (Chromium + V8 + React hydration) | **0.43 s** (measured to live Wayland frame) | Instant GPU-accelerated launch |
| **Live Memory (RSS)** | ~250–450 MB across 4–6 Chromium processes | **156 MB** single process (293 decks / 11,405 cards loaded) | **~2–3× lower RAM**, zero GC pauses |
| **Core SQLite Parity Suite** | Node.js IPC serialization ↔ `better-sqlite3` | **< 5 ms (`0.00s`)** in-process `rusqlite` (`--release`) | Zero JSON/IPC bridge overhead |
| **A4 PDF Export Engine** | Spawns hidden Chromium `BrowserWindow` + `printToPDF` | Embedded **Typst 0.15 + MiTeX** in-process (< 0.5s) | Zero headless browser overhead |
| **Idle CPU Usage** | Background Chromium/canvas timers | Isolated `BackdropView` GPUI entity (~0% idle app CPU) | Smooth 24fps optional backdrop |

---

## Rust Port Progress

ECEngine `v1.0.0` (`feat/rust-native-ui`) has achieved full core & UI parity with the Electron app and introduces several native upgrades:

| Subsystem | Status | Highlights in `v1.0.0` |
|---|---|---|
| **`ecengine-core` Backend** | ✅ Complete | Pure-Rust SQLite (schema v18, 20/20 unit & parity tests passing), SM-2 scheduler, Gauntlet Elo/scoring engine, deck JSON/TXT/Quizlet parsers, ZIP backup & companion export. |
| **Dashboard & Telemetry** | ✅ Complete | Board exam countdown, circular Subject Distribution donut + Elo tier badges, 7-day SM-2 schedule bars, full-width GitHub-style **Study-Time Activity Heatmap** (`0H–2H+`, Today/Exam/Pre-Board markers), dual-tab Accuracy & Elo multi-line chart. |
| **LooksFam (MCQ Engine)** | ✅ Complete | Learn Mode (partitioned rounds + retry queue), timed Test Mode, ToS Topics virtual decks, Bookmarks, adaptive 2×2 / stacked choice layouts, `ScrollText` Test Paper View trigger. |
| **Flashcards & Formulas (SM-2)** | ✅ Complete | Full SM-2 rating flow (`Again`/`Hard`/`Good`/`Easy`), keyboard hotkeys, Written Mode, formula `backIsPlainText` & `variables` rendering, per-card summary breakdown + Drill Weak Cards. |
| **Obsidian-Style Folder Tree** | ✅ Complete | Separate `study` and `formula` folder scopes, recursive multi-level nesting with cycle protection, inline create/rename, right-click context menu, sort/expand-collapse toolbar, native drag-and-drop for folders & decks. |
| **Gauntlet Arena** | ✅ Complete | Timed & Survival modes, `3-2-1-GO!` countdown, 6 PRC-weighted Elo tiers (*Insulator → Superconductor*), Rank-Up promotion banner, persisted BGM volume stepper (`rodio`), post-run tactical review with AI Explain, Get Context, and card flagging. |
| **Analytics & Statistical EDA** | ✅ Complete | PRC ToS Coverage Matrix (34 parent / 181 subtopics), inline card inspector, Elo trajectory line chart, Par Benchmark Track for Speed vs. Par, Weak ToS Matrix with 1-click drill, Endurance histogram, 4×4 Answer Position Contingency Heatmap. |
| **EELE ToS & Checklist** | ✅ Complete | Official 2022 EELE blueprint with search highlighting, inline deck/mastery coverage badges, weighted Review (10%) / Refresher (20%) / Self-Review (70%) checklist with clickable subject filter cards. |
| **Deck Authoring & Editor** | ✅ Complete | MCQ / Flashcard / Formula authoring, live Format Guide + math snippet palette, `Ctrl+B/I/U/Tab` shortcuts, image attachments, live dirty-state leave guard (`LeaveConfirmModal`), clean Add Decks reset. |
| **PrintView & 1:1 Typst PDF** | ✅ Complete | Floating native Test Paper View window (`Light`/`Sepia`/`Dark`, `Glossary`/`Table`/`Q&A`, `ANS`/`SOLN`/`KEY` toggles, `Ctrl+F` search, image lightbox) + 1:1 embedded **Typst 0.15 + MiTeX** A4 PDF export using the unified 3-font stack (`Orbitron`, `Rajdhani`, `JetBrains Mono`). |
| **AI Explain & Get Context** | ✅ Complete | On-demand Groq AI explanations rendered in `JetBrains Mono` with native Typst/MiTeX SVG math pills + rate-limit telemetry, plus dual **Get Context** split-button (**Text Explanation** & **Visual Breakdown**). |
| **Cross-Platform Packaging** | 🚧 In Progress | Linux Wayland/X11 release binary is built and verified; Windows & macOS target-gating, native SAPI/`say` TTS backends, and GitHub Actions release builds are next on the roadmap. |

---

## OS Compatibility

| Platform | Rust GPUI (`v1.0.0`) | Audio & SFX (`rodio`) | Local TTS | Legacy Electron (`v0.1.1`) | Notes |
|---|---|---|---|---|---|
| **Linux (Wayland / Hyprland)** | ✅ **Fully Supported** | ✅ ALSA / PipeWire / PulseAudio | ✅ Piper + `aplay` | ✅ `.AppImage` | Primary tested environment; native Vulkan GPU rendering. |
| **Linux (X11)** | ✅ **Supported** | ✅ ALSA / PipeWire / PulseAudio | ✅ Piper + `aplay` | ✅ `.AppImage` | Enabled alongside Wayland in `gpui_platform`. |
| **Windows (x86_64)** | 🟡 **Pending Target Gate** | ✅ Native WASAPI (`rodio`) | 🚧 Planned (Windows SAPI) | ✅ `.exe` Installer | `ecengine-core` & GPUI (DirectX) support Windows; needs target-gated Linux features in `crates/ecengine-app/Cargo.toml` + CI verification. |
| **macOS (Apple Silicon / Intel)** | 🟡 **Pending Target Gate** | ✅ Native CoreAudio (`rodio`) | 🚧 Planned (`say` / AVSpeech) | ✅ `.dmg` Installer | GPUI (Metal) supports macOS natively; needs target-gated Linux features + CI verification. |

> **Database Portability:** Both the Rust `v1.0.0` app and the legacy Electron `v0.1.x` app read and write the exact same SQLite schema (`v18`). You can switch between them or export directly to the Android Companion app without losing progress.

---

## Features & Screenshots

### Native Rust GPUI `v1.0.0` Interface

<table>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/looksfam-printview.png" alt="LooksFam, Obsidian Folder Sidebar, and Native Typst PrintView" /><br />
      <sub>LooksFam browser, Obsidian-style nested folders &amp; floating Typst Test Paper View</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/analytics-tos.png" alt="Analytics and PRC ToS Matrix" /><br />
      <sub>Analytics &amp; EDA — PRC ToS Coverage Matrix (181/181 subtopics mapped)</sub>
    </td>
  </tr>
  <tr>
    <td colspan="2" align="center">
      <img src="resources/screenshots/rust/deck-editor.png" alt="Native Rust Deck Editor" width="85%" /><br />
      <sub>Deck Editor with ToS tagging, source tags, bulk import, and unsaved-changes guard</sub>
    </td>
  </tr>
</table>

### Core Study Pillars

- **Unified 3-Font Cyberpunk Typography**: Embedded **Orbitron** (display titles), **Rajdhani** (crisp UI & cards), and **JetBrains Mono** (metrics, AI explanations, badges, and LaTeX telemetry), with a live **Settings** toggle back to System Default.
- **Pure-Rust LaTeX & ECE Math Engine**: Hybrid rich-text + **MiTeX + Typst** inline/display SVG math rendering with ECE symbol normalization (`\phase{}`, `\SI{}{}`, `\ang{}`), currency `$` protection, and a 2,048-entry render cache.
- **LooksFam & Active Recall (SM-2)**: Partitioned Learn Mode, timed Test Mode, SM-2 spaced repetition (`Again`/`Hard`/`Good`/`Easy`), Written Mode, and isolated retry drills that protect review schedules.
- **Gauntlet Arena**: Timed & Survival runs, 6 PRC-weighted subject Elo tiers (*Insulator → Superconductor*), adaptive BGM with persisted volume control, and tactical post-run review.
- **Data Lab & PRC ToS**: Official 2022 EELE 34-topic / 181-subtopic blueprint, weighted Review/Refresher/Self-Review checklist, and full statistical EDA (Elo trajectory, Speed vs. Par, Chi-Square answer balance, Z-score outliers, and endurance curves).
- **Groq AI & Dual Get Context**: On-demand step-by-step AI explanations with math rendering and live rate-limit monitoring, plus 1-click **Text Explanation** and **Visual Breakdown** prompt exporters for ChatGPT, Claude, or Gemini.

<details>
<summary><b>📸 View Legacy Electron v0.1.x Feature Gallery (Reference)</b></summary>

<table>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/flashcard-study-sm2.png" alt="SM-2 Flashcard Study" /><br />
      <sub>Active Recall SM-2 Flashcard Study</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/gauntlet-mode-hub.png" alt="Gauntlet Arena Hub" /><br />
      <sub>Gauntlet Arena Hub &amp; Live Rank Telemetry</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/eele-tos-syllabus-breakdown.png" alt="EELE ToS Syllabus" /><br />
      <sub>2022 EELE Table of Specifications</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/ai-explanation-breakdown.png" alt="Groq AI Breakdown" /><br />
      <sub>Groq AI Step-by-Step Explanation</sub>
    </td>
  </tr>
</table>

</details>

---

## Building & Running (Rust `v1.0.0`)

### Prerequisites (Linux)

- **Rust** stable toolchain (`rustup` — edition 2021)
- **Vulkan GPU drivers** + Wayland/X11 & ALSA development libraries:
  - **Arch / CachyOS / EndeavourOS:** `sudo pacman -S base-devel vulkan-icd-loader alsa-lib libxkbcommon wayland`
  - **Ubuntu / Debian:** `sudo apt install build-essential pkg-config libasound2-dev libxkbcommon-dev libwayland-dev libvulkan-dev`
  - **Fedora:** `sudo dnf install gcc-c++ pkgconf-pkg-config alsa-lib-devel libxkbcommon-devel wayland-devel vulkan-loader-devel`

### Commands

```bash
# 1. Clone the repository and switch to the Rust native branch
git clone https://github.com/vtajaros/ECEngine.git
cd ECEngine
git checkout feat/rust-native-ui

# 2. Run the backend unit & parity test suite (20 tests)
cargo test -p ecengine-core

# 3. Run in fast development mode (line-tables-only debuginfo)
cargo run -p ecengine-app

# 4. Build the optimized, stripped single-binary release (~104 MB)
cargo build --release -p ecengine-app
./target/release/ecengine-app
```

> **Build Profile Optimization:** The workspace `Cargo.toml` configures `[profile.dev]` with `debug = "line-tables-only"` (and `debug = false` for dependencies) to keep dev builds fast and disk usage low, while `[profile.release]` enables `strip = true`, `lto = "thin"`, and `codegen-units = 1` for a lean release binary.

### 🔊 Optional: Linux Neural TTS Setup (Piper)

On Linux, ECEngine uses [Piper](https://github.com/rhasspy/piper) + ALSA (`aplay`) for local neural TTS.

<details>
<summary><b>Install Piper &amp; Download a Voice Model</b></summary>

**Arch / Manjaro / EndeavourOS:**
```bash
yay -S piper-tts-bin alsa-utils
```

**Ubuntu / Debian / Fedora / openSUSE:**
```bash
wget https://github.com/rhasspy/piper/releases/latest/download/piper_linux_x86_64.tar.gz
tar -xzf piper_linux_x86_64.tar.gz && sudo cp -r piper/* /usr/local/
rm -rf piper piper_linux_x86_64.tar.gz
```

**Download recommended voice (`en_US-ryan-medium`):**
```bash
mkdir -p ~/.local/share/piper-voices && cd ~/.local/share/piper-voices
wget https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/ryan/medium/en_US-ryan-medium.onnx
wget https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/ryan/medium/en_US-ryan-medium.onnx.json
```

ECEngine automatically discovers `.onnx` voices in `~/.local/share/piper-voices/` (configurable in **Settings → Reading Voice**).

</details>

---

## Quick Reference

<details>
<summary><b>📝 Formatting &amp; LaTeX Cheatsheet</b></summary>

| Syntax | Description | Output |
|---|---|---|
| `**text**` (`Ctrl+B`) | Bold | **text** |
| `*text*` (`Ctrl+I`) | Italic | *text* |
| `__text__` (`Ctrl+U`) | Underline | <u>text</u> |
| `x^2` / `R_L` | Single-char super/subscript | x², R<sub>L</sub> |
| `10^{-8}` / `V_{out}` | Multi-char super/subscript | 10⁻⁸, V<sub>out</sub> |
| `e^(v - u)` / `f_(n + 1)` | Parenthesized super/subscript | e<sup>(v - u)</sup>, f<sub>(n + 1)</sub> |
| `$\sin\theta$` | Inline LaTeX (MiTeX + Typst) | $\sin\theta$ |
| `$$E = mc^2$$` | Display equation | $$E = mc^2$$ |
| `\phase{30}` | Electrical phasor / angle | $\angle 30^{\circ}$ |
| `\SI{10}{k\Omega}` | SI unit formatting | $10\text{ k}\Omega$ |

</details>

<details>
<summary><b>⌨️ Flashcard Study Hotkeys</b></summary>

| Key | Action | Behavior |
|---|---|---|
| `Space` / `↑` / `↓` | **Flip Card** | Toggle Front / Back |
| `1` / `2` / `3` / `4` | **SM-2 Rating** | `Again` (`<1m`), `Hard` (`~5m`), `Good` (`~10m`), `Easy` (`4d+`) |
| `Space` / `Enter` | **Next Card** | Advance after rating |
| `←` / `→` | **Prev / Skip** | Navigate without rating |
| `F` | **Swap Term / Def** | Toggle study direction |

</details>

<details>
<summary><b>📄 Plain-Text Bulk Import Format</b></summary>

Separate questions with a blank line:

```text
Q: What is the unit of magnetic flux density?
A: Weber
B: Tesla
C: Henry
D: Maxwell
ANS: B
```

</details>

---

## Architecture

ECEngine `v1.0.0` is a two-crate Rust workspace where the GPU-accelerated **GPUI** frontend (`ecengine-app`) calls directly into the pure-Rust core library (`ecengine-core`) with zero IPC bridge overhead.

```mermaid
flowchart LR
    subgraph App ["ecengine-app (GPUI 0.3 Native UI)"]
        Screens["Screens & Modals\n(Dashboard, LooksFam, Gauntlet, Analytics, Editor, PrintView)"]
        Backdrop["Isolated BackdropView Entity"]
        Audio["rodio SFX & Adaptive BGM"]
    end
    subgraph Core ["ecengine-core (Pure Rust Engine)"]
        DB["DbWorker (rusqlite v18)"]
        Math["MiTeX + Typst 0.15\n(SVG Math & A4 PDF)"]
        Engines["SM-2, Gauntlet Elo,\nEDA Analytics, Parsers"]
        Integrations["Groq AI (reqwest/rustls),\nPiper TTS, ZIP Companion Sync"]
    end
    Screens --> DB --> SQLite[("ecengine.sqlite")]
    Screens --> Math
    Screens --> Engines
    Screens --> Integrations
```

### Project Structure

```text
ecengine/
├── Cargo.toml                  # Rust workspace manifest (v1.0.0) & optimized dev/release profiles
├── crates/
│   ├── ecengine-core/          # Pure-Rust backend: SQLite v18, SM-2, Gauntlet, EDA, MiTeX+Typst PDF, Groq AI, Piper TTS
│   └── ecengine-app/           # Native GPUI 0.3 desktop UI: screens, Obsidian folder panel, theme, embedded fonts & icons
├── content/                    # Seed JSON deck files
├── scripts/                    # DB seeder & Python ToS auto-classifier
├── resources/                  # App icons & README screenshots (rust/ + legacy Electron)
├── electron/                   # [Legacy v0.1.x] Electron main process, preload IPC & migrations
└── src/                        # [Legacy v0.1.x] React 18 + Vite + TypeScript frontend reference
```

<details>
<summary><b>🗄️ View SQLite Database Schema (v18 — Shared by Rust, Electron & Mobile Companion)</b></summary>

```sql
-- Decks / Topics
CREATE TABLE topics (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  subject TEXT NOT NULL,
  description TEXT DEFAULT '',
  parent_id TEXT REFERENCES topics(id),
  order_index INTEGER DEFAULT 0,
  tags TEXT DEFAULT '[]',
  folder_name TEXT DEFAULT 'Uncategorized',
  folder_id TEXT REFERENCES folders(id) ON DELETE SET NULL,
  is_favorite BOOLEAN DEFAULT 0,
  default_tos_topic_id TEXT,
  created_at INTEGER DEFAULT (strftime('%s', 'now'))
);

-- Cards (MCQ, Flashcard, Formula)
CREATE TABLE cards (
  id TEXT PRIMARY KEY,
  topic_id TEXT NOT NULL REFERENCES topics(id) ON DELETE CASCADE,
  type TEXT NOT NULL,            -- 'mcq' | 'flashcard' | 'formula'
  data TEXT NOT NULL,            -- JSON payload
  difficulty TEXT DEFAULT 'medium',
  tags TEXT DEFAULT '[]',
  tos_topic_id TEXT,             -- e.g. 'ELECS-1.1'
  is_custom BOOLEAN DEFAULT 0,
  order_index INTEGER DEFAULT 0,
  created_at INTEGER DEFAULT (strftime('%s', 'now'))
);

-- SM-2 Spaced Repetition Progress
CREATE TABLE progress (
  card_id TEXT PRIMARY KEY REFERENCES cards(id) ON DELETE CASCADE,
  ease_factor REAL DEFAULT 2.5,
  interval INTEGER DEFAULT 1,
  repetitions INTEGER DEFAULT 0,
  next_review TEXT,
  last_reviewed TEXT,
  correct_count INTEGER DEFAULT 0,
  total_count INTEGER DEFAULT 0,
  last_result TEXT
);

-- Nested Folder Hierarchy
CREATE TABLE folders (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  parent_id TEXT REFERENCES folders(id),
  order_index INTEGER DEFAULT 0,
  scope TEXT NOT NULL DEFAULT 'study' -- 'study' | 'formula'
);

-- Activity, Exams & Attempt Telemetry
CREATE TABLE study_activity (
  day TEXT PRIMARY KEY,
  count INTEGER DEFAULT 0,
  time_spent INTEGER DEFAULT 0,
  correct_count INTEGER DEFAULT 0,
  total_count INTEGER DEFAULT 0
);

CREATE TABLE exam_sessions (
  id TEXT PRIMARY KEY,
  topic_id TEXT,
  mode TEXT,
  started_at TEXT,
  finished_at TEXT,
  score INTEGER DEFAULT 0,
  total INTEGER DEFAULT 0,
  answers TEXT DEFAULT '{}'
);

CREATE TABLE attempt_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  ts INTEGER NOT NULL,
  day TEXT NOT NULL,
  card_id TEXT NOT NULL,
  topic_id TEXT,
  subject TEXT,
  card_type TEXT,
  mode TEXT NOT NULL,            -- 'learn' | 'flashcard' | 'test'
  correct INTEGER NOT NULL,
  quality INTEGER,
  response_ms INTEGER
);

-- Gauntlet Runs, Answers, Elo Ratings & Pool Controls
CREATE TABLE gauntlet_runs (
  id TEXT PRIMARY KEY,
  started_at INTEGER NOT NULL,
  ended_at INTEGER NOT NULL,
  mode TEXT NOT NULL,            -- 'timed' | 'survival'
  config TEXT NOT NULL,
  rated INTEGER NOT NULL DEFAULT 0,
  score INTEGER NOT NULL,
  answered INTEGER NOT NULL,
  correct INTEGER NOT NULL,
  wrong INTEGER NOT NULL,
  skipped INTEGER NOT NULL,
  best_streak INTEGER NOT NULL,
  duration_ms INTEGER NOT NULL,
  end_reason TEXT NOT NULL,
  ratings_before TEXT,
  ratings_after TEXT,
  subject_breakdown TEXT
);

CREATE TABLE gauntlet_answers (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  run_id TEXT NOT NULL,
  seq INTEGER NOT NULL,
  card_id TEXT NOT NULL,
  subject TEXT NOT NULL,
  chosen INTEGER,
  answer_index INTEGER NOT NULL,
  outcome TEXT NOT NULL,         -- 'correct' | 'wrong' | 'skipped' | 'timeout'
  time_ms INTEGER NOT NULL,
  par_ms INTEGER NOT NULL,
  points INTEGER NOT NULL,
  streak_after INTEGER NOT NULL,
  choices TEXT,
  answered_at INTEGER NOT NULL
);

CREATE TABLE gauntlet_ratings (
  subject TEXT PRIMARY KEY,      -- 'MATH' | 'GEAS' | 'ELECS' | 'EST'
  rating REAL NOT NULL,
  answers INTEGER NOT NULL DEFAULT 0,
  peak REAL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE gauntlet_flagged_cards (
  card_id TEXT PRIMARY KEY REFERENCES cards(id) ON DELETE CASCADE,
  reason TEXT,
  flagged_at INTEGER NOT NULL
);

CREATE TABLE gauntlet_allowed_cards (
  card_id TEXT PRIMARY KEY,
  allowed_at INTEGER NOT NULL
);

CREATE TABLE gauntlet_daily_review_elo (
  subject TEXT NOT NULL,
  date TEXT NOT NULL,
  gained REAL NOT NULL DEFAULT 0,
  PRIMARY KEY (subject, date)
);
```

</details>

---

## Legacy Electron Reference

The original Electron + React + TypeScript codebase (`v0.1.1`) is preserved in `src/` and `electron/` as a live parity reference and fallback for Windows/macOS users until native Rust installers are published.

- **Prebuilt Electron Installers (`v0.1.1`)**: Download `.exe`, `.dmg`, or `.AppImage` from [GitHub Releases](https://github.com/vtajaros/ECEngine/releases).
- **Running Legacy Electron Locally**:

<details>
<summary><b>Node.js / Electron Development Commands</b></summary>

Requires **Node.js `v20.x` / `v22.x` LTS** and C++ build tools (`better-sqlite3`).

```bash
npm install
npm rebuild better-sqlite3
npm run seed
npx electron-rebuild -f
npm run dev
```

</details>

---

## License

Licensed under the [MIT License](LICENSE) — © 2026 vtajaros.

---

<div align="center">
  <i>Engineered in Rust for future Electronics Engineers &amp; Electronics Technicians.</i>
</div>
