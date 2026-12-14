<div align="center">
  <img src="resources/ecengine_icon.png" alt="ECEngine Logo" width="110" />
  <h1>⚡ ECEngine</h1>
  <p><strong>Offline-first study command center for the Philippine Electronics Engineering (ECE) &amp; ECT Licensure Exams.</strong></p>

  <p>
    <img src="https://img.shields.io/badge/version-0.1.1-00FF41.svg?style=flat-square" alt="version" />
    <img src="https://img.shields.io/badge/license-MIT-00FF41.svg?style=flat-square" alt="MIT License" />
    <img src="https://img.shields.io/badge/Electron-31.0-47848F.svg?style=flat-square&logo=electron" alt="Electron" />
    <img src="https://img.shields.io/badge/React-18.3-61DAFB.svg?style=flat-square&logo=react" alt="React" />
    <img src="https://img.shields.io/badge/TypeScript-5.5-3178C6.svg?style=flat-square&logo=typescript" alt="TypeScript" />
    <img src="https://img.shields.io/badge/SQLite-Local--First-003B57.svg?style=flat-square&logo=sqlite" alt="SQLite" />
    <img src="https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-222222.svg?style=flat-square" alt="Platforms" />
  </p>

  <p>
    <a href="#features">Features</a> •
    <a href="#quick-reference">Cheatsheet &amp; Hotkeys</a> •
    <a href="#download--first-launch">Download</a> •
    <a href="#getting-started">Development</a> •
    <a href="#architecture">Architecture</a>
  </p>
</div>

---

**ECEngine** combines spaced-repetition flashcards (SM-2), multiple-choice drills, a competitive Elo speed-run arena, PRC Table of Specifications (TOS) tracking, and printable mock exams in a single local-first desktop app. All decks, diagrams, and progress stay on your machine in SQLite—no internet required for core study.

![ECEngine Review Dashboard & Command Center](resources/screenshots/dashboard-overview.png)

| Pillar | What It Does |
|---|---|
| **Active Recall (SM-2)** | Spaced-repetition flashcards, written-answer drills, keyboard hotkeys, and TTS audio. |
| **LooksFam MCQ Engine** | Partitioned Learn Mode, timed Test Mode, adaptive choice layouts, and TOS-scoped review. |
| **Gauntlet Arena** | Timed & Survival speed runs with PRC-weighted subject Elo ratings and rank progression. |
| **PRC TOS & Data Lab** | Official 34-topic / 181-subtopic syllabus mapping, review checklist, and statistical EDA. |
| **Authoring & PrintView** | Visual LaTeX equation editor (KaTeX + MathLive), AI explanations, and themed PDF exam sheets. |

---

## Features

### 🧠 Active Recall & Spaced Repetition (SM-2)

![Active Recall SM-2 Flashcard Study Session](resources/screenshots/flashcard-study-sm2.png)

- **SuperMemo-2 Scheduling**: Automatically schedules reviews using `Again` (`1`), `Hard` (`2`), `Good` (`3`), and `Easy` (`4`) ratings, prioritizing unreviewed and due cards while deferring future reviews.
- **Keyboard-First Study Flow**: Flip cards (`Space`/`↑`/`↓`), rate (`1`–`4`), advance (`Space`/`Enter`), swap term/definition (`F`), and expand explanations without touching the mouse.
- **Written Mode & Audio**: Type exact answers for active validation, with synced sound effects and automatic Web Speech / Piper TTS voice cutoff on navigation.
- **Post-Session Retry Drills**: Review retention stats and re-drill lapsed (`Again`) or difficult (`Hard`) cards in one click.

### 📝 Multiple Choice (MCQ) & "LooksFam" Engine

<table>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/looksfam-deck-browser.png" alt="LooksFam MCQ Decks Browser" /><br />
      <sub>Deck browser with subject filters, folders &amp; ToS Topics</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/looksfam-mcq-learn-mode.png" alt="LooksFam MCQ Learn Mode" /><br />
      <sub>Learn Mode with instant validation &amp; AI explanation</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/looksfam-learn-settings-modal.png" alt="LooksFam Learn Settings Modal" /><br />
      <sub>Batch size &amp; study session settings</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/looksfam-round-complete-summary.png" alt="LooksFam Round Complete Summary" /><br />
      <sub>Partitioned round summary &amp; retry queue</sub>
    </td>
  </tr>
</table>

- **Learn Mode**: Partitioned rounds (default 5 questions) with instant answer validation, retry queues for missed items, and isolated practice runs that won't disturb SM-2 history.
- **Test Mode**: Full exam simulation with choice shuffling, countdown timer, optional auto-submit, and end-of-test breakdown.
- **Adaptive Choice Layout**: Displays choices in natural row-first order (`[A][B]` / `[C][D]`) and automatically switches to single-column stacking for long text or complex equations.
- **ToS Topics & Bookmarks**: Browse questions by official PRC subject → parent topic → decimal subtopic, or manage bookmarked items from any deck.

### ⚔️ Gauntlet Arena: Speed, Survival & Elo Ratings

<table>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/gauntlet-mode-hub.png" alt="Gauntlet Arena Hub" /><br />
      <sub>Gauntlet Arena hub &amp; live rank telemetry</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/gauntlet-survival-setup.png" alt="Gauntlet Survival Mode Setup" /><br />
      <sub>Survival setup, lives &amp; per-question timer presets</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/gauntlet-elo-ranking-tiers.png" alt="Gauntlet Elo Ranking Tiers" /><br />
      <sub>6 progression tiers (Insulator → Superconductor)</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/gauntlet-elo-trend-chart.png" alt="Gauntlet Elo Rating Trend Chart" /><br />
      <sub>Per-subject Elo history &amp; trajectory chart</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/gauntlet-post-run-review.png" alt="Gauntlet Post-Run Review" /><br />
      <sub>Post-run tactical breakdown &amp; missed-item review</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/gauntlet-faq-modal.png" alt="Gauntlet Rules and FAQ Modal" /><br />
      <sub>In-game scoring rules, multipliers &amp; FAQ</sub>
    </td>
  </tr>
</table>

- **Two Arcade Modes**:
  - **Timed ("Race the Clock")**: 5m / 10m / 25m / 1hr runs with PRC TOS allocation (20% MATH, 20% GEAS, 30% ELECS, 30% EST), Equal Split, or Custom counts, plus skip credits every 20-streak.
  - **Survival ("Beat the Timer")**: 3 Lives, 5 Lives, or Unlimited lives with 30s / 1m / 2m / Unlimited (Accuracy Mode) per-question timers and uncapped extra lives every 10-streak.
- **PRC-Weighted Elo & Rank Tiers**: Tracks per-subject ratings across **MATH**, **GEAS**, **ELECS**, and **EST** (with 50/50 Elo split on shared syllabus topics) across 6 tiers—*Insulator*, *Semiconductor*, *Conductor*, *Copper*, *Silver*, and *Superconductor*—while protecting your core SM-2 schedules from speed-run errors.
- **Multi-Topic Filtering & Adaptive Audio**: Solo or combine subjects, filter down to specific PRC parent/decimal subtopics, and play with intensity-reactive background music.
- **Post-Run Tactical Review**: Inspect accuracy, speed, struggling topics, source deck numbers, flag broken questions out of the pool, override TOS tags inline, or launch an isolated **Learn Missed Items** drill.

### 📊 PRC Table of Specifications (TOS) & Review Tracker

<table>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/eele-tos-syllabus-breakdown.png" alt="PRC Table of Specifications Breakdown" /><br />
      <sub>2022 EELE Table of Specifications syllabus overview</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/tos-cognitive-level-breakdown.png" alt="TOS Cognitive Level Breakdown" /><br />
      <sub>Per-row item mapping &amp; cognitive level badges</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/review-checklist-tracker.png" alt="Interactive Review Checklist Tracker" /><br />
      <sub>Weighted Review / Refresher / Self-Review checklist</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/tos-card-inspector-modal.png" alt="TOS Card Inspector Modal" /><br />
      <sub>Card inspector for auditing tagged &amp; untagged pools</sub>
    </td>
  </tr>
</table>

- **Official 2022 PRC Taxonomy**: Covers all **34 parent topics** (`x.0`) and **181 decimal subtopics** (`x.x`) across MATH, ELECS, GEAS, and EST with difficulty distributions and cognitive level badges (*Knowledge → Evaluation*).
- **Weighted Review Checklist**: Track progress across *Review* (10%), *Refresher* (20%), and *Self Review* (70%) with offline persistence, alongside a 12+ month scrollable activity heatmap (with today's glow and Exam Target / Preboard calendar markers) and Board Exam countdown clock.
- **Batch Auto-Tagging**: Assign default TOS codes per deck or run the built-in AI/regex batch classifier to tag your database automatically.

### 🔬 Data Lab & Performance Analytics

![Topic Accuracy & Mastery Analytics Matrix](resources/screenshots/analytics-topic-mastery.png)

- **TOS Coverage Matrix & Full-Text Search**: Master-detail syllabus coverage tracker with subject filter pills, card inspector modal, and global card search across MCQs, flashcards, and formulas.
- **Statistical EDA**: Live inferential analysis of your question bank—TOS target vs. actual balance, Chi-Square answer-key balance & subject independence heatmaps, one-way ANOVA on question length, Z-score outlier detection, and response-time distributions (each with interactive KaTeX formula explanations).
- **Gauntlet Telemetry**: Weak-spot detection (`<70%` accuracy), calibrated mastery tags (*Calibrating*, *Critical Weakness*, *Needs Review*, *Solid*, *Mastered*), speed-vs-par curves, endurance streaks, and 1-click **Learn All** drills for any parent topic.

### 🤖 AI Explanations & Context Export

<table>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/ai-explanation-breakdown.png" alt="Groq AI Step-by-Step Explanation" /><br />
      <sub>On-demand Groq AI step-by-step breakdown &amp; memory tip</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/ai-usage-rate-limits.png" alt="Groq AI Rate-Limit Dashboard" /><br />
      <sub>Live Groq API rate-limit &amp; token telemetry</sub>
    </td>
  </tr>
</table>

- **Groq AI Integration**: On-demand step-by-step explanations and 1-click deck summaries powered by Groq (`openai/gpt-oss-120b`), with a real-time rate-limit and token usage monitor in Settings.
- **Dual "Get Context" Exporter**: Copy any question as a structured prompt for external AIs (ChatGPT, Claude, Gemini)—either for a **Text Explanation** (derivations, distractor analysis, memory tips) or a **Visual/Diagram Prompt** (Mermaid, ASCII schematics, SVG).

### 🗂️ Deck Authoring, LaTeX & PrintView PDF Engine

![Deck Editor with LaTeX MathLive and TOS Classification](resources/screenshots/deck-editor-authoring.png)

<table>
  <tr>
    <td width="50%" align="center">
      <img src="resources/screenshots/printview-dark-exam-sheet.png" alt="PrintView Dark Exam Sheet" /><br />
      <sub>PrintView mock exam sheet (Dark Theme)</sub>
    </td>
    <td width="50%" align="center">
      <img src="resources/screenshots/printview-light-table-mode.png" alt="PrintView Light Table Mode" /><br />
      <sub>PrintView compact Table Mode (Light Theme)</sub>
    </td>
  </tr>
</table>

- **Rich Deck Editor**: Author MCQ, Flashcard, and Formula decks with drag-and-drop reordering, Obsidian-style nested folders, favorite decks, diagram attachments, collapsible solutions, and per-choice LaTeX toggles.
- **Fast LaTeX & ECE Math Engine**: Hybrid KaTeX + plain-text parser with flush-left display equations, interactive **MathLive** equation editor, ECE symbol normalization (`\phase{}`, `\SI{}{}`, `\ang{}`), and an in-memory render cache.
- **PrintView & Themed PDF Export**: Turn any deck into printable **Glossary**, **Table**, or **Q&A** sheets in **Dark**, **Sepia**, or **Light** themes, complete with answer/solution toggles, `Ctrl+F` search highlighting, image lightbox, and multi-page PDF export.

### 📥 Import, Offline Sync & Android Companion

- **Quizlet & Plain-Text Import**: Paste Quizlet exports directly or bulk-import questions with simple text blocks (`Q:`, `A:`–`D:`, `ANS:`).
- **Deck-Only JSON Export & Import Wizard**: Export selected decks by card type (Flashcards, MCQ, Formulas) without leaking study progress or mastery. Importing previews detected decks, skips identical ones, and lets you choose **Overwrite** or **Keep both (copy)** on conflicts.
- **One-Click Companion Export**: Export your active `ecengine.sqlite` database and zipped diagrams (`ece-images.zip`) for offline backup or syncing to the **[ECEngine Companion Mobile App](https://github.com/vtajaros/ECEngine-companion-app)** (matching dark cyberpunk UI, LaTeX rendering, and ToS Topics navigation).
- **System Customization & Updates**: Custom images folder, KaTeX scale & bold toggle, global app zoom (`80%`–`130%`), master SFX volume, cross-platform TTS controls, auto-hiding titlebar window controls on Hyprland / Linux tiling WMs, and built-in GitHub update checks.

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
| `$\sin\theta$` | Inline LaTeX | $\sin\theta$ |
| `$$E = mc^2$$` | Left-aligned block equation | $$E = mc^2$$ |
| `\phase{30}` | Electrical phasor / angle | $\angle 30^{\circ}$ |
| `\SI{10}{k\Omega}` | SI unit formatting | $10\text{ k}\Omega$ |

</details>

<details>
<summary><b>⌨️ Flashcard Study Hotkeys</b></summary>

| Key | Action | Behavior |
|---|---|---|
| `Space` / `↑` / `↓` | **Flip Card** | Toggle Front / Back |
| `↓` / `↑` (flipped) | **Toggle Explanation** | Expand or collapse inline solution / AI breakdown |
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

## Getting Started

### Prerequisites

- **Node.js** `v20.x` or `v22.x` LTS (with `npm`)
- **C++ Build Tools** (for native `better-sqlite3` compilation):
  - **Windows**: Visual Studio C++ Build Tools
  - **Linux**: `build-essential`, `python3`
  - **macOS**: `xcode-select --install`

### Installation & Development

```bash
# 1. Clone and install dependencies
git clone https://github.com/vtajaros/ECEngine.git
cd ecengine
npm install

# 2. Seed the local SQLite database
#    (Seeding uses system Node.js; the app uses Electron's Node ABI)
npm rebuild better-sqlite3
npm run seed
npx electron-rebuild -f

# 3. Launch in development mode
npm run dev
```

### Developer Commands

| Command | Purpose |
|---|---|
| `npm run dev` | Start Electron + Vite dev server with HMR |
| `npm run build` | Type-check and bundle main & renderer processes |
| `npm run preview` | Preview production build locally |
| `npm run seed` | Seed `content/` JSON decks into `ecengine.sqlite` |
| `npm run test` | Run Vitest unit test suite |
| `npm run package` | Build installer for the current OS (`package:win`, `package:mac`, `package:linux`) |

### 🔊 Optional: Linux Neural TTS Setup (Piper)

Windows and macOS use the built-in Web Speech API with zero setup. On Linux, ECEngine uses [Piper](https://github.com/rhasspy/piper) + ALSA (`aplay`) for local neural TTS.

<details>
<summary><b>Step 1 — Install Piper &amp; ALSA (Ubuntu/Debian, Fedora, Arch, openSUSE, pipx)</b></summary>

**Ubuntu / Debian / Mint / Pop!_OS:**
```bash
sudo apt update && sudo apt install -y alsa-utils wget tar
wget https://github.com/rhasspy/piper/releases/latest/download/piper_linux_x86_64.tar.gz
tar -xzf piper_linux_x86_64.tar.gz && sudo cp -r piper/* /usr/local/
rm -rf piper piper_linux_x86_64.tar.gz
```

**Fedora / RHEL / Rocky:**
```bash
sudo dnf install -y alsa-utils wget tar
wget https://github.com/rhasspy/piper/releases/latest/download/piper_linux_x86_64.tar.gz
tar -xzf piper_linux_x86_64.tar.gz && sudo cp -r piper/* /usr/local/
rm -rf piper piper_linux_x86_64.tar.gz
```

**Arch / Manjaro / EndeavourOS:**
```bash
yay -S piper-tts-bin alsa-utils
```

**openSUSE:**
```bash
sudo zypper install -y alsa-utils wget tar
wget https://github.com/rhasspy/piper/releases/latest/download/piper_linux_x86_64.tar.gz
tar -xzf piper_linux_x86_64.tar.gz && sudo cp -r piper/* /usr/local/
rm -rf piper piper_linux_x86_64.tar.gz
```

**Universal (Python `pipx`):**
```bash
pipx install piper-tts && pipx ensurepath
```

</details>

<details>
<summary><b>Step 2 — Download Voice Model &amp; Verify</b></summary>

ECEngine automatically detects `.onnx` voices placed in `~/.local/share/piper-voices/` (or browse manually in **Settings → Sound & Feedback → Reading Voice**).

```bash
mkdir -p ~/.local/share/piper-voices && cd ~/.local/share/piper-voices

# Recommended voice: Ryan (Medium)
wget https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/ryan/medium/en_US-ryan-medium.onnx
wget https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/ryan/medium/en_US-ryan-medium.onnx.json

# Verify playback
echo "ECEngine neural text-to-speech is ready." | piper --model ~/.local/share/piper-voices/en_US-ryan-medium.onnx --output_file - | aplay
```

More voices are available on the [Piper HuggingFace Voice Library](https://huggingface.co/rhasspy/piper-voices/tree/main/en/en_US).

</details>

---

## Architecture

ECEngine is an Electron desktop app where the React 18 renderer communicates with a local `better-sqlite3` database through a typed preload IPC bridge.

```mermaid
flowchart LR
    subgraph Renderer [React 18 + Vite]
        UI[Pages & Components] --> Stores[Zustand Stores]
        Stores --> Service[db.service.ts]
    end
    subgraph Bridge [Preload]
        IPCBridge[window.electron.*]
    end
    subgraph Main [Electron Main Process]
        Handlers[electron/ipc/*] --> SQLite[better-sqlite3]
        SQLite --> DB[(ecengine.sqlite)]
    end
    Service --> IPCBridge --> Handlers
```

### Project Structure

```text
ecengine/
├── electron/         # Main process, preload bridge, SQLite migrations & IPC handlers
├── src/
│   ├── components/   # Feature UI (gauntlet, mcq, flashcard, deck, dashboard, stats, toc, ui)
│   ├── pages/        # Top-level views (Dashboard, Gauntlet, Lab, LooksFam, PrintView, Settings)
│   ├── hooks/        # SM-2, timers, TTS, audio & import hooks
│   ├── lib/          # LaTeX parser, Gauntlet Elo/scoring, TOS taxonomy & statistical EDA
│   ├── services/     # Database access layer & Groq AI client
│   ├── store/        # Zustand state stores
│   └── styles/       # Semantic Tailwind tokens, CSS variables & KaTeX overrides
├── content/          # Seed JSON deck files
├── scripts/          # DB seeder (seed-db.ts) & Python TOS auto-classifier
└── resources/        # App icons & README screenshots
```

<details>
<summary><b>🗄️ View SQLite Database Schema</b></summary>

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

-- Folder Hierarchy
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

### Key Design Principles

- **Offline-First**: All study data stays local on disk; no backend server required.
- **Unified Cyberpunk Typography**: **Orbitron** (display headers), **Rajdhani** (UI & cards), and **JetBrains Mono** (metrics, tables, code, and choice prefixes).
- **Semantic Design Tokens**: Colors are driven by CSS variables in `src/styles/theme.css` rather than arbitrary hex values.
- **Clean Service Boundary**: React components access SQLite through `src/services/db.service.ts` instead of direct Electron IPC calls.

---

## Download & First Launch

- **Standalone Installers**: Download the installer for **Windows** (`.exe`), **macOS** (`.dmg`), or **Linux** (`.AppImage`) from [GitHub Releases](https://github.com/vtajaros/ECEngine/releases)—no Node.js installation required. See [CHANGELOG.md](CHANGELOG.md) for release notes.
- **Clean First Launch**: Packaged builds initialize a fresh local SQLite database in your OS user-data directory; import decks or backups directly inside the app.
- **Updates**: ECEngine checks GitHub for new releases on launch (configurable in **Settings → About**). Packaged Windows (NSIS) and Linux (AppImage) builds support in-app download progress and automatic restart; macOS opens the GitHub release page.
- **Platform Notes**: On Linux, make the `AppImage` executable before running (`chmod +x ECEngine-*.AppImage && ./ECEngine-*.AppImage`). Windows and macOS installers are currently unsigned, so SmartScreen or Gatekeeper may prompt on first launch.

---

## License

Licensed under the [MIT License](LICENSE) — © 2026 vtajaros.

---

<div align="center">
  <i>Engineered for future Electronics Engineers &amp; Electronics Technicians.</i>
</div>
