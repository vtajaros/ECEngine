<div align="center">
  <img src="resources/ecengine_icon.png" alt="ECEngine Logo" width="110" />
  <h1>⚡ ECEngine</h1>
  <p><strong>Native Rust offline-first study command center for the Philippine Electronics Engineering (ECE) &amp; ECT Licensure Exams.</strong></p>

  <p>
    <img src="https://img.shields.io/badge/version-1.0.2-00FF41.svg?style=flat-square" alt="version 1.0.2" />
    <img src="https://img.shields.io/badge/Rust-Pure%20Native-DEA584.svg?style=flat-square&logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/UI-GPUI%200.3-00FF41.svg?style=flat-square" alt="GPUI 0.3" />
    <img src="https://img.shields.io/badge/Math%20%26%20PDF-Typst%200.15%20%2B%20MiTeX-239DAD.svg?style=flat-square" alt="Typst + MiTeX" />
    <img src="https://img.shields.io/badge/SQLite-Local--First%20(v19)-003B57.svg?style=flat-square&logo=sqlite" alt="SQLite" />
    <img src="https://img.shields.io/badge/license-MIT-00FF41.svg?style=flat-square" alt="MIT License" />
  </p>

  <p>
    <a href="#features">Features</a> •
    <a href="#tutorial-creating--importing-decks">Deck Creation Tutorial</a> •
    <a href="#building-from-source">Building from Source</a> •
    <a href="#local-first-storage--compatibility">Storage &amp; Compatibility</a> •
    <a href="#performance">Performance</a> •
    <a href="#architecture">Architecture</a>
  </p>
</div>

---

**ECEngine `v1.0.2`** is a ground-up **pure-Rust + GPUI** native desktop application for ECE &amp; ECT licensure exam preparation—unifying multiple-choice drills (**LooksFam**), SM-2 spaced-repetition **Flashcards &amp; Formulas**, **Full Anki `.apkg` Import &amp; Export**, a competitive Elo speed-run arena (**Gauntlet**), **Analytics, Card Search &amp; Statistical EDA**, the official **2022 PRC EELE ToS &amp; Weighted Checklist**, a live **WYSIWYG Math Editor &amp; Split-Grid Virtual Keyboard** with Typst math rendering and in-process A4 PDF export, **Multi-Deck JSON Export/Import**, **Workspace Profiles**, **BYOK Multi-Provider AI**, an **In-App Self-Updater**, and a built-in **Focus Timer &amp; Pomodoro Drawer** in a single self-contained native binary.

All decks, diagrams, audio clips, ratings, and study logs live locally in **SQLite (schema v19)**—backward-compatible with existing `v0.1.x` / `v1.0.x` databases and the **[ECEngine Companion Mobile App](https://github.com/vtajaros/ECEngine-companion-app)**.

![ECEngine v1.0.2 Rust GPUI Dashboard](resources/screenshots/rust/dashboard.png)

> **Downloads &amp; Releases:** Prebuilt binaries for **Linux (`x86_64` `.tar.gz`)**, **Windows (`x86_64` `ECEngine-v1.0.2.exe` / `.zip`)**, and **macOS (`arm64` `.dmg`)** with `SHA256SUMS.txt` are published on **[GitHub Releases](https://github.com/vtajaros/ECEngine/releases)**, or you can compile natively via [Building from Source](#building-from-source). Windows SmartScreen and macOS Gatekeeper may display an unsigned-app prompt on first launch because community builds are currently unsigned.

---

## Features

<table>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/looksfam.png" alt="LooksFam Deck Browser & Obsidian Folder Sidebar" /><br />
      <sub><b>LooksFam</b> — MCQ browser with 5-subject filters, bookmarks &amp; nested folders</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/printview.png" alt="Native Typst Test Paper View" /><br />
      <sub><b>Test Paper View (PrintView)</b> — Floating exam sheet &amp; 1:1 Typst A4 PDF exporter</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/flashcards.png" alt="SM-2 Flashcards Browser" /><br />
      <sub><b>SM-2 Flashcards</b> — Active recall decks with mastery progress &amp; folder tree</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/formulas.png" alt="Formulas Deck Browser" /><br />
      <sub><b>Formula Studio</b> — Dedicated LaTeX equation decks with Drill &amp; Preview modes</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/gauntlet.png" alt="Gauntlet Arena Hub" /><br />
      <sub><b>Gauntlet Arena</b> — Timed &amp; Survival runs with 7-tier QUANTUM Elo ladder</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/analytics-tos.png" alt="Analytics and PRC ToS Matrix" /><br />
      <sub><b>Analytics &amp; EDA</b> — PRC ToS Coverage Matrix, Full-Text Card Search &amp; card inspector</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/math-editor.png" alt="Live WYSIWYG Math Editor and Virtual Keyboard" /><br />
      <sub><b>WYSIWYG Math Editor</b> — Live structural equations &amp; split-grid virtual keyboard</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/anki-import.png" alt="Anki .apkg Import Preview Modal" /><br />
      <sub><b>Anki `.apkg` Import &amp; Export</b> — Legacy &amp; modern Zstd/protobuf decks, cloze &amp; media</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/eele-tos.png" alt="2022 EELE Table of Specifications" /><br />
      <sub><b>EELE ToS</b> — Official 2022 PRC syllabus &amp; Bloom cognitive blueprint</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/checklist.png" alt="Weighted Review Checklist" /><br />
      <sub><b>Weighted Checklist</b> — Review (10%) / Refresher (20%) / Self-Review (70%) readiness</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/focus-timer.png" alt="Built-In Focus Timer & Pomodoro Drawer" /><br />
      <sub><b>Focus Timer (`Ctrl+T`)</b> — Classic/Progressive Pomodoro, custom timers &amp; Quick Command Bar</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/settings.png" alt="Workspace Profiles & Settings" /><br />
      <sub><b>Settings &amp; Profiles</b> — Exam countdown, custom subjects, color pickers &amp; backups</sub>
    </td>
  </tr>
</table>

---

### Detailed Feature Breakdown

#### 1. Dashboard & Study Telemetry
- **Live Exam Target Countdown**: Track weeks, days, hours, minutes, and seconds to your board exam and optional preboard date right from the top bar.
- **5-Subject Distribution & Mastery**: Instant breakdown of decks and mastery across all five default subjects (**`MATH`**, **`GEAS`**, **`ELECS`**, **`EST`**, **`ECT`**) plus any custom subjects you add.
- **7-Day SM-2 Review Schedule**: Visualizes cards **Due Now**, **New**, and scheduled **Later** across the upcoming week with one-click launch into review.
- **Full-Week Activity Heatmap**: Scrollable 7-day-labeled (`Sun`–`Sat`) study calendar tracking daily review intensity, total hours logged, active days, and current study streak.
- **Accuracy & Gauntlet Elo Trends**: Toggle between daily/weekly/monthly **Accuracy Trend** and **Gauntlet Elo** trajectories, filterable by individual subject.

#### 2. LooksFam (MCQ Learn & Test Engine)
- **Partitioned Learn Mode**: Breaks large decks into focused rounds with an automatic **`RetryIntro`** pass for missed items until every question in the round is mastered.
- **Timed Test Mode & 2-Stage Review**: Simulates board exam pressure with a summary screen, per-question answer breakdown, and one-click **`Retry Wrong Items`** to drill only what you missed.
- **PRC ToS Virtual Decks**: Switch from *Custom Decks* to *ToS Topics* to study dynamically assembled decks grouped by official PRC syllabus subtopics—even if your questions live across multiple custom decks.
- **Bookmarks & Obsidian-Style Nested Folders**: Bookmark tricky problems for targeted review, and organize decks into an infinitely nestable folder tree (`study` &amp; `formula` scopes) with drag-and-drop nesting, filtering, and active-session exit guardrails.

#### 3. SM-2 Flashcards & Formula Studio
- **True SM-2 Spaced Repetition**: Rate recall with **`Again`**, **`Hard`**, **`Good`**, or **`Easy`** (`1`–`4` keys) to automatically compute ease factors and optimal next-review intervals.
- **Vertical Flip, Written Mode & Term Swap**: Smooth vertical card flip (`Space` / `↑` / `↓`), active **Written Mode** for typed recall, **`F`** to swap front/back, favorites filtering, and an optional **`Include MCQ`** toggle to drill MCQs as flashcards.
- **Dedicated Formula Studio**: Purpose-built for engineering equations—stores LaTeX expressions alongside structured **variable breakdowns** (`L`, `C`, `\Gamma`, etc.) and supports both rapid **Drill** mode and clean **Preview** mode.

#### 4. Gauntlet Arena (Competitive Elo Speed-Run)
- **Time Trial & Survival Modes**: Launch into high-stakes speed drills with a `3-2-1-GO!` countdown, streak multipliers, skip credits (`S`), and pause guardrails (`P`).
- **7-Tier QUANTUM Elo Ladder**: Climb from *Insulator → Semiconductor → Conductor → Copper → Silver → Superconductor → Quantum (2400+)* using a progressive rank-scaled scoring curve. Overall Elo automatically ignores 0-answer subjects so unstarted subjects never drag down your rank.
- **Smart 24-Hour Cooldown Sampler**: Stratified question sampling blends weak, unseen, and spaced-review cards across built-in and custom subjects while enforcing a 24-hour cooldown to prevent repetitive memorization.
- **Multi-Topic ToS Filter & Post-Run Review**: Target specific PRC ToS subtopics, enjoy adaptive `rodio` background music with independent volume control, and inspect every answer in a 2-column post-run review screen.

#### 5. Analytics, Card Search & Statistical EDA
- **PRC ToS Coverage Matrix & Card Search**: Maps your entire card library across all **34 PRC topics / 181 subtopics**, highlighting coverage percentages, unclassified items, per-subtopic accuracy, an inline **Card Inspector**, and a **Card Search** view with subject, card-type, and classification filters.
- **Mastery Analytics**: Track subject-by-subject mastery, Elo progression, and **Speed vs. Par** response timing.
- **Built-In Statistical EDA**: Run data-science diagnostics directly on your study history—including **Chi-Square answer-position bias** checks, distribution statistics, stem-length and response-time histograms, and endurance/failure-mode curves.

#### 6. Official 2022 PRC EELE ToS & Weighted Checklist
- **Complete 2022 Syllabus Blueprint**: Browse all 4 ECE board subjects, 34 topics, and 181 subtopics with official PRC item counts and Bloom cognitive difficulty breakdowns (*Easy / Moderate / Difficult*).
- **Weighted Readiness Tracker**: Track your board exam preparation using a 3-stage weighted formula—**Review (10%)**, **Refresher (20%)**, and **Self-Review (70%)**—with per-subject progress bars, instant search, and batch *Check All* controls.

#### 7. Live WYSIWYG Math Editor, Split-Grid Virtual Keyboard & Typst Rendering
- **Interactive Structural Math AST (`Σ Math`)**: Type fractions (`/`), superscripts (`^`), subscripts (`_`), roots, definite/indefinite integrals, logs with custom bases, and resizable matrices directly in live Computer Modern Math typography—with inline `\command` completion and a **Mathway-inspired split-grid virtual keyboard** (*Basic*, *Trigo*, *Calculus*, *Matrix*, *Greek*, and *abc* QWERTY).
- **In-Process MiTeX + Typst 0.15**: Renders crisp, transparent SVG math natively with zero browser engine—supporting matrices, `cases`, `aligned` blocks, ECE phasors &amp; SI units (`\phase{}`, `\SI{}{}`, `\ang{}`), and automatic currency `$` protection.
- **Configurable Typography**: Tune math scale (`0.8×–2.5×`) and bold rendering (`katex_scale` / `katex_bold`) in Settings.

#### 8. Full Anki `.apkg` Import & Export
- **Universal `.apkg` Importer**: Supports both legacy (`collection.anki2` / `anki21`) and modern Zstd + protobuf (`collection.anki21b`) Anki packages with a live **Import Preview Modal**, nested `Parent::Child` folder hierarchy creation, cloze deletion expansion, local image &amp; audio media storage, duplicate policies (`Skip` / `Update` / `Copy`), and optional SM-2 scheduling import tracked via `anki_import_map`.
- **Universal `.apkg` Exporter**: Export selected ECEngine flashcards, formulas, and MCQs (with embedded images/audio and optional SM-2 scheduling) to Anki 2.1 `.apkg` packages compatible with Anki Desktop, AnkiDroid, and AnkiMobile.

#### 9. Test Paper View (PrintView) & 1:1 A4 PDF Export
- **Floating Exam Sheet Window**: Open any deck in a dedicated native Test Paper window with **`Light` / `Sepia` / `Dark`** themes, **`Glossary` / `Table` / `Q&A`** layouts, toggleable **`ANS` / `SOLN` / `KEY`** overlays, zoom controls, `Ctrl+F`/`Cmd+F` inline search, and an image lightbox.
- **In-Process Typst A4 PDF Export**: Generate print-ready A4 exam papers with full LaTeX math and diagrams (including native `.webp`, `.png`, `.jpg`, `.gif`, and `.svg` images) in under half a second—no external LaTeX installation required.

#### 10. Built-In Focus Timer & Pomodoro Drawer (`Ctrl+T`)
- **Classic & Progressive Pomodoro**: Run standard work/break intervals or **Progressive** sessions with chunk checkpoints and soft caps, plus visual `HR:MIN:SEC` custom timers and quick sprint presets.
- **Opt-In Quick Command Bar**: Type natural shortcuts like `25m math`, `1h30m mock`, `pomo 50/10`, or `pomo prog 10/30/5` directly into the drawer to launch sessions instantly.
- **Zero-Overhead Architecture**: Isolated `FocusDrawerView` and sidebar `FocusDockView` entities keep idle CPU near 0%, with gentle `rodio` chimes and daily focus totals persisted in `ui_state.json`.

#### 11. Workspace Profiles, BYOK Multi-Provider AI, Self-Updater & Safe Backups
- **Workspace Profiles & Custom Subjects**: Start with 5 default subjects (**`MATH`**, **`GEAS`**, **`ELECS`**, **`EST`**, **`ECT`**), rename titles, pick custom hex colors via the native square ColorPicker, add custom subjects, hide/remove built-in slots, and manage per-profile **Source Tags** (`Textbook`, `Self-Made`, `Lab Notes`, `Practice`, `Formula Sheet`, etc.).
- **BYOK Multi-Provider AI**: Bring your own API key for **Groq**, **Google Gemini**, **OpenAI**, **OpenRouter**, or **Anthropic** (auto-detected by key prefix and stored in `0o600` `config.json`) for on-demand step-by-step math explanations and bulk PRC ToS classification with pause/resume/cancel and free-tier pacing.
- **In-App Self-Updater & Custom Dark Titlebar**: Automatic startup update checks with a changelog preview modal, live download progress, fail-closed `SHA256SUMS.txt` verification, atomic binary replacement, plus a custom dark titlebar (auto-hidden on Hyprland/tiling WMs) and `Alt+Enter` / `F11` window shortcuts.
- **Multi-Deck JSON Transfer & WAL-Safe Backups**: Export or import selective multi-deck JSON bundles with conflict resolution (`New` / `Identical` / `Conflict` → `Overwrite` or `Copy`) while preserving ToS tags, or create full online WAL-safe `ecengine.sqlite` + `ece-images.zip` backups for the Companion Mobile App.

---

## Tutorial: Creating & Importing Decks

ECEngine gives you **four fast ways** to build your study library: manual authoring in the **Add Decks** editor, bulk plain-text paste (with automatic **Quizlet** conversion), **Anki `.apkg` import**, or multi-deck **JSON** import.

![ECEngine Add Decks & Deck Editor](resources/screenshots/rust/editor.png)

### Step 1 — Configure Deck Metadata (Left Panel)
1. Click **Add Decks** in the left sidebar (or click **+ Add MCQ deck** / **+ New deck** / **+ New formula deck** from LooksFam, Flashcards, or Formulas).
2. Enter a clear **Deck Title** (e.g., *AM and FM Modulation*) and an optional short **Description**.
3. Choose a **Folder / Category** from the dropdown (you can also drag-and-drop decks into nested folders later from the right-hand Folders panel).
4. Pick a **Subject** pill (**`MATH`**, **`GEAS`**, **`ELECS`**, **`EST`**, **`ECT`**, or any custom subject you created in Settings).
5. *(Optional)* Set a **Default ToS Topic (PRC Syllabus)** so every new card in this deck automatically maps to that PRC subtopic in Analytics &amp; ToS Virtual Decks, and add **Source Tags** (e.g., `Textbook`, `Self-Made`, `Lab Notes`) for filtering.

### Step 2 — Choose Your Deck Type (Right Panel)
At the top of the right pane, select the card format for your deck:
- **`MCQ SET`**: 4-choice multiple-choice questions (`Choice A`–`Choice D`) with a selected answer radio button, optional explanation/derivation, and optional question/solution images.
- **`FLASHCARD SET`**: Front/Back active-recall cards scheduled with SM-2 spaced repetition.
- **`FORMULA SET`**: Equation name, LaTeX formula expression, and structured variable definitions (e.g., `L: Inductance per unit length`).

### Step 3 — Author Cards with Rich Text, LaTeX Math & Diagrams
- Click **`+ Add MCQ`** (or **`+ Add Flashcard`** / **`+ Add Formula`**) to append cards.
- **Inline Formatting**: Use `Ctrl+B` (`**bold**`), `Ctrl+I` (`*italic*`), `Ctrl+U` (`__underline__`), or click **Format Guide** in the top bar for a quick cheatsheet.
- **WYSIWYG Math Mode (`Σ Math`) &amp; Inline Inserter (`+ Equation`)**: Click **`Σ Math`** on any question, choice, flashcard, or formula field to type live visual equations with the split-grid virtual keyboard, click **`+ Equation`** to insert inline `$...$` expressions into prose, or type LaTeX directly (`$P_t = P_c(1 + m^2/2)$`, `$$Z_0 = \sqrt{\frac{L}{C}}$$`, `\phase{30}`, `\SI{10}{k\Omega}`).
- **Attach Diagrams**: Click **`ADD IMAGE`** on the question or **`Attach solution/back image`** at the bottom of a card to embed circuit schematics, Smith charts, or handwritten derivations (stored locally in `ece-images/`).
- **Per-Card ToS Tagging**: Override the PRC ToS subtopic on individual cards using the `No ToS` / ToS badge in the card header.

### Step 4 — Bulk Paste Import (Plain Text & Automatic Quizlet Conversion)
Have dozens of questions in a text file, notes doc, or Quizlet export? You don't have to type them one by one:

1. Click **`IMPORT MCQS`** or **`IMPORT FLASHCARDS`** in the editor toolbar.
2. Paste your cards using the templates below (separate each item with a blank line):

**Plain-Text MCQ Format:**
```text
Q: For a standard AM wave with m = 0.8 and carrier power Pc = 100 W, what is the total power Pt?
A: 108 W
B: 132 W
C: 164 W
D: 180 W
ANS: B

Q: What is the unit of magnetic flux density?
A: Weber
B: Tesla
C: Henry
D: Maxwell
ANS: B
```

**Plain-Text Flashcard Format:**
```text
Q: Characteristic Impedance
A: Ratio of voltage to current wave amplitudes on an infinitely long transmission line ($Z_0 = \sqrt{L/C}$)

Q: Barkhausen Criterion
A: Loop gain magnitude $|A\beta| = 1$ and total phase shift $\angle A\beta = 0^\circ$
```

3. **Automatic Quizlet Detection**: If you paste raw Quizlet-exported text (tab-separated or numbered Q&amp;A), ECEngine automatically detects it and displays a one-click **`Convert Quizlet`** banner that converts the items and fixes common math symbols before importing them straight into your draft.
4. Click **Import** to populate all parsed cards into the editor, review them, and hit **`Save Deck`** in the top-right corner!

### Step 5 — Anki `.apkg` & Multi-Deck JSON Import / Export
- **Import Anki `.apkg`:** Click **`Import .apkg`** in **Flashcards**, **Formulas**, or **Settings → Deck Transfer** to preview any legacy or modern `.apkg` archive, choose the target subject, set the duplicate policy (`Skip Existing` / `Update Content` / `Import as Copy`), and optionally import SM-2 scheduling alongside images and audio.
- **Import / Export JSON:** Click **`Import JSON`** in the top bar of **Add Decks** (or open **Settings → Deck Transfer**) to inspect multi-deck `.json` bundles (`New` / `Identical` / `Conflict` → `Overwrite` or `Copy`) while preserving PRC ToS mappings.
- You can also export any deck directly from the editor as **`.json`** (full fidelity), **`.apkg`** (universal Anki 2.1 package), or **`.txt`** (plain-text MCQ format).

---

## Building from Source

ECEngine `v1.0.2` is a two-crate Rust workspace (`crates/ecengine-core` + `crates/ecengine-app`) with fonts, icons, audio, SQLite, Typst, and MiTeX statically bundled.

### Prerequisites

Install the stable Rust toolchain via [rustup](https://rustup.rs/):

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### Linux

Install native graphics, windowing, and audio development headers for your distribution:

- **Arch / CachyOS / EndeavourOS:**
  ```bash
  sudo pacman -S --needed base-devel pkgconf vulkan-icd-loader alsa-lib libxkbcommon wayland
  ```
- **Ubuntu / Debian / Pop!_OS / Mint:**
  ```bash
  sudo apt update && sudo apt install -y build-essential pkg-config libasound2-dev libfontconfig1-dev libfreetype-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libwayland-dev libvulkan-dev
  ```
- **Fedora / RHEL:**
  ```bash
  sudo dnf install -y gcc-c++ pkgconf-pkg-config alsa-lib-devel libxkbcommon-devel wayland-devel vulkan-loader-devel
  ```
- **openSUSE Tumbleweed / Leap:**
  ```bash
  sudo zypper install -y gcc-c++ pkg-config alsa-devel libxkbcommon-devel wayland-devel libvulkan1 vulkan-devel
  ```

Clone, verify, and build:

```bash
git clone https://github.com/vtajaros/ECEngine.git
cd ECEngine

# Run the full Rust workspace test suite (60 tests: 42 unit + 5 Anki + 13 parity)
cargo test --workspace

# Fast development launch
cargo run -p ecengine-app

# Optimized, stripped single-binary release
cargo build --release -p ecengine-app
./target/release/ecengine-app
```

<details>
<summary><b>Optional: Offline Neural TTS on Linux (Piper + ALSA)</b></summary>

ECEngine automatically discovers `.onnx` voices in `~/.local/share/piper-voices/` (configurable in **Settings → Reading Voice**).

```bash
# Arch / EndeavourOS
yay -S piper-tts-bin alsa-utils

# Recommended voice (en_US-ryan-medium)
mkdir -p ~/.local/share/piper-voices && cd ~/.local/share/piper-voices
wget https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/ryan/medium/en_US-ryan-medium.onnx
wget https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/ryan/medium/en_US-ryan-medium.onnx.json
```

</details>

### Windows (x86_64)

Compiles natively using GPUI's DirectX 12 backend, native WASAPI audio (`rodio`), and built-in Windows SAPI text-to-speech:

1. Install **[Visual Studio 2022 Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)** with the **Desktop development with C++** workload (MSVC v143 + Windows 10/11 SDK).
2. Install Rust (`x86_64-pc-windows-msvc`) via [rustup](https://rustup.rs/).
3. Clone, test, and build from PowerShell:
   ```powershell
   git clone https://github.com/vtajaros/ECEngine.git
   cd ECEngine

   cargo test --workspace
   cargo build --release -p ecengine-app
   .\target\release\ecengine-app.exe
   ```

### macOS (Apple Silicon / Intel)

Compiles natively using GPUI's Metal backend, native CoreAudio (`rodio`), and built-in macOS `say` voices:

1. Install Xcode Command Line Tools:
   ```bash
   xcode-select --install
   ```
2. Clone, test, and build:
   ```bash
   git clone https://github.com/vtajaros/ECEngine.git
   cd ECEngine

   cargo test --workspace
   cargo build --release -p ecengine-app
   ./target/release/ecengine-app
   ```

---

## Local-First Storage & Compatibility

On first launch, ECEngine initializes a fresh **SQLite v19** database (WAL mode) and local config files in your OS application data directory—no personal study data is bundled and no cloud account is required:

| OS | Data Directory | Contents |
|---|---|---|
| **Linux** | `~/.config/ECEngine/` | `ecengine.sqlite`, `config.json` (`0o600`), `ui_state.json`, `ece-images/`, `ece-media/audio/` |
| **Windows** | `%APPDATA%\ECEngine\` | `ecengine.sqlite`, `config.json`, `ui_state.json`, `ece-images/`, `ece-media/audio/` |
| **macOS** | `~/Library/Application Support/ECEngine/` | `ecengine.sqlite`, `config.json`, `ui_state.json`, `ece-images/`, `ece-media/audio/` |

- **Seamless Upgrades:** Existing `v0.1.x` / `v1.0.x` SQLite databases in these directories are automatically detected and migrated transactionally to schema v19 with zero data loss.
- **Safe Persistence:** `config.json` (which stores optional BYOK API keys) and `ui_state.json` use atomic temp-file + `sync_all` + rename writes, `0o600` Unix permissions on `config.json`, automatic corrupt-file backup before recovery, and crash logging to `crash.log`.
- **Platform Support Matrix:**

| Platform | UI Backend | Audio &amp; BGM (`rodio`) | Local TTS | Status |
|---|---|---|---|---|
| **Linux (Wayland / X11)** | GPUI Vulkan | ALSA / PipeWire / PulseAudio | Piper + `aplay` | Primary verified platform (`.tar.gz`) |
| **Windows (x86_64)** | GPUI DirectX 12 | WASAPI | Windows SAPI | Prebuilt `ECEngine-v1.0.2.exe` / `.zip` (CI) |
| **macOS (arm64)** | GPUI Metal | CoreAudio | macOS `say` | Prebuilt `.dmg` (CI) |

---

## Performance

Measured against a real study database (**293 decks / 11,405 cards**) on Linux (Wayland / Hyprland):

| Metric | Native Rust GPUI (`v1.0.2`) |
|---|---|
| **Release Binary** | ~104 MB single stripped executable (0 MB external runtime) |
| **Cold Start to Live Frame** | ~0.43 s |
| **Live Memory (RSS)** | ~156 MB single process (293 decks / 11,405 cards) |
| **Core SQLite Suite (`--release`)** | < 5 ms in-process `rusqlite` |
| **A4 PDF Export** | < 0.5 s in-process Typst 0.15 + MiTeX |
| **Idle CPU** | ~0% (isolated `BackdropView`, `FocusDrawerView`, and `FocusDockView` entities) |

---

## Quick Reference

<details>
<summary><b>⌨️ Global &amp; Study Hotkeys</b></summary>

| Key | Scope | Action |
|---|---|---|
| `Ctrl+T` / `Cmd+T` | Global | Toggle floating Focus Timer &amp; Pomodoro Drawer |
| `Alt+Enter` / `F11` | Global | Toggle Maximize / Fullscreen |
| `Esc` | Global | Close Focus Drawer, modal, lightbox, or pause Gauntlet |
| `Space` / `↑` / `↓` | Flashcards | Flip Card (Front / Back) |
| `1` / `2` / `3` / `4` | Flashcards / MCQ | SM-2 Rating (`Again`/`Hard`/`Good`/`Easy`) or Select Choice (`A`–`D`) |
| `←` / `→` | Flashcards | Previous / Skip Card |
| `F` | Flashcards | Swap Term / Definition |
| `S` / `P` | Gauntlet | Use Skip Credit / Pause Run |
| `Ctrl+B` / `I` / `U` | Deck Editor | Insert `**bold**` / `*italic*` / `__underline__` |

</details>

<details>
<summary><b>📝 Formatting &amp; LaTeX Cheatsheet</b></summary>

| Syntax | Description |
|---|---|
| `**text**` / `*text*` / `__text__` | Bold / Italic / Underline |
| `x^2` / `R_L` / `10^{-8}` / `V_{out}` | Single- &amp; multi-char super/subscripts |
| `$\sin\theta$` / `$$E = mc^2$$` | Inline / Display LaTeX (MiTeX + Typst SVG) |
| `\phase{30}` / `\SI{10}{k\Omega}` | Electrical phasor angle &amp; SI units |

</details>

---

## Architecture

```mermaid
flowchart LR
    subgraph App ["ecengine-app (GPUI 0.3 Native UI)"]
        Screens["Screens & Modals\n(Dashboard, LooksFam, Flashcards, Gauntlet, Analytics, ToS, Editor, PrintView, Settings)"]
        Isolated["Isolated Entities\n(BackdropView, FocusDrawerView, FocusDockView)"]
        Audio["rodio SFX & Adaptive BGM"]
    end
    subgraph Core ["ecengine-core (Pure Rust Engine)"]
        DB["DbWorker (rusqlite v19, WAL)"]
        Math["Math AST + MiTeX + Typst 0.15\n(SVG Math & A4 PDF)"]
        Engines["SM-2, Gauntlet Elo, EDA,\nFocus Timer, Anki & Deck Transfer"]
        Integrations["Multi-Provider BYOK AI (reqwest/rustls),\nSelf-Updater (SHA-256), TTS, ZIP Backup"]
    end
    Screens --> DB --> SQLite[("ecengine.sqlite")]
    Screens --> Math
    Screens --> Engines
    Screens --> Integrations
```

### Workspace Layout

```text
ecengine/
├── Cargo.toml                  # Rust workspace manifest (v1.0.2) & dev/release profiles
├── Cargo.lock                  # Reproducible dependency lockfile
├── crates/
│   ├── ecengine-core/          # Pure-Rust backend: SQLite v19, Anki .apkg import/export, Math AST + MiTeX+Typst PDF, SM-2, Gauntlet, EDA, Focus Timer, Self-Updater, BYOK AI, TTS
│   └── ecengine-app/           # Native GPUI 0.3 desktop UI: screens, WYSIWYG Math Editor, Anki Import modal, Focus Drawer, Obsidian folder panel, custom titlebar, embedded fonts/icons/audio
├── resources/                  # App icons & Rust UI screenshots
├── CHANGELOG.md
├── LICENSE
└── README.md
```

---

## License

Licensed under the [MIT License](LICENSE) — © 2026 vtajaros.

---

<div align="center">
  <i>Engineered in Rust for future Electronics Engineers &amp; Electronics Technicians.</i>
</div>
