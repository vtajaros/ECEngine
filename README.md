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
    <a href="#features">Features</a> •
    <a href="#building-from-source">Building from Source</a> •
    <a href="#local-first-storage--compatibility">Storage &amp; Compatibility</a> •
    <a href="#performance">Performance</a> •
    <a href="#architecture">Architecture</a>
  </p>
</div>

---

**ECEngine `v1.0.0`** is a ground-up **pure-Rust + GPUI** native desktop application for ECE &amp; ECT licensure exam preparation—unifying multiple-choice drills (**LooksFam**), SM-2 spaced-repetition **Flashcards &amp; Formulas**, a competitive Elo speed-run arena (**Gauntlet**), **Analytics &amp; Statistical EDA**, official **2022 PRC EELE ToS &amp; Weighted Checklist**, a **7-tab KaTeX/LaTeX Equation Editor** with Typst math rendering and in-process A4 PDF export, **Multi-Deck JSON Export/Import**, **Workspace Profiles**, **BYOK Multi-Provider AI**, and a built-in **Focus Timer &amp; Pomodoro Drawer** in a single self-contained native binary.

All decks, diagrams, ratings, and study logs live locally in **SQLite (schema v18)**—backward-compatible with existing `v0.1.x` databases and the **[ECEngine Companion Mobile App](https://github.com/vtajaros/ECEngine-companion-app)**.

![ECEngine v1.0.0 Rust GPUI Dashboard](resources/screenshots/rust/dashboard.png)

> **Release Note (Unsigned Binaries &amp; Building from Source):** ECEngine `v1.0.0` is a self-contained Rust workspace with zero Node.js/Electron/Chromium runtime dependencies. Follow [Building from Source](#building-from-source) below to compile natively on Linux, Windows, or macOS. When prebuilt binaries are distributed, Windows SmartScreen and macOS Gatekeeper may show an unsigned-app prompt on first launch because community builds are currently unsigned.

---

## Features

<table>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/looksfam.png" alt="LooksFam Deck Browser & Obsidian Folder Sidebar" /><br />
      <sub>LooksFam MCQ browser with 5-subject filters &amp; Obsidian-style nested folders</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/printview.png" alt="Native Typst Test Paper View" /><br />
      <sub>Floating Test Paper View &amp; 1:1 Typst A4 PDF exporter with LaTeX math</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/rust/gauntlet.png" alt="Gauntlet Arena Hub" /><br />
      <sub>Gauntlet Arena — Timed &amp; Survival runs with 7-tier QUANTUM Elo ladder</sub>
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

### Core Study & Productivity Modules

- **LooksFam (Learn &amp; Test Modes)**: Partitioned Learn Mode with `RetryIntro` pass, timed Test Mode with 2-stage Summary/Review &amp; `Retry Wrong Items`, PRC ToS virtual decks, Bookmarks, Obsidian-style nested folder tree (`study` &amp; `formula` scopes with drag-and-drop), and active-session exit guardrails.
- **SM-2 Flashcards &amp; Formulas**: Vertical card flip, SM-2 spaced repetition (`Again` / `Hard` / `Good` / `Easy`), Written Mode, Favorites, Sort &amp; Source Tag filters, plus dedicated Formula Mode (`backIsPlainText` &amp; variable breakdown).
- **Gauntlet Arena**: Timed &amp; Survival runs with `3-2-1-GO!` countdown, **7-tier QUANTUM Elo ladder** (*Insulator → Semiconductor → Conductor → Copper → Silver → Superconductor → Quantum 2400+*) with progressive rank-scaled scoring (ignoring 0-answer subjects in Overall Elo), **Multi-Topic ToS filter**, **24-hour cooldown** stratified question sampler (weak/unseen/spaced-review blend across built-in &amp; custom subjects), adaptive `rodio` BGM, and 2-column post-run review.
- **Analytics &amp; Statistical EDA**: PRC ToS Coverage Matrix with inline search &amp; card inspector, per-subject Mastery &amp; Elo trajectory charts, Speed vs. Par tracking, and built-in **Statistical EDA** (Chi-Square answer-position bias, ANOVA/Z-Score style distribution insights, stem length &amp; response time histograms, and endurance/failure-mode curves).
- **EELE ToS &amp; Weighted Checklist**: Official 2022 PRC EELE 34-topic / 181-subtopic syllabus browser with search highlighting and weighted **Review (10%) / Refresher (20%) / Self-Review (70%)** progress tracking.
- **7-Tab KaTeX/LaTeX Equation Editor &amp; Typst Rendering**: In-process **MiTeX + Typst 0.15** transparent SVG math rendering with configurable scale (`0.8×–2.5×`) &amp; bold toggle (`katex_scale` / `katex_bold`), matrices/cases/aligned equations, ECE phasors &amp; SI units (`\phase{}`, `\SI{}{}`, `\ang{}`), currency `$` protection, and a **7-tab Equation Editor** (*Basic*, *Relations &amp; Sets*, *Calculus*, *Trig &amp; Log*, *Matrices &amp; Cases*, *ECE &amp; Units*, *Greek*) with live Typst SVG preview.
- **PrintView &amp; 1:1 A4 PDF Export**: Floating native Test Paper View (`Light` / `Sepia` / `Dark`, `Glossary` / `Table` / `Q&A`, `ANS` / `SOL` / `KEY`, zoom, inline search, image lightbox) paired with in-process Typst A4 PDF export.
- **Multi-Deck JSON Export/Import &amp; WAL-Safe Backups**: Selective multi-deck/card-type JSON export and conflict-aware import (`New` / `Identical` / `Conflict` with per-deck `Overwrite` or `Copy` resolution, preserving ToS tags and FK integrity), plus online WAL-safe SQLite backups &amp; `ece-images.zip` export.
- **Workspace Profiles**: **5 default subjects (`MATH`, `GEAS`, `ELECS`, `EST`, `ECT`)** with custom display titles, custom subjects &amp; native color picker, removable built-in slots, editable per-profile **Source Tags** (with internal `needs-*` workflow flags automatically excluded), and optional sidebar tab toggles.
- **BYOK Multi-Provider AI &amp; Bulk ToS Classifier**: Bring your own API key for **Groq**, **Google Gemini**, **OpenAI**, **OpenRouter**, or **Anthropic** (auto-detected by key prefix, stored in `0o600` `config.json`) for on-demand step-by-step explanations with math rendering, plus Gemini `gemini-decision-2` bulk PRC ToS classification with pause/resume/cancel &amp; free-tier pacing.
- **Built-In Focus Timer &amp; Pomodoro Drawer (`Ctrl+T` / `Esc`)**: Isolated floating drawer &amp; sidebar status dock supporting **Classic** and **Progressive** Pomodoro modes (chunk checkpoints &amp; soft caps), visual `HR:MIN:SEC` custom timers with quick sprint presets, an opt-in **Quick Command Bar** (`25m math`, `1h30m mock`, `pomo 50/10`, `pomo prog 10/30/5`), gentle `rodio` chimes, and daily focus stats persisted in `ui_state.json`.

---

## Building from Source

ECEngine `v1.0.0` is a two-crate Rust workspace (`crates/ecengine-core` + `crates/ecengine-app`) with fonts, icons, audio, SQLite, Typst, and MiTeX statically bundled.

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

# Run the full Rust workspace test suite (37 tests: 25 unit + 12 parity)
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

On first launch, ECEngine initializes a fresh **SQLite v18** database (WAL mode) and local config files in your OS application data directory—no personal study data is bundled and no cloud account is required:

| OS | Data Directory | Contents |
|---|---|---|
| **Linux** | `~/.config/ECEngine/` | `ecengine.sqlite`, `config.json` (`0o600`), `ui_state.json`, `ece-images/` |
| **Windows** | `%APPDATA%\ECEngine\` | `ecengine.sqlite`, `config.json`, `ui_state.json`, `ece-images/` |
| **macOS** | `~/Library/Application Support/ECEngine/` | `ecengine.sqlite`, `config.json`, `ui_state.json`, `ece-images/` |

- **Seamless Upgrades:** Existing `v0.1.x` SQLite databases in these directories are automatically detected and migrated transactionally to schema v18 with zero data loss.
- **Safe Persistence:** `config.json` (which stores optional BYOK API keys) and `ui_state.json` use atomic temp-file + rename writes, `0o600` Unix permissions on `config.json`, and automatic corrupt-file backup before recovery.
- **Platform Support Matrix:**

| Platform | UI Backend | Audio &amp; BGM (`rodio`) | Local TTS | Status |
|---|---|---|---|---|
| **Linux (Wayland / X11)** | GPUI Vulkan | ALSA / PipeWire / PulseAudio | Piper + `aplay` | Primary verified platform |
| **Windows (x86_64)** | GPUI DirectX 12 | WASAPI | Windows SAPI | Build from source |
| **macOS (arm64 / x86_64)** | GPUI Metal | CoreAudio | macOS `say` | Build from source |

---

## Performance

Measured against a real study database (**293 decks / 11,405 cards**) on Linux (Wayland / Hyprland):

| Metric | Native Rust GPUI (`v1.0.0`) |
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

<details>
<summary><b>📄 Plain-Text Bulk MCQ Import Format</b></summary>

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

```mermaid
flowchart LR
    subgraph App ["ecengine-app (GPUI 0.3 Native UI)"]
        Screens["Screens & Modals\n(Dashboard, LooksFam, Flashcards, Gauntlet, Analytics, ToS, Editor, PrintView, Settings)"]
        Isolated["Isolated Entities\n(BackdropView, FocusDrawerView, FocusDockView)"]
        Audio["rodio SFX & Adaptive BGM"]
    end
    subgraph Core ["ecengine-core (Pure Rust Engine)"]
        DB["DbWorker (rusqlite v18, WAL)"]
        Math["MiTeX + Typst 0.15\n(SVG Math & A4 PDF)"]
        Engines["SM-2, Gauntlet Elo, EDA,\nFocus Timer, Deck Transfer"]
        Integrations["Multi-Provider BYOK AI (reqwest/rustls),\nCross-Platform TTS, ZIP Backup"]
    end
    Screens --> DB --> SQLite[("ecengine.sqlite")]
    Screens --> Math
    Screens --> Engines
    Screens --> Integrations
```

### Workspace Layout

```text
ecengine/
├── Cargo.toml                  # Rust workspace manifest (v1.0.0) & dev/release profiles
├── Cargo.lock                  # Reproducible dependency lockfile
├── crates/
│   ├── ecengine-core/          # Pure-Rust backend: SQLite v18, SM-2, Gauntlet, EDA, Focus Timer, MiTeX+Typst PDF, Multi-Provider AI, Cross-Platform TTS
│   └── ecengine-app/           # Native GPUI 0.3 desktop UI: screens, Focus Drawer, Obsidian folder panel, theme, embedded fonts/icons/audio
├── resources/                  # App icon & Rust UI screenshots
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
