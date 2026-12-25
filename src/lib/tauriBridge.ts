// src/lib/tauriBridge.ts
// Implements the window.electron IPC contract on top of Tauri v2 invoke/listen/window APIs
// so all 28 React files and existing Vitest frontend tests work unchanged.

import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

function detectPlatform(): string {
  if (typeof navigator === 'undefined') return 'linux'
  const ua = (navigator.userAgent || '').toLowerCase()
  const plat = ((navigator as any).userAgentData?.platform || navigator.platform || '').toLowerCase()
  if (plat.includes('win') || ua.includes('windows')) return 'win32'
  if (plat.includes('mac') || ua.includes('macintosh')) return 'darwin'
  return 'linux'
}

function makeEventSubscriber<T>(eventName: string, callback: (payload: T) => void): () => void {
  let active = true
  let unlisten: UnlistenFn | null = null
  listen<T>(eventName, (event) => {
    if (active) callback(event.payload)
  })
    .then((fn) => {
      if (!active) fn()
      else unlisten = fn
    })
    .catch(() => {})
  return () => {
    active = false
    if (unlisten) {
      unlisten()
      unlisten = null
    }
  }
}

export function initTauriBridge(): void {
  if (typeof window === 'undefined') return
  // Do not overwrite real Electron preload or Vitest mocks
  if (window.electron || !isTauriRuntime()) return

  const platform = detectPlatform()
  if (platform === 'linux' && typeof document !== 'undefined') {
    document.documentElement.classList.add('tauri-linux')
  }

  let cachedZoomPercent = 100
  invoke<number>('zoom_get_factor')
    .then((pct) => {
      if (typeof pct === 'number' && pct > 0) cachedZoomPercent = pct
    })
    .catch(() => {})

  listen<number>('zoom:changed', (e) => {
    if (typeof e.payload === 'number') cachedZoomPercent = e.payload
  }).catch(() => {})

  // Global keyboard zoom shortcuts (Ctrl+=, Ctrl+-, Ctrl+0) matching electron/main.ts
  window.addEventListener('keydown', (e) => {
    if (!(e.ctrlKey || e.metaKey)) return
    if (e.key === '=' || e.key === '+') {
      e.preventDefault()
      invoke<number>('zoom_step', { direction: 1 })
        .then((pct) => { cachedZoomPercent = pct })
        .catch(() => {})
    } else if (e.key === '-') {
      e.preventDefault()
      invoke<number>('zoom_step', { direction: -1 })
        .then((pct) => { cachedZoomPercent = pct })
        .catch(() => {})
    } else if (e.key === '0') {
      e.preventDefault()
      invoke<number>('zoom_reset')
        .then((pct) => { cachedZoomPercent = pct })
        .catch(() => {})
    }
  })

  // Enable frameless window dragging on elements styled with Tailwind's [-webkit-app-region:drag]
  window.addEventListener('mousedown', (e) => {
    if (e.button !== 0) return
    const target = e.target as HTMLElement | null
    if (!target) return
    if (target.closest('button, a, input, select, textarea, [class*="no-drag"]')) return
    const dragRegion = target.closest('[data-tauri-drag-region], [class*="-webkit-app-region:drag"]')
    if (!dragRegion) return
    if (e.detail === 2) {
      getCurrentWindow().toggleMaximize().catch(() => {})
    } else {
      getCurrentWindow().startDragging().catch(() => {})
    }
  })

  const win = () => getCurrentWindow()

  window.electron = {
    platform: detectPlatform(),

    decks: {
      getTopics: () => invoke('decks_get_topics'),
      getCardsByTopic: (topicId) => invoke('decks_get_cards_by_topic', { topicId }),
      addDeckWithCards: (payload) => invoke('decks_add_deck_with_cards', { payload }),
      deleteTopic: (topicId) => invoke('decks_delete_topic', { topicId }),
      exportToText: (topicId, topicName) => invoke('decks_export_to_text', { topicId, topicName }),
      getTopicsWithCardCounts: () => invoke('decks_get_topics_with_card_counts'),
      getFormulaTopics: () => invoke('decks_get_formula_topics'),
      getFormulaMastery: () => invoke('decks_get_formula_mastery'),
      getBookmarkCountsByTopic: (cardIds) => invoke('decks_get_bookmark_counts_by_topic', { cardIds }),
      updateDeckWithCards: (payload) => invoke('decks_update_deck_with_cards', { payload }),
      updateFolderOrder: (folderOrders) => invoke('decks_update_folder_order', { payload: { folderOrders } }),
      toggleFavorite: (topicId) => invoke('decks_toggle_favorite', { topicId }),
      setFavorite: (topicId, isFavorite) => invoke('decks_set_favorite', { payload: { topicId, isFavorite } }),
      deleteTag: (tag) => invoke('decks_delete_tag', { tag }),
      batchUpdateCardTosTopic: (updates) => invoke('decks_batch_update_card_tos_topic', { updates }),
      getUntaggedCards: () => invoke('decks_get_untagged_cards'),
      classifyDatabaseTos: (payload) => invoke('decks_classify_database_tos', { payload: payload ?? null }),
      classifyCardsBatch: (cards) => invoke('decks_classify_cards_batch', { cards }),
    },

    folders: {
      getAll: (payload) => invoke('folders_get_all', { payload: payload ?? null }),
      create: (payload) => invoke('folders_create', { payload }),
      delete: (payload) => invoke('folders_delete', { payload }),
      setParent: (payload) => invoke('folders_set_parent', { payload }),
      reorder: (orders) => invoke('folders_reorder', { payload: { orders } }),
      rename: (folderId, newName) => invoke('folders_rename', { payload: { folderId, newName } }),
    },

    data: {
      getCards: (topicId) => invoke('data_get_cards', { topicId: topicId ?? null }),
      getCardsWithProgress: (topicId) => invoke('data_get_cards_with_progress', { topicId }),
      getProgress: (cardId) => invoke('data_get_progress', { cardId }),
      saveProgress: (payload) => invoke('data_save_progress', { payload }),
      recordActivity: (payload) => invoke('data_record_activity', { payload }),
      getActivityHistory: () => invoke('data_get_activity_history'),
      getAccuracyTrendAll: (lookbackOrStart) => invoke('data_get_accuracy_trend_all', { lookbackOrStart }),
      getAccuracyTrendSubject: (fullSubject, lookbackOrStart) =>
        invoke('data_get_accuracy_trend_subject', { fullSubject, lookbackOrStart }),
      updateTimeSpent: (today, minutes) => invoke('data_update_time_spent', { today, minutes }),
      getDashboardStats: () => invoke('data_get_dashboard_stats'),
      getSubjectBreakdown: () => invoke('data_get_subject_breakdown'),
      getSubjectProgress: () => invoke('data_get_subject_progress'),
      getGlobalStats: () => invoke('data_get_global_stats'),
      clearAllData: () => invoke('data_clear_all_data'),
      resetProgress: () => invoke('data_reset_progress'),
      exportDecks: (opts) => invoke('data_export_decks', { opts: opts ?? null }),
      getDeckCatalog: () => invoke('data_get_deck_catalog'),
      analyzeImport: (parsed) => invoke('data_analyze_import', { parsed }),
      exportSelectedDecks: (topicIds) => invoke('data_export_selected_decks', { topicIds }),
      importDecks: (parsed, opts) => invoke('data_import_decks', { parsed, opts: opts ?? null }),
      getAllCardsByTopic: (topicId) => invoke('data_get_all_cards_by_topic', { topicId }),
      getCardsPrioritized: (topicId) => invoke('data_get_cards_prioritized', { topicId }),
      getDueCards: (topicId) => invoke('data_get_due_cards', { topicId }),
      getDueCardCount: (topicId) => invoke('data_get_due_card_count', { topicId }),
      getFlashcardSchedule: () => invoke('data_get_flashcard_schedule'),
      recordCardResult: (payload) => invoke('data_record_card_result', { payload }),
      recordCardResultsBatch: (payload) => invoke('data_record_card_results_batch', { payload }),
      saveExamSession: (payload) => invoke('data_save_exam_session', { payload }),
      getExamSessions: (limit) => invoke('data_get_exam_sessions', { limit: limit ?? null }),
      deleteExamSession: (id) => invoke('data_delete_exam_session', { id }),
      clearExamSessions: () => invoke('data_clear_exam_sessions'),
      exportDatabaseAndImages: () => invoke('data_export_database_and_images'),
      getContentCoverage: () => invoke('data_get_content_coverage'),
      getTosCoverageMatrix: () => invoke('data_get_tos_coverage_matrix'),
      getCardsByTosTopic: (payload) => invoke('data_get_cards_by_tos_topic', { payload: payload ?? null }),
      getQuestionLengthDistribution: () => invoke('data_get_question_length_distribution'),
      getAnswerPositionCounts: () => invoke('data_get_answer_position_counts'),
      getAnswerPositionBySubject: () => invoke('data_get_answer_position_by_subject'),
      getResponseTimeDistribution: () => invoke('data_get_response_time_distribution'),
    },

    gauntlet: {
      getPoolSizes: (payload) => invoke('gauntlet_get_pool_sizes', { payload: payload ?? null }),
      getQuestions: (payload) => invoke('gauntlet_get_questions', { payload }),
      getRatings: () => invoke('gauntlet_get_ratings'),
      resetRatings: () => invoke('gauntlet_reset_ratings'),
      saveRun: (payload) => invoke('gauntlet_save_run', { payload }),
      getRuns: (payload) => invoke('gauntlet_get_runs', { payload: payload ?? null }),
      getRunAnswers: (runId) => invoke('gauntlet_get_run_answers', { runId }),
      getBests: () => invoke('gauntlet_get_bests'),
      getPaceStats: () => invoke('gauntlet_get_pace_stats'),
      rewardReviewElo: (subject, count) => invoke('gauntlet_reward_review_elo', { subject, count: count ?? null }),
      flagQuestion: (payload) => invoke('gauntlet_flag_question', { payload }),
      unflagQuestion: (payload) => invoke('gauntlet_unflag_question', { payload }),
      getFlaggedQuestions: (payload) => invoke('gauntlet_get_flagged_questions', { payload: payload ?? null }),
      getWeakTosTopics: (payload) => invoke('gauntlet_get_weak_tos_topics', { payload: payload ?? null }),
      getEdaStats: () => invoke('gauntlet_get_eda_stats'),
      getExcludedQuestions: (payload) => invoke('gauntlet_get_excluded_questions', { payload: payload ?? null }),
      reinsertQuestions: (payload) => invoke('gauntlet_reinsert_questions', { payload }),
      getTopicAccuracyStats: (payload) => invoke('gauntlet_get_topic_accuracy_stats', { payload: payload ?? null }),
    },

    file: {
      import: () => invoke('file_import'),
      export: (data) => invoke('file_export', { data }),
    },

    saveImage: (srcPath) => invoke('save_image', { srcPath }),
    explainQuestion: (payload) => invoke('ai_explain', { payload }),
    explainFlashcard: (payload) => invoke('ai_explain_flashcard', { payload }),
    summarizeDeck: (payload) => invoke('ai_summarize_deck', { payload }),
    getUsageLimits: () => invoke('ai_get_usage_limits'),
    refreshUsageLimits: () => invoke('ai_refresh_usage_limits'),

    app: {
      getInfo: () => invoke('app_get_info'),
      checkForUpdate: () => invoke('app_check_for_update'),
      downloadUpdate: () => invoke('app_download_update'),
      installUpdate: () => invoke('app_install_update'),
      onUpdateStatus: (callback) => makeEventSubscriber('app:updateStatus', callback),
      openReleasePage: (url) => invoke('app_open_release_page', { url }),
    },

    config: {
      setApiKey: (key) => invoke('config_set_api_key', { key }),
      getApiKeyStatus: () => invoke('config_get_api_key'),
      getSettings: () => invoke('config_get_settings'),
      updateSettings: (settings) => invoke('config_update_settings', { settings }),
      getImagesPath: () => invoke('config_get_images_path'),
      selectImagesPath: () => invoke('config_select_images_path'),
      setImagesPath: (imagesPath) => invoke('config_set_images_path', { imagesPath }),
      getDBPath: () => invoke('config_get_db_path'),
      selectDBPath: () => invoke('config_select_db_path'),
      setDBPath: (dbPath) => invoke('config_set_db_path', { dbPath }),
    },

    shell: {
      openExternal: (url) => invoke('shell_open_external', { url }),
    },

    tts: {
      synthesize: async (text, modelPath) => {
        const res = await invoke<{ success: boolean; audioData?: number[]; error?: string }>('tts_synthesize', {
          text,
          modelPath: modelPath ?? null,
        })
        if (res.success && Array.isArray(res.audioData)) {
          return { success: true, audioData: new Uint8Array(res.audioData) }
        }
        return { success: false, error: res.error }
      },
      speak: (text, modelPath, volume) =>
        invoke('tts_speak', { text, modelPath: modelPath ?? null, volume: volume ?? null }),
      setVolume: (volume) => invoke('tts_set_volume', { volume }),
      stop: () => invoke('tts_stop'),
      isAvailable: (modelPath) => invoke('tts_is_available', { modelPath: modelPath ?? null }),
      selectVoiceModel: () => invoke('tts_select_voice_model'),
      onEnded: (callback) => makeEventSubscriber('tts:ended', () => callback()),
    },

    windowControls: {
      minimize: () => { win().minimize().catch(() => {}) },
      maximize: () => { win().toggleMaximize().catch(() => {}) },
      close: () => { win().close().catch(() => {}) },
      isMaximized: () => win().isMaximized(),
      onMaximizedChanged: (callback) => makeEventSubscriber('window:maximized', callback),
      onFullscreenChanged: (callback) => makeEventSubscriber('window:fullscreen', callback),
    },

    print: {
      open: (topicId, title) => invoke('print_open', { topicId, title }),
      sendReady: () => {},
      toPDF: async (suggestedName, themeVars) => {
        try {
          const cssChunks: string[] = []
          for (const sheet of Array.from(document.styleSheets)) {
            try {
              const rules = Array.from(sheet.cssRules || [])
              cssChunks.push(rules.map((r) => r.cssText).join('\n'))
            } catch {
              // Skip cross-origin sheets if any
            }
          }
          const varsCss = Object.entries(themeVars || {})
            .map(([k, v]) => `${k}: ${v};`)
            .join('\n')
          const paperBg = themeVars?.['--pt-bg-paper'] || '#ffffff'
          const bodyHtml = document.getElementById('root')?.innerHTML || document.body.innerHTML

          const html = `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8" />
<style>
${cssChunks.join('\n')}
:root { ${varsCss} }
@page { size: A4 portrait; margin: 1cm 1.2cm; }
html, body, #root {
  height: auto !important;
  overflow: visible !important;
  background: ${paperBg} !important;
  -webkit-print-color-adjust: exact !important;
  print-color-adjust: exact !important;
}
.print\\:hidden { display: none !important; }
div[class*="overflow-y-auto"], div[class*="overflow-hidden"] {
  overflow: visible !important;
  height: auto !important;
  max-height: none !important;
}
</style>
</head>
<body><div id="root">${bodyHtml}</div></body>
</html>`

          const res = await invoke<{ success: boolean; canceled?: boolean; fallbackToPrint?: boolean; error?: string }>(
            'print_to_pdf',
            { suggestedName: suggestedName || 'TestPaper', html }
          )
          if (res?.fallbackToPrint) {
            window.print()
            return { success: true }
          }
          return res
        } catch (e) {
          return { success: false, error: e instanceof Error ? e.message : String(e) }
        }
      },
    },

    zoom: {
      get: () => cachedZoomPercent,
      getZoomFactor: () => invoke<number>('zoom_get_factor'),
      onChanged: (callback) => makeEventSubscriber('zoom:changed', callback),
      step: (direction) => {
        invoke<number>('zoom_step', { direction })
          .then((pct) => { cachedZoomPercent = pct })
          .catch(() => {})
      },
    },
  }
}

// Auto-initialize immediately on module load so module-level consumers
// (e.g. useTTS platform detection) see window.electron synchronously.
initTauriBridge()

const MIGRATION_FLAG = 'ecengine:electron-storage-migrated-v1'

/**
 * One-time read-only migration of Electron's Chromium `Local Storage/leveldb`
 * (Checklist progress, bookmarks, TTS/sound prefs) into Tauri's WebView localStorage.
 * Must be awaited before importing App/Zustand stores so stores hydrate with migrated data.
 */
export async function hydrateElectronLocalStorage(): Promise<void> {
  if (!isTauriRuntime()) return
  try {
    if (window.localStorage.getItem(MIGRATION_FLAG) === '1') return
    const res = await invoke<{ success: boolean; data?: Record<string, string> }>(
      'config_import_electron_local_storage'
    )
    if (res?.success && res.data && typeof res.data === 'object') {
      for (const [key, value] of Object.entries(res.data)) {
        if (window.localStorage.getItem(key) === null && typeof value === 'string') {
          window.localStorage.setItem(key, value)
        }
      }
    }
    window.localStorage.setItem(MIGRATION_FLAG, '1')
  } catch {
    // Non-fatal: continue with fresh localStorage if Electron profile does not exist
  }
}
