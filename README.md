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
    <a href="#build-from-source">Build from Source</a> •
    <a href="#features--screenshots">Screenshots</a> •
    <a href="#performance-rust-gpui-vs-electron">Performance</a> •
    <a href="#rust-port-progress">Port Progress</a> •
    <a href="#os-compatibility">OS Compatibility</a> •
    <a href="#architecture">Architecture</a>
  </p>
</div>

---

**ECEngine `v1.0.0`** is a ground-up **pure-Rust + GPUI** native desktop application for ECE & ECT board exam preparation—combining spaced-repetition flashcards (SM-2), multiple-choice drills (**LooksFam**), a competitive Elo speed-run arena (**Gauntlet**), official 2022 PRC Table of Specifications (ToS) tracking, statistical EDA, **multi-provider BYOK AI** (Groq, Gemini, OpenAI, OpenRouter, Anthropic) + bulk ToS auto-classification, a **Mathway-style KaTeX/LaTeX Equation Editor**, **Workspace Customization**, and in-process Typst A4 PDF exam sheets in a single self-contained native binary.

All decks, diagrams, ratings, and study logs live locally in **SQLite (schema v18)**—100% compatible with legacy `v0.1.x` databases and the **[ECEngine Companion Mobile App](https://github.com/vtajaros/ECEngine-companion-app)**.

![ECEngine v1.0.0 Rust GPUI Dashboard](resources/screenshots/rust/dashboard.png)

> **Building from Source:** Prebuilt native `v1.0.0` packages are not published yet—follow the [Build from Source](#build-from-source) guide below to compile and run the Rust app directly. Users on Windows/macOS who need an installer today can still grab the legacy Electron `v0.1.1` build from [GitHub Releases](https://github.com/vtajaros/ECEngine/releases).

---

## Build from Source

ECEngine `v1.0.0` is a self-contained Rust workspace (`crates/ecengine-core` + `crates/ecengine-app`) with all fonts, icons, audio, SQLite, Typst, and MiTeX statically bundled—no Node.js, Electron, or Chromium required.

### 1. Linux: Install Rust & System Dependencies

Install the stable Rust toolchain via [rustup](https://rustup.rs/):

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Install the native graphics, windowing, and audio development headers for your Linux distribution:

- **Arch / CachyOS / EndeavourOS:**
  ```bash
  sudo pacman -S --needed base-devel pkgconf vulkan-icd-loader alsa-lib libxkbcommon wayland
  ```
- **Ubuntu / Debian / Pop!_OS / Mint:**
  ```bash
  sudo apt update && sudo apt install -y build-essential pkg-config libasound2-dev libxkbcommon-dev libwayland-dev libvulkan-dev
  ```
- **Fedora / RHEL:**
  ```bash
  sudo dnf install -y gcc-c++ pkgconf-pkg-config alsa-lib-devel libxkbcommon-devel wayland-devel vulkan-loader-devel
  ```
- **openSUSE Tumbleweed / Leap:**
  ```bash
  sudo zypper install -y gcc-c++ pkg-config alsa-devel libxkbcommon-devel wayland-devel libvulkan1 vulkan-devel
  ```

### 2. Building from Source on Windows

ECEngine compiles natively on **Windows 10/11 (x86_64)** using GPUI's DirectX 12 backend, native WASAPI audio (`rodio`), and built-in Windows SAPI text-to-speech—no MSYS2 or extra audio/graphics DLLs required.

1. **Install Visual Studio 2022 Build Tools** (or Visual Studio Community):
   - Download [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/).
   - In the installer, select the **Desktop development with C++** workload and ensure the **Windows 10/11 SDK** and **MSVC v143 build tools** components are checked.
2. **Install Rust (MSVC toolchain)** via [rustup-init.exe](https://rustup.rs/):
   - Accept the default `x86_64-pc-windows-msvc` host triple.
3. **Install Git** (if not already installed): `winget install Git.Git`
4. **Clone, Test & Build** (from PowerShell or Windows Terminal):
   ```powershell
   git clone https://github.com/vtajaros/ECEngine.git
   cd ECEngine

   # Run the pure-Rust backend test suite (31 tests)
   cargo test -p ecengine-core

   # Build an optimized standalone Windows executable
   cargo build --release -p ecengine-app

   # Launch ECEngine
   .\target\release\ecengine-app.exe
   ```

> **Windows Data & Config Location:** SQLite databases (`ecengine.sqlite`), `config.json`, and `ece-images/` are stored in `%APPDATA%\ECEngine\`. Existing legacy Electron `v0.1.x` data in that folder is automatically detected and upgraded in place.
>
> **Windows TTS:** Native Windows Speech Synthesis (SAPI) works out of the box—no Piper installation required.

### 3. Clone, Test & Build (Linux / macOS)

```bash
# Clone the repository
git clone https://github.com/vtajaros/ECEngine.git
cd ECEngine

# Run the backend unit & parity test suite (31 tests)
cargo test -p ecengine-core

# Fast development run (line-tables-only debuginfo)
cargo run -p ecengine-app

# Launch directly into a specific tab during development
ECENGINE_START_TAB=analytics cargo run -p ecengine-app

# Optimized, stripped single-binary release (~104 MB)
cargo build --release -p ecengine-app
./target/release/ecengine-app
```

> **First Launch & Data Location:** On first launch, ECEngine automatically initializes a fresh SQLite v18 database in your OS config directory (`~/.config/ECEngine/ecengine.sqlite` on Linux, `~/Library/Application Support/ECEngine/` on macOS, `%APPDATA%\ECEngine\` on Windows). Existing `v0.1.x` databases are detected and upgraded in place with zero data loss.

> **Fast Linux Dev Loop:** Install `mold`, `sccache`, and `cargo-watch` and configure `~/.cargo/config.toml` with `-fuse-ld=mold` and `rustc-wrapper = "sccache"` to cut incremental link times down to ~2s. `Cargo.toml` also sets `opt-level = 2` on dependencies in dev builds and `strip = true`, `lto = "thin"`, `codegen-units = 1` on release builds.

### 4. Optional: Local Neural TTS on Linux (Piper)

On Linux, ECEngine supports offline neural text-to-speech via [Piper](https://github.com/rhasspy/piper) + ALSA (`aplay`).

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

## Features & Screenshots

<table>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/looksfam.png" alt="LooksFam Deck Browser & Obsidian Folder Sidebar" /><br />
      <sub>LooksFam MCQ browser with subject filters &amp; Obsidian-style nested folders</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/printview.png" alt="Native Typst Test Paper View" /><br />
      <sub>Floating Test Paper View &amp; 1:1 Typst A4 PDF exporter with LaTeX math</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/gauntlet.png" alt="Gauntlet Arena Hub" /><br />
      <sub>Gauntlet Arena — Timed &amp; Survival runs with PRC-weighted Elo ratings</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/analytics-tos.png" alt="Analytics and PRC ToS Matrix" /><br />
      <sub>Analytics &amp; EDA — PRC ToS Coverage Matrix (181/181 subtopics)</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/eele-tos.png" alt="2022 EELE Table of Specifications" /><br />
      <sub>Official 2022 PRC EELE Table of Specifications &amp; cognitive blueprint</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/checklist.png" alt="Weighted Review Checklist" /><br />
      <sub>Weighted Review (10%) / Refresher (20%) / Self-Review (70%) tracker</sub>
    </td>
  </tr>
</table>

### Core Study Pillars

- **Unified 3-Font Cyberpunk Typography**: Embedded **Orbitron** (display titles), **Rajdhani** (crisp UI & cards), and **JetBrains Mono** (telemetry, AI explanations, badges, and LaTeX metrics), with a live **Settings** toggle back to System Default.
- **Pure-Rust LaTeX & Mathway-Style Equation Editor**: Hybrid rich-text + **MiTeX + Typst** inline/display SVG math rendering supporting matrices (`pmatrix`, `bmatrix`, `vmatrix`), `cases`, `aligned`, partial derivatives (`\partial`), set/logic operators, ECE phasors/SI units (`\phase{}`, `\SI{}{}`, `\ang{}`), currency `$` protection, and a **7-tab Equation Editor** (*Basic*, *Relations & Sets*, *Calculus*, *Trig & Log*, *Matrices & Cases*, *ECE & Units*, *Greek*) with live Typst SVG preview.
- **Workspace Customization**: Configure custom display titles for the four subjects (`MATH`, `GEAS`, `ELECS`, `EST`) and toggle optional sidebar navigation tabs on or off directly from **Settings → Workspace Customization**.
- **LooksFam & Active Recall (SM-2)**: Partitioned Learn Mode with `RetryIntro` pass, timed Test Mode with 2-stage Summary/Review & `Retry Wrong Items`, session exit guardrails, SM-2 spaced repetition (`Again`/`Hard`/`Good`/`Easy`), Written Mode, and isolated retry drills that protect review schedules.
- **Translucent Obsidian-Style Folder Tree**: Separate `study` and `formula` folder scopes with translucent backdrop styling, recursive multi-level nesting with cycle protection, inline create/rename, right-click context menu, sort/expand-collapse toolbar, and native drag-and-drop.
- **Gauntlet Arena**: Timed & Survival runs over the animated oscilloscope backdrop, card-aligned HUD, `3-2-1-GO!` countdown, 6 PRC-weighted subject Elo tiers (*Insulator → Superconductor*) with tier-colored Rank modal, Rank-Up banners, persisted BGM volume control (`rodio`), and 2-column post-run review.
- **Data Lab & PRC ToS**: Official 2022 EELE 34-topic / 181-subtopic blueprint, weighted Review (10%) / Refresher (20%) / Self-Review (70%) Checklist, and compact 2-column Mastery & Statistical EDA (Elo trajectory, Speed vs. Par, Chi-Square answer position bias, stem length & response time distributions, and endurance curves).
- **Multi-Provider BYOK AI & Bulk ToS Classifier**: Bring your own API key for **Groq**, **Google Gemini**, **OpenAI**, **OpenRouter**, or **Anthropic** (auto-detected by key prefix) for on-demand step-by-step AI explanations with math rendering, plus Gemini `gemini-decision-2` bulk PRC ToS classification with pause/resume/cancel & free-tier pacing, and 1-click **Text Explanation** / **Visual Breakdown** prompt exporters.

---

## Performance: Rust GPUI vs. Electron

Measured directly against a real study database (**293 decks / 11,405 cards**) on Linux (Wayland / Hyprland):

| Metric | Legacy Electron (`v0.1.x`) | Native Rust GPUI (`v1.0.0`) | Improvement |
|---|---|---|---|
| **Distributable Binary** | 151 MB AppImage (~431 MB unpacked) | **104 MB** single stripped binary | **−31%** vs AppImage / **−76%** vs unpacked |
| **Runtime Dependencies** | 820 MB `node_modules/` + Chromium + V8 | **0 MB** external runtime (statically linked) | Self-contained native executable |
| **Cold Start to Window** | ~1.5–3.0s (Chromium + V8 + React hydration) | **0.43 s** (measured to live Wayland frame) | Instant GPU-accelerated launch |
| **Live Memory (RSS)** | ~250–450 MB across 4–6 Chromium processes | **156 MB** single process (293 decks / 11,405 cards) | **~2–3× lower RAM**, zero GC pauses |
| **Core SQLite Parity Suite** | Node.js IPC serialization ↔ `better-sqlite3` | **< 5 ms (`0.00s`)** in-process `rusqlite` (`--release`) | Zero JSON/IPC bridge overhead |
| **A4 PDF Export Engine** | Hidden Chromium `BrowserWindow` + `printToPDF` | Embedded **Typst 0.15 + MiTeX** in-process (< 0.5s) | Zero headless browser overhead |
| **Idle CPU Usage** | Background Chromium/canvas timers | Isolated `BackdropView` GPUI entity (~0% idle app CPU) | Smooth 24fps optional backdrop |

---

## Rust Port Progress

| Subsystem | Status | Details in `v1.0.0` |
|---|---|---|
| **`ecengine-core` Backend** | ✅ Complete | Pure-Rust SQLite (schema v18, transactional migrations, WAL-safe backups, **31/31 tests passing**), SM-2 scheduler, Gauntlet Elo/scoring engine, multi-provider BYOK AI + `gemini-decision-2` bulk ToS classifier, cross-platform TTS, deck JSON/TXT/Quizlet parsers, ZIP backup & companion export. |
| **Dashboard & Telemetry** | ✅ Complete | Compact 2-row bento with live 5-unit (`WKS \| DAYS \| HRS \| MIN \| SEC`) board exam countdown, circular Subject Distribution donut + Elo badges, 7-day SM-2 schedule bars, scrollable Activity Heatmap, and dual-tab Accuracy & Elo line charts. |
| **LooksFam & Flashcards/Formulas** | ✅ Complete | Card-aligned Learn Mode + `RetryIntro`, timed Test Mode + 2-stage Review, exit guardrails, centered Subject Filters (with custom titles), ToS virtual decks, Bookmarks, SM-2 drill, Written Mode, formula `backIsPlainText` & `variables`. |
| **Obsidian-Style Folder Panel** | ✅ Complete | Translucent sidebar over the animated backdrop, multi-level nesting, inline create/rename, right-click context menu, sort/expand-collapse toolbar, native drag-and-drop. |
| **Gauntlet Arena** | ✅ Complete | Timed & Survival modes over animated backdrop, card-aligned HUD, 6 Elo tiers with tier-colored Rank modal, Rank-Up banner, persisted `rodio` BGM volume stepper, 2-column post-run summary with AI Explain, Get Context & card flagging. |
| **Analytics & Statistical EDA** | ✅ Complete | PRC ToS Matrix, card inspector, compact 2-column Mastery & EDA grids, Elo trajectory, Par Benchmark Track, Weak ToS Matrix + inline drill, Endurance & Failure Modes, Chi-Square Answer Position Bias & Stem/Response Time distributions. |
| **EELE ToS & Checklist** | ✅ Complete | Official 2022 EELE blueprint with search highlighting & `23px` Orbitron subject headers, deck/mastery coverage badges, weighted `Review (10%)` / `Refresher (20%)` / `Self-Review (70%)` checklist. |
| **Deck Editor & Equation Editor** | ✅ Complete | MCQ / Flashcard / Formula editor, 7-tab Mathway-style KaTeX/LaTeX Equation Editor with live Typst SVG preview, Format Guide, `Ctrl+B/I/U/Tab`, image attachments, dirty-state `LeaveConfirmModal`. |
| **Workspace Customization** | ✅ Complete | Settings panel for custom Subject Titles (`MATH`, `GEAS`, `ELECS`, `EST`) and toggling optional sidebar navigation tabs on/off. |
| **PrintView & 1:1 Typst PDF** | ✅ Complete | Floating native Test Paper View (`Light`/`Sepia`/`Dark`, `Glossary`/`Table`/`Q&A`, `ANS`/`SOLN`/`KEY`, `Ctrl+F`, lightbox, comfortable page margins) + 1:1 embedded Typst A4 PDF export. |
| **Cross-Platform Packaging** | 🚧 In Progress | Linux Wayland/X11 release binary & cross-platform TTS (Piper / SAPI / `say`) are complete; GitHub Actions release packaging for Windows/macOS installers is next. |

---

## OS Compatibility

| Platform | Rust GPUI (`v1.0.0`) | Audio & SFX (`rodio`) | Local TTS | Notes |
|---|---|---|---|---|
| **Linux (Wayland / Hyprland)** | ✅ **Fully Supported** | ✅ ALSA / PipeWire / PulseAudio | ✅ Piper + `aplay` | Primary tested environment; native Vulkan GPU rendering. |
| **Linux (X11)** | ✅ **Supported** | ✅ ALSA / PipeWire / PulseAudio | ✅ Piper + `aplay` | Enabled alongside Wayland in `gpui_platform`. |
| **Windows (x86_64)** | ✅ **Build from Source** | ✅ Native WASAPI (`rodio`) | ✅ Native Windows SAPI | Builds natively with MSVC + DirectX 12; see [Building from Source on Windows](#2-building-from-source-on-windows). |
| **macOS (Apple Silicon / Intel)** | 🟡 **Build from Source** | ✅ Native CoreAudio (`rodio`) | ✅ Native macOS `say` | GPUI Metal backend + native `say` TTS wired up; signed `.dmg` packaging planned. |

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
├── Cargo.toml                  # Rust workspace manifest (v1.0.0) & dev/release profiles
├── Cargo.lock                  # Reproducible dependency lockfile
├── crates/
│   ├── ecengine-core/          # Pure-Rust backend: SQLite v18, SM-2, Gauntlet, EDA, MiTeX+Typst PDF, Groq AI, Piper TTS
│   └── ecengine-app/           # Native GPUI 0.3 desktop UI: screens, Obsidian folder panel, theme, embedded fonts/icons/audio
├── resources/                  # App icon & Rust UI screenshots
├── CHANGELOG.md
├── LICENSE
└── README.md
```

<details>
<summary><b>🗄️ View SQLite Database Schema (v18 — Shared with Mobile Companion)</b></summary>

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

## License

Licensed under the [MIT License](LICENSE) — © 2026 vtajaros.

---

<div align="center">
  <i>Engineered in Rust for future Electronics Engineers &amp; Electronics Technicians.</i>
</div>
