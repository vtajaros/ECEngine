// src/types/window.d.ts
// Global Window augmentation for Electron IPC bridge.
// This is the single source of truth for window.electron typing.

export { }  // ensure this is treated as a module

export interface FolderRow {
  id: string
  name: string
  parent_id: string | null
  order_index: number
}

declare global {
  interface Window {
    electron: {
      platform: string
      decks: {
        getTopics: () => Promise<{ success: boolean; data?: any; error?: string }>
        getCardsByTopic: (topicId: string) => Promise<{ success: boolean; data?: any; error?: string }>
        addDeckWithCards: (payload: {
          topicId: string
          name: string
          subject: string
          description: string
          tags: string
          folderName: string
          folderId: string | null
          scope: string
          defaultTosTopicId?: string | null
          cards: Array<{ id: string; type: string; data: string; is_custom: number; tos_topic_id?: string | null }>
        }) => Promise<{ success: boolean; error?: string }>
        deleteTopic: (topicId: string) => Promise<{ success: boolean; error?: string }>
        exportToText: (topicId: number | string, topicName: string) => Promise<{ success: boolean; error?: string }>
        getTopicsWithCardCounts: () => Promise<{ success: boolean; data?: any; error?: string }>
        getFormulaTopics: () => Promise<{ success: boolean; data?: any; error?: string }>
        getFormulaMastery: () => Promise<{ success: boolean; data?: any; error?: string }>
        getBookmarkCountsByTopic: (cardIds: string[]) => Promise<{ success: boolean; data?: Record<string, number>; error?: string }>
        updateDeckWithCards: (payload: {
          deckId: string, title: string, subject: string, description: string,
          tags: string, folderName: string, folderId: string | null, scope: string,
          defaultTosTopicId?: string | null,
          cards: Array<{ id: string, type: string, data: string, isNew: boolean, tos_topic_id?: string | null }>,
          deletedCardIds: string[]
        }) => Promise<{ success: boolean; error?: string }>

        /** @deprecated Legacy deck order by folder name. Use folders.reorder for folder ordering. */
        updateFolderOrder: (folderOrders: Array<{ folderName: string, orderIndex: number }>) => Promise<{ success: boolean; error?: string }>
        toggleFavorite: (topicId: string) => Promise<{ success: boolean; isFavorite?: boolean; error?: string }>
        setFavorite: (topicId: string, isFavorite: boolean) => Promise<{ success: boolean; isFavorite?: boolean; error?: string }>
        deleteTag: (tag: string) => Promise<{ success: boolean; affectedTopics?: number; error?: string }>
        batchUpdateCardTosTopic: (updates: Array<{ id: string; tos_topic_id: string | null }>) => Promise<{ success: boolean; error?: string }>
        getUntaggedCards: () => Promise<{ success: boolean; data?: Array<{ id: string; data: string; type: string; subject: string; topic_name: string }>; error?: string }>
        classifyDatabaseTos: (payload?: { deckId?: string; cardType?: string }) => Promise<{
          success: boolean
          data?: {
            total_cards: number
            auto_classified_cards: number
            subtopic_count: number
            parent_count: number
            flagged_for_review: number
            subject_distribution: Record<string, number>
            top_classifications: Record<string, number>
          }
          error?: string
        }>
        classifyCardsBatch: (cards: Array<{
          id: string
          subject?: string
          deckName?: string
          deckDescription?: string
          defaultTosTopicId?: string | null
          text?: string
          data?: string
          type?: string
        }>) => Promise<{
          success: boolean
          data?: Array<{ id: string; tosTopicId: string | null; confident: boolean }>
          error?: string
        }>
      }
      folders: {
        getAll(payload?: { scope?: string }): Promise<{ success: boolean; data?: FolderRow[]; error?: string }>
        create(payload: { name: string, parentId?: string | null, scope?: string }): Promise<{ success: boolean; data?: FolderRow; error?: string }>
        delete(payload: { folderId: string, scope?: string } | string): Promise<{ success: boolean; error?: string }>
        setParent(payload: { folderId: string, parentId: string | null, scope?: string }): Promise<{ success: boolean; error?: string }>
        reorder(orders: Array<{ id: string; order_index: number }>): Promise<{ success: boolean; error?: string }>
        rename(folderId: string, newName: string): Promise<{ success: boolean; error?: string }>
      }
      data: {
        getCards: (topicId?: string) => Promise<{ success: boolean; data?: any; error?: string }>
        getProgress: (cardId: string) => Promise<{ success: boolean; data?: any; error?: string }>
        saveProgress: (payload: { cardId: string, easeFactor: number, interval: number, repetitions: number, nextReview: string, lastReviewed: string, correctIncrement: number, lastResult: string, quality?: number | null, responseMs?: number | null, answeredAt?: number | null, mode?: 'learn' | 'test' | 'flashcard' }) => Promise<{ success: boolean; error?: string }>
        recordActivity: (payload: { today: string, correctInc: number, totalInc: number }) => Promise<{ success: boolean; error?: string }>
        getActivityHistory: () => Promise<{ success: boolean; data?: any; error?: string }>
        getAccuracyTrendAll: (lookbackOrStart: number | string) => Promise<{ success: boolean; data?: any; error?: string }>
        getAccuracyTrendSubject: (fullSubject: string, lookbackOrStart: number | string) => Promise<{ success: boolean; data?: any; error?: string }>
        updateTimeSpent: (today: string, minutes: number) => Promise<{ success: boolean; error?: string }>
        getDashboardStats: () => Promise<{ success: boolean; data?: any; error?: string }>
        getSubjectBreakdown: () => Promise<{ success: boolean; data?: any; error?: string }>
        getSubjectProgress: () => Promise<{ success: boolean; data?: any; error?: string }>
        getGlobalStats: () => Promise<{ success: boolean; data?: any; error?: string }>
        clearAllData: () => Promise<{ success: boolean; error?: string }>
        resetProgress: () => Promise<{ success: boolean; error?: string }>
        exportDecks: (opts?: { topicIds?: string[]; types?: string[] }) => Promise<{ success: boolean; data?: string; error?: string }>
        getDeckCatalog: () => Promise<{ success: boolean; data?: Array<{ id: string; name: string; subject: string; flashcard: number; mcq: number; formula: number; concept: number }>; error?: string }>
        analyzeImport: (parsed: unknown) => Promise<{ success: boolean; data?: Array<{ id: string; name: string; subject: string; total: number; counts: Record<string, number>; status: 'new' | 'identical' | 'conflict' }>; error?: string }>
        exportSelectedDecks: (topicIds: string[]) => Promise<{ success: boolean; data?: string; error?: string }>
        importDecks: (parsed: unknown, opts?: { topicIds?: string[]; resolutions?: Record<string, 'overwrite' | 'copy'> }) => Promise<{ success: boolean; data?: string; error?: string }>
        getAllCardsByTopic: (topicId: string) => Promise<{ success: boolean; data?: any; error?: string }>
        getCardsPrioritized: (topicId: string) => Promise<{ success: boolean; data?: any; error?: string }>
        getDueCards: (topicId: string) => Promise<{ success: boolean; data?: any; error?: string }>
        getDueCardCount: (topicId: string) => Promise<{ success: boolean; data?: any; error?: string }>
        getFlashcardSchedule: () => Promise<{ success: boolean; data?: any; error?: string }>
        getCardsWithProgress: (topicId: string) => Promise<{ success: boolean; data?: any; error?: string }>
        /** Write MCQ correctness without touching SM-2 fields. Safe to call for native MCQ cards only. */
        recordCardResult: (payload: { cardId: string, isCorrect: boolean, lastReviewed: string, mode?: 'learn' | 'test', responseMs?: number | null, answeredAt?: number | null }) => Promise<{ success: boolean; error?: string }>
        recordCardResultsBatch: (payload: { results: Array<{ cardId: string, isCorrect: boolean, lastReviewed: string, mode?: 'learn' | 'test', responseMs?: number | null, answeredAt?: number | null }> }) => Promise<{ success: boolean; error?: string }>
        saveExamSession: (payload: {
          id?: string
          topicId?: string | null
          mode: string
          startedAt?: string | number
          finishedAt?: string | number
          score: number
          total: number
          answers?: string
        }) => Promise<{ success: boolean; data?: { id: string }; error?: string }>
        getExamSessions: (limit?: number) => Promise<{ success: boolean; data?: any[]; error?: string }>
        deleteExamSession: (id: string) => Promise<{ success: boolean; error?: string }>
        clearExamSessions: () => Promise<{ success: boolean; error?: string }>
        exportDatabaseAndImages: () => Promise<{ success: boolean; canceled?: boolean; folderPath?: string; error?: string }>
        getContentCoverage: () => Promise<{ success: boolean; data?: any; error?: string }>
        getTosCoverageMatrix: () => Promise<{
          success: boolean
          data?: {
            totalCards: number
            totalClassified: number
            totalUnclassified: number
            bySubject: Record<
              string,
              {
                totalCards: number
                classifiedCards: number
                unclassifiedCards: number
                countsByTosId: Record<string, number>
              }
            >
          }
          error?: string
        }>
        getCardsByTosTopic: (payload?: {
          tosTopicId?: string | null
          subject?: string
          isUnclassified?: boolean
          search?: string
          limit?: number
          offset?: number
        }) => Promise<{
          success: boolean
          data?: {
            cards: Array<{
              id: string
              topicId: string
              deckName: string
              subject: string
              type: string
              difficulty: string | null
              tosTopicId: string | null
              preview: string
              tags: string[]
              orderIndex?: number
              cardNumber?: number
              hasImage?: boolean
              imagePath?: string | null
              choices?: string[]
              answer?: number | string
              explanation?: string
              back?: string
              latex?: string
              description?: string
              variables?: Record<string, string> | string
              imagePathBack?: string | null
            }>
            total: number
          }
          error?: string
        }>
        getQuestionLengthDistribution: () => Promise<{ success: boolean; data?: any; error?: string }>
        getAnswerPositionCounts: () => Promise<{ success: boolean; data?: any; error?: string }>
        getAnswerPositionBySubject: () => Promise<{ success: boolean; data?: any; error?: string }>
        getResponseTimeDistribution: () => Promise<{ success: boolean; data?: any; error?: string }>
      }
      gauntlet: {
        getPoolSizes: (payload?: { allowSolutions?: boolean; tosTopicId?: string; tosTopicIds?: string[] }) => Promise<{ success: boolean; data?: any; error?: string }>
        getQuestions: (payload: { counts: Array<{ subject: string; count: number }>; excludeIds?: string[]; allowSolutions?: boolean; tosTopicId?: string; tosTopicIds?: string[]; scope?: 'gauntlet' | 'all' }) => Promise<{ success: boolean; data?: any[]; error?: string }>
        getRatings: () => Promise<{ success: boolean; data?: any; error?: string }>
        resetRatings: () => Promise<{ success: boolean; error?: string }>
        saveRun: (payload: unknown) => Promise<{ success: boolean; data?: any; error?: string }>
        getRuns: (payload?: { limit?: number; offset?: number }) => Promise<{ success: boolean; data?: any[]; error?: string }>
        getRunAnswers: (runId: string) => Promise<{ success: boolean; data?: any[]; error?: string }>
        getBests: () => Promise<{ success: boolean; data?: any[]; error?: string }>
        getPaceStats: () => Promise<{ success: boolean; data?: Array<{ subject: string; n: number; avgMs: number }>; error?: string }>
        rewardReviewElo: (subject: string, count?: number) => Promise<{ success: boolean; data?: { gained: number; newRating: number }; error?: string }>
        flagQuestion: (payload: { cardId: string; reason?: string }) => Promise<{ success: boolean; error?: string }>
        unflagQuestion: (payload: { cardId: string }) => Promise<{ success: boolean; error?: string }>
        getFlaggedQuestions: (payload?: { cardIds?: string[] }) => Promise<{ success: boolean; data?: Record<string, { reason: string | null; flaggedAt: number }>; error?: string }>
        getWeakTosTopics: (payload?: {
          subject?: string
          limit?: number
          mode?: 'all' | 'survival' | 'timed'
          sortBy?: 'misses' | 'accuracy'
          scope?: 'gauntlet' | 'all'
        }) => Promise<{
          success: boolean
          data?: Array<{
            tosTopicId: string
            subject: 'MATH' | 'GEAS' | 'ELECS' | 'EST'
            totalAnswers: number
            correctAnswers: number
            wrongAnswers: number
            accuracy: number
          }>
          error?: string
        }>
        getEdaStats: () => Promise<{ success: boolean; data?: any; error?: string }>
        getExcludedQuestions: (payload?: {
          type?: 'flagged' | 'problem_solving' | 'all'
          subject?: string
          reason?: string
          search?: string
          limit?: number
          offset?: number
        }) => Promise<{ success: boolean; data?: any; error?: string }>
        reinsertQuestions: (payload: { cardIds: string[] }) => Promise<{ success: boolean; error?: string }>
        getTopicAccuracyStats: (payload?: {
          subject?: string
          scope?: 'gauntlet' | 'all'
          sortBy?: 'code' | 'accuracy_asc' | 'accuracy_desc' | 'misses' | 'attempts'
        }) => Promise<{
          success: boolean
          data?: Array<{
            tosTopicId: string
            code: string
            subject: 'MATH' | 'GEAS' | 'ELECS' | 'EST'
            totalCards: number
            studiedCards: number
            totalAnswers: number
            correctAnswers: number
            wrongAnswers: number
            accuracy: number | null
            studyProgress: number
          }>
          error?: string
        }>
      }
      file: {
        import: (filePath?: string) => Promise<{ success: boolean; data?: string; canceled?: boolean; error?: string }>
        export: (data: unknown, savePath?: string) => Promise<{ success: boolean; canceled?: boolean; error?: string }>
      }
      saveImage: (srcPath: string) => Promise<{ success: boolean; filename?: string; error?: string }>
      explainQuestion: (payload: {
        question: string
        choices: string[]
        correctAnswerIndex: number
      }) => Promise<{ text?: string; error?: string; status?: number; detail?: string }>
      explainFlashcard: (payload: {
        term: string
        definition: string
      }) => Promise<{ text?: string; error?: string; status?: number; detail?: string }>
      summarizeDeck: (payload: {
        title?: string
        subject?: string
        cardItems: string[]
        totalCards: number
      }) => Promise<{ text?: string; error?: string; status?: number; detail?: string }>
      getUsageLimits: () => Promise<{
        success: boolean
        isConfigured: boolean
        usage: {
          limitRequests: number
          remainingRequests: number
          resetRequests: string
          limitTokens: number
          remainingTokens: number
          resetTokens: string
          lastUpdated: number
        } | null
        error?: string
      }>
      refreshUsageLimits: () => Promise<{
        success: boolean
        isConfigured: boolean
        usage: {
          limitRequests: number
          remainingRequests: number
          resetRequests: string
          limitTokens: number
          remainingTokens: number
          resetTokens: string
          lastUpdated: number
        } | null
        error?: string
      }>
      app: {
        getInfo: () => Promise<{ version: string; releaseDate?: string; copyright: string; supportsAutoUpdate?: boolean }>
        checkForUpdate: () => Promise<{ currentVersion: string; updateAvailable: boolean; latestVersion?: string; releaseUrl?: string; supportsAutoUpdate?: boolean; error?: string }>
        downloadUpdate: () => Promise<{ success: boolean; error?: string }>
        installUpdate: () => Promise<{ success: boolean; error?: string }>
        onUpdateStatus: (
          callback: (
            status:
              | { state: 'checking' }
              | { state: 'downloading'; percent: number; bytesPerSecond: number; transferred: number; total: number }
              | { state: 'downloaded'; version?: string }
              | { state: 'error'; message: string }
          ) => void
        ) => () => void
        openReleasePage: (url: string) => Promise<{ success: boolean }>
      }
      config: {
        setApiKey: (key: string) => Promise<{ success: boolean; error?: string }>
        getApiKeyStatus: () => Promise<{ configured: boolean }>
        getSettings: () => Promise<{ examDate?: string; preboardDate?: string | null; katexScale?: number; katexBold?: boolean; sidebarCollapsed?: boolean; windowControlsMode?: 'auto' | 'show' | 'hide'; windowControlsAutoHide?: boolean; windowControlsAutoReason?: string | null; autoCheckUpdates?: boolean }>
        updateSettings: (settings: { examDate?: string; preboardDate?: string | null; katexScale?: number; katexBold?: boolean; sidebarCollapsed?: boolean; windowControlsMode?: 'auto' | 'show' | 'hide'; autoCheckUpdates?: boolean }) => Promise<{ success: boolean; error?: string }>
        getImagesPath: () => Promise<{ imagesPath: string }>
        selectImagesPath: () => Promise<{ success: boolean; canceled?: boolean; imagesPath?: string; error?: string }>
        setImagesPath: (imagesPath: string) => Promise<{ success: boolean; imagesPath?: string; error?: string }>
        getDBPath: () => Promise<{ dbPath: string }>
        selectDBPath: () => Promise<{ success: boolean; canceled?: boolean; dbPath?: string; error?: string }>
        setDBPath: (dbPath: string) => Promise<{ success: boolean; dbPath?: string; error?: string }>
      }
      shell: {
        openExternal: (url: string) => Promise<void>
      }
      tts: {
        synthesize: (text: string, modelPath?: string) => Promise<{ success: boolean; audioData?: Uint8Array; error?: string }>
        speak: (text: string, modelPath?: string, volume?: number) => Promise<void>
        setVolume?: (volume: number) => Promise<void>
        stop: () => Promise<void>
        isAvailable: (modelPath?: string) => Promise<{ piperInstalled: boolean; modelConfigured: boolean; defaultModelPath?: string; availableModels?: string[] }>
        selectVoiceModel: () => Promise<{ success: boolean; canceled?: boolean; filePath?: string; error?: string }>
        onEnded: (callback: () => void) => () => void
      }
      windowControls: {
        minimize: () => void
        maximize: () => void
        close: () => void
        isMaximized?: () => Promise<boolean>
        onMaximizedChanged?: (callback: (isMaximized: boolean) => void) => () => void
        onFullscreenChanged: (callback: (isFullscreen: boolean) => void) => () => void
      }
      print: {
        open: (topicId: string, title: string) => Promise<{ success: boolean; error?: string }>
        sendReady?: () => void
        toPDF: (
          suggestedName: string,
          themeVars: Record<string, string>,
          topicId: string,
          title: string,
          theme: string,
          layout: string,
          options?: {
            showAnswers?: boolean
            showSolutions?: boolean
            boldSide?: string
          }
        ) => Promise<{ success: boolean; canceled?: boolean; error?: string }>
      }
      zoom: {
        get: () => number
        getZoomFactor?: () => Promise<number>
        onChanged: (callback: (percent: number) => void) => () => void
        step: (direction: 1 | -1) => void
      }
    }
  }
}
