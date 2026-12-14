# Changelog

All notable changes to ECEngine are documented in this file.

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
