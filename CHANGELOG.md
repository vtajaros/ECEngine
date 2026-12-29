# Changelog

All notable changes to ECEngine are documented in this file.

## [v1.0.2] - 2026-12-29

### Added
- **Full Anki `.apkg` Import & Export (Schema v19)**:
  - Import legacy (`collection.anki2` / `anki21`) and modern Zstd + protobuf (`collection.anki21b`) `.apkg` decks with live preview modal, nested folder creation (`Parent::Child`), cloze rendering, image & audio media management, duplicate policies (`Skip` / `Update` / `Copy`), and optional SM-2 scheduling import (`anki_import_map`).
  - Export ECEngine flashcards, formulas, and MCQs (with media and optional scheduling) to universal Anki 2.1 `.apkg` packages.
- **Interactive WYSIWYG Math Editor & Virtual Keyboard**:
  - Live structural math AST editor (`math_ast.rs` + `math_editor.rs`) supporting fractions, superscripts/subscripts, roots, integrals, logs, matrices, inline `\command` completion, and a Mathway-style split-grid virtual keyboard inside Add/Edit Decks.
- **In-App Self-Updater with Fail-Closed SHA-256 Verification**:
  - Live download progress modal with release-notes viewer, skip-version option, cancellation support, fail-closed `SHA256SUMS.txt` verification, architecture-aware asset selection, atomic binary replacement, and spaceless Windows release executables (`ECEngine-v1.0.2.exe`).
- **Analytics & Gauntlet Upgrades**:
  - Full-text Card Search and expanded EDA visualizations inside Analytics, plus card-type and classification filters.

### Fixed
- **Security & Crash Hardening**:
  - Fixed UTF-8 char-boundary panics in matrix LaTeX parsing, bulk text/Quizlet import parsing, Anki cloze rendering, and date parsing (`stats.rs` / `dashboard.rs`).
  - Hardened untrusted `.apkg` SQLite inspection with defensive pragmas, `sqlite_master` real-table verification, `LIMIT` caps, and operation progress limits; blocked path traversal on Anki export and skipped persisting unsupported `MediaKind::Other` files.
  - Enforced HTTPS-only + strict redirect allowlisting in the self-updater and AI clients, fixed the self-updater error poller modal trap & cancel/retry race, and added panic logging to `crash.log`.
  - Protected `DbWorker` against panics and dangling transactions, capped SM-2 & Anki interval overflow, and made `images::save_image` convert grayscale/16-bit images cleanly via atomic writes.
- **Data Integrity & Study Accuracy**:
  - Fixed `attempt_log::log_attempt` dropping fractional `response_ms` values to `NULL`.
  - Fixed `deck_transfer` Overwrite mode leaving stale cards behind or colliding across decks.
  - Fixed Analytics `ECT` subject filter matching `ELECS` / `EST` cards via `LIKE '%ECT%'`, Dashboard displaying `"--"` for Test Mode dates, Flashcards "Include MCQ" letter answers, ToS search subtopic counts, and PDF export dropping `.webp` images.
  - Fixed Deck Editor card reorder (`↑`/`↓`) data loss and per-field WYSIWYG math focus routing, PrintView Light/Sepia formula contrast & flashcard images, Gauntlet `Countdown` navigation leak & pause-during-linger soft-lock, and untimed Survival Elo floor scaling.

**Full Diff:** [v1.0.1...v1.0.2](https://github.com/vtajaros/ECEngine/compare/v1.0.1...v1.0.2)

---

## [v1.0.1] - 2026-12-27

### Added
- **Custom Dark Titlebar & Window Controls (Windows / macOS / Floating Linux DEs)**:
  - Added a custom dark `gpui_component::TitleBar` displaying the centered ECEngine logo and active view (`ECEngine · <Page>`) with drag-to-move, double-click maximize/restore, Windows 11 Snap Layouts, and Minimize / Maximize / Close buttons for both the main window and the floating **Test Paper View** window.
  - Automatically hides the custom titlebar on Hyprland and other tiling window managers (`Sway`, `i3`, `Niri`, etc.), with a new **Window Titlebar & Controls** (`Auto` / `Show` / `Hide`) override in **Settings → Study Environment**.
- **Cross-Platform Window Shortcuts**:
  - Added `Alt+Enter` to toggle maximize/restore and `F11` to toggle fullscreen (automatically hiding the custom titlebar while fullscreen is active).
- **Windows Executable Icon & Version Metadata**:
  - Added `crates/ecengine-app/build.rs` (`winresource`) to embed `resources/ecengine_icon.ico` and Windows file metadata into `ECEngine.exe` so File Explorer, taskbar, and Alt-Tab display the ECEngine logo.

### Fixed
- **Gauntlet Answer Reveal Linger (Electron Parity)**:
  - Increased the post-answer / skip / timeout reveal linger in Gauntlet from `550ms` to `1800ms` (matching Electron's `LINGER_CORRECT_MS` / `LINGER_WRONG_MS` / `LINGER_SKIP_MS`) and froze both the **Timed** run clock and **Survival** per-question clock during the reveal window so feedback consumes zero run time.

**Full Diff:** [v1.0.0...v1.0.1](https://github.com/vtajaros/ECEngine/compare/v1.0.0...v1.0.1)

---

## [v1.0.0] - 2026-12-27

### Added
- **Pure-Rust + GPUI Native Desktop Rewrite**:
  - Rebuilt ECEngine from the ground up as a two-crate Rust workspace (`ecengine-core` + `ecengine-app`) powered by GPUI 0.3, `rusqlite` (SQLite v18, WAL mode), `rodio`, and embedded Typst 0.15 + MiTeX — zero Electron, Chromium, or Node.js runtime dependencies (~0.43s cold start, ~2–3× lower RAM).
  - 100% backward-compatible with existing `v0.1.x` SQLite databases and the ECEngine Companion Mobile App, with transactional schema migrations and WAL-safe backups.
- **Built-In Focus Timer & Pomodoro Drawer (`Ctrl+T` / `Esc`)**:
  - Isolated floating Focus Drawer and left-sidebar status dock supporting **Classic** and **Progressive** Pomodoro modes (chunk checkpoints & soft caps), visual `HR:MIN:SEC` custom timers with quick sprint presets, gentle `rodio` chimes, and daily focus stats persisted in `ui_state.json`.
  - Opt-in Tether-style **Quick Command Bar** (`25m math`, `1h30m mock`, `pomo 50/10`, `pomo prog 10/30/5`).
- **Workspace Profiles & 5th Default Subject (`ECT`)**:
  - Added **ECT** (Electric Cyan `#06B6D4`) as the 5th default subject alongside `MATH`, `GEAS`, `ELECS`, and `EST`.
  - Save, switch, and delete named **Workspace Profiles** with custom subject titles, custom subjects, native square color picker, removable built-in subject slots, editable per-profile **Source Tags**, and optional sidebar tab toggles.
- **Gauntlet Arena Upgrades**:
  - Expanded to a **7-tier QUANTUM Elo ladder** (*Insulator → Semiconductor → Conductor → Copper → Silver → Superconductor → Quantum 2400+*) with progressive rank-scaled scoring and Overall Elo ignoring 0-answer subjects.
  - Added **Multi-Topic ToS filter** and a fast stratified **24-hour cooldown** question sampler supporting both built-in and custom subjects.
- **7-Tab KaTeX/LaTeX Equation Editor & In-Process Typst A4 PDF Export**:
  - Built-in **7-tab Equation Editor** (*Basic*, *Relations & Sets*, *Calculus*, *Trig & Log*, *Matrices & Cases*, *ECE & Units*, *Greek*) with live Typst + MiTeX transparent SVG preview and configurable equation scale (`0.8×–2.5×`) & bold toggle (`katex_scale` / `katex_bold`).
  - Floating native **Test Paper View (PrintView)** (`Light`/`Sepia`/`Dark`, `Glossary`/`Table`/`Q&A`, `ANS`/`SOL`/`KEY`, zoom, inline search) with 1:1 in-process Typst A4 PDF export.
- **Multi-Provider BYOK AI & Bulk ToS Classifier**:
  - Support for **Groq**, **Google Gemini**, **OpenAI**, **OpenRouter**, and **Anthropic** (auto-detected by API key prefix, stored in `0o600` `config.json`), plus Gemini `gemini-decision-2` bulk PRC ToS classification with pause/resume/cancel & free-tier pacing.
- **Cross-Platform Audio & Local TTS**:
  - Native `rodio` SFX & adaptive Gauntlet BGM across Linux (ALSA/PipeWire), Windows (WASAPI), and macOS (CoreAudio), plus cross-platform TTS (Piper on Linux, native Windows SAPI, native macOS `say`).

### Fixed
- **Deck Import Conflict Integrity**: Switched imported topic upserts to `ON CONFLICT(id) DO UPDATE` so overwriting decks referenced by `exam_sessions` preserves foreign keys cleanly, and moved JSON import parsing off the UI thread.
- **Gauntlet & Analytics Consistency**: Preserved custom-subject Elo across runs, moved Gauntlet live queue top-up off the UI thread, added `ECT` series to Dashboard & Analytics Elo trajectory charts, aligned Gauntlet daily stats to local timezone, and ensured `clear_all_data` clears all Gauntlet auxiliary tables.
- **Focus Drawer & Input Isolation**: Guarded global study hotkeys whenever Focus Drawer, Analytics, or Settings inputs are focused, and synced `FocusDockView` with study-session sidebar auto-collapse.
- **Source Tag Hygiene**: Prevented internal `needs-*` workflow flags from leaking into user-facing `source_tags`.

**Full Diff:** [v0.1.1...v1.0.0](https://github.com/vtajaros/ECEngine/compare/v0.1.1...v1.0.0)

---

## [v0.1.1] - 2026-12-14

### Added
- **In-App Auto-Updater & Update Checker**:
  - Automatic GitHub release check on startup (with a toggle in **Settings → About** and a manual **Check for Updates** button).
  - Live in-app download progress popup (`%`, MB transferred, speed) and automatic restart on packaged **Windows (NSIS)** and **Linux (AppImage)** builds via `electron-updater`, with a release-page fallback on macOS.
- **Deck-Only JSON Export & Import Wizard**:
  - Export and import now transfer deck content only (topics & cards) — study progress, mastery, and attempt history are never exported or overwritten.
  - Redesigned **Export Decks** modal with Flashcards, MCQ, and Formulas toggles, subject filters, search, and per-deck card counts.
  - New **Import Decks** modal that previews detected decks, allows selective or full import, skips identical existing decks, and prompts **Overwrite existing** vs **Keep both (copy)** when a deck with the same name has different cards.
- **Titlebar Window Controls Auto-Detection**:
  - Added **Settings → Appearance → Titlebar Window Controls** (`Auto` / `Show` / `Hide`).
  - `Auto` hides minimize/maximize/close buttons on Linux tiling WMs (Hyprland, Sway, i3, Niri, etc.) and when disabled via GNOME/GTK button layout.
- **Activity Monitoring Enhancements**:
  - Extended scrollable calendar range to 12+ months ahead (automatically covering exam & preboard dates) with year labels (e.g. `JAN '27`) and auto-scroll to today.
  - Added pulsing glow on today's date, red highlight marker for **Exam Target**, and amber highlight marker for **Preboard**.
- **About Section & Licensing**:
  - Added **About** card at the bottom of Settings showing version, release date, copyright (`© vtajaros`), GitHub repository link, and Companion Mobile App repository link.
  - Displayed live `v0.1.1 © vtajaros` in the sidebar footer.
  - Added MIT `LICENSE`.

### Fixed
- **Obsidian-Style Folder Nesting**: Fixed drag-and-drop subfolder nesting in the folder sidebar (stopped rows from dodging the cursor during drag, scoped droppable rects to single rows, switched to `pointerWithin` + live pointer Y on `onDragMove`, and moved the top-level drop zone below the folder list).
- **Folder Sidebar Collapse in Edit Mode**: Collapsing the folder sidebar while in edit mode now cleanly exits edit mode.
- **Animated Background on Fresh Installs**: Removed OS `prefers-reduced-motion` override so the in-app **Reduce Background Effects** toggle is the single source of truth.
- **Settings Contrast**: Improved card and border contrast across Settings sections.

**Full Diff:** [v0.1.0...v0.1.1](https://github.com/vtajaros/ECEngine/compare/v0.1.0...v0.1.1)

---

## [v0.1.0] - 2026-12-09

- Initial public release of ECEngine desktop (Windows NSIS, macOS DMG, Linux AppImage).
