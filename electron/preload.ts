import { contextBridge, ipcRenderer, webFrame } from 'electron'

contextBridge.exposeInMainWorld('electron', {
  platform: process.platform,

  decks: {
    getTopics: () => ipcRenderer.invoke('decks:getTopics'),
    getCardsByTopic: (topicId: string) => ipcRenderer.invoke('decks:getCardsByTopic', topicId),
    addDeckWithCards: (payload: any) => ipcRenderer.invoke('decks:addDeckWithCards', payload),
    deleteTopic: (topicId: string) => ipcRenderer.invoke('decks:deleteTopic', topicId),
    exportToText: (topicId: number | string, topicName: string) => ipcRenderer.invoke('decks:exportToText', topicId, topicName),
    getTopicsWithCardCounts: () => ipcRenderer.invoke('decks:getTopicsWithCardCounts'),
    getFormulaTopics: () => ipcRenderer.invoke('decks:getFormulaTopics'),
    getFormulaMastery: () => ipcRenderer.invoke('decks:getFormulaMastery'),
    getBookmarkCountsByTopic: (cardIds: string[]) => ipcRenderer.invoke('decks:getBookmarkCountsByTopic', cardIds),
    updateDeckWithCards: (payload: any) => ipcRenderer.invoke('decks:updateDeckWithCards', payload),

    updateFolderOrder: (folderOrders: Array<{ folderName: string, orderIndex: number }>) =>
      ipcRenderer.invoke('decks:updateFolderOrder', { folderOrders }),
    toggleFavorite: (topicId: string) => ipcRenderer.invoke('decks:toggleFavorite', topicId),
    setFavorite: (topicId: string, isFavorite: boolean) => ipcRenderer.invoke('decks:setFavorite', { topicId, isFavorite }),
    deleteTag: (tag: string) => ipcRenderer.invoke('decks:deleteTag', tag),
    batchUpdateCardTosTopic: (updates: Array<{ id: string; tos_topic_id: string | null }>) =>
      ipcRenderer.invoke('decks:batchUpdateCardTosTopic', updates),
    getUntaggedCards: () => ipcRenderer.invoke('decks:getUntaggedCards'),
    classifyDatabaseTos: (payload?: { deckId?: string; cardType?: string }) =>
      ipcRenderer.invoke('decks:classifyDatabaseTos', payload),
    classifyCardsBatch: (cards: Array<{ id: string; subject?: string; deckName?: string; deckDescription?: string; defaultTosTopicId?: string | null; text?: string; data?: string; type?: string }>) =>
      ipcRenderer.invoke('decks:classifyCardsBatch', cards),
  },
  folders: {
    getAll: (payload?: { scope?: string }): Promise<any> => ipcRenderer.invoke('folders:getAll', payload),
    create: (payload: { name: string, parentId?: string | null, scope?: string }): Promise<any> => ipcRenderer.invoke('folders:create', payload),
    delete: (payload: { folderId: string, scope?: string } | string): Promise<any> => ipcRenderer.invoke('folders:delete', payload),
    setParent: (payload: { folderId: string, parentId: string | null, scope?: string }): Promise<any> => ipcRenderer.invoke('folders:setParent', payload),
    reorder: (orders: Array<{ id: string; order_index: number }>): Promise<any> => ipcRenderer.invoke('folders:reorder', { orders }),
    rename: (folderId: string, newName: string): Promise<any> => ipcRenderer.invoke('folders:rename', { folderId, newName }),
  },
  data: {
    getCards: (topicId?: string) => ipcRenderer.invoke('data:getCards', topicId),
    getCardsWithProgress: (topicId: string) => ipcRenderer.invoke('data:getCardsWithProgress', topicId),
    getProgress: (cardId: string) => ipcRenderer.invoke('data:getProgress', cardId),
    saveProgress: (payload: any) => ipcRenderer.invoke('data:saveProgress', payload),
    recordActivity: (payload: any) => ipcRenderer.invoke('data:recordActivity', payload),
    getActivityHistory: () => ipcRenderer.invoke('data:getActivityHistory'),
    getAccuracyTrendAll: (lookbackOrStart: number | string) => ipcRenderer.invoke('data:getAccuracyTrendAll', lookbackOrStart),
    getAccuracyTrendSubject: (fullSubject: string, lookbackOrStart: number | string) => ipcRenderer.invoke('data:getAccuracyTrendSubject', fullSubject, lookbackOrStart),
    updateTimeSpent: (today: string, minutes: number) => ipcRenderer.invoke('data:updateTimeSpent', today, minutes),
    getDashboardStats: () => ipcRenderer.invoke('data:getDashboardStats'),
    getSubjectBreakdown: () => ipcRenderer.invoke('data:getSubjectBreakdown'),
    getSubjectProgress: () => ipcRenderer.invoke('data:getSubjectProgress'),
    getGlobalStats: () => ipcRenderer.invoke('data:getGlobalStats'),
    clearAllData: () => ipcRenderer.invoke('data:clearAllData'),
    resetProgress: () => ipcRenderer.invoke('data:resetProgress'),
    exportDecks: (opts?: { topicIds?: string[]; types?: string[] }) => ipcRenderer.invoke('data:exportDecks', opts),
    getDeckCatalog: () => ipcRenderer.invoke('data:getDeckCatalog'),
    analyzeImport: (parsed: any) => ipcRenderer.invoke('data:analyzeImport', parsed),
    exportSelectedDecks: (topicIds: string[]) => ipcRenderer.invoke('data:exportSelectedDecks', topicIds),
    importDecks: (parsed: any, opts?: { topicIds?: string[]; resolutions?: Record<string, 'overwrite' | 'copy'> }) => ipcRenderer.invoke('data:importDecks', parsed, opts),
    getAllCardsByTopic: (topicId: string) => ipcRenderer.invoke('data:getAllCardsByTopic', topicId),
    getCardsPrioritized: (topicId: string) => ipcRenderer.invoke('data:getCardsPrioritized', topicId),
    getDueCards: (topicId: string) => ipcRenderer.invoke('data:getDueCards', topicId),
    getDueCardCount: (topicId: string) => ipcRenderer.invoke('data:getDueCardCount', topicId),
    getFlashcardSchedule: () => ipcRenderer.invoke('data:getFlashcardSchedule'),
    recordCardResult: (payload: { cardId: string; isCorrect: boolean }) =>
      ipcRenderer.invoke('data:recordCardResult', payload),
    recordCardResultsBatch: (payload: { results: any[] }) =>
      ipcRenderer.invoke('data:recordCardResultsBatch', payload),
    saveExamSession: (payload: any) => ipcRenderer.invoke('data:saveExamSession', payload),
    getExamSessions: (limit?: number) => ipcRenderer.invoke('data:getExamSessions', limit),
    deleteExamSession: (id: string) => ipcRenderer.invoke('data:deleteExamSession', id),
    clearExamSessions: () => ipcRenderer.invoke('data:clearExamSessions'),
    exportDatabaseAndImages: (): Promise<{ success: boolean; canceled?: boolean; folderPath?: string; error?: string }> =>
      ipcRenderer.invoke('data:exportDatabaseAndImages'),
    getContentCoverage: () => ipcRenderer.invoke('data:getContentCoverage'),
    getTosCoverageMatrix: () => ipcRenderer.invoke('data:getTosCoverageMatrix'),
    getCardsByTosTopic: (payload: any) => ipcRenderer.invoke('data:getCardsByTosTopic', payload),
    getQuestionLengthDistribution: () => ipcRenderer.invoke('data:getQuestionLengthDistribution'),
    getAnswerPositionCounts: () => ipcRenderer.invoke('data:getAnswerPositionCounts'),
    getAnswerPositionBySubject: () => ipcRenderer.invoke('data:getAnswerPositionBySubject'),
    getResponseTimeDistribution: () => ipcRenderer.invoke('data:getResponseTimeDistribution'),
  },
  gauntlet: {
    getPoolSizes: (payload?: { allowSolutions?: boolean; tosTopicId?: string; tosTopicIds?: string[] }) =>
      ipcRenderer.invoke('gauntlet:getPoolSizes', payload),
    getQuestions: (payload: { counts: Array<{ subject: string; count: number }>; excludeIds?: string[]; allowSolutions?: boolean; tosTopicId?: string; tosTopicIds?: string[]; scope?: 'gauntlet' | 'all' }) =>
      ipcRenderer.invoke('gauntlet:getQuestions', payload),
    getRatings: () => ipcRenderer.invoke('gauntlet:getRatings'),
    saveRun: (payload: unknown) => ipcRenderer.invoke('gauntlet:saveRun', payload),
    getRuns: (payload?: { limit?: number; offset?: number }) => ipcRenderer.invoke('gauntlet:getRuns', payload),
    getRunAnswers: (runId: string) => ipcRenderer.invoke('gauntlet:getRunAnswers', runId),
    getBests: () => ipcRenderer.invoke('gauntlet:getBests'),
    getPaceStats: () => ipcRenderer.invoke('gauntlet:getPaceStats'),
    rewardReviewElo: (subject: string, count?: number) => ipcRenderer.invoke('gauntlet:rewardReviewElo', subject, count),
    resetRatings: () => ipcRenderer.invoke('gauntlet:resetRatings'),
    flagQuestion: (payload: { cardId: string; reason?: string }) =>
      ipcRenderer.invoke('gauntlet:flagQuestion', payload),
    unflagQuestion: (payload: { cardId: string }) =>
      ipcRenderer.invoke('gauntlet:unflagQuestion', payload),
    getFlaggedQuestions: (payload?: { cardIds?: string[] }) =>
      ipcRenderer.invoke('gauntlet:getFlaggedQuestions', payload),
    getWeakTosTopics: (payload?: {
      subject?: string
      limit?: number
      mode?: string
      sortBy?: string
      scope?: 'gauntlet' | 'all'
    }) => ipcRenderer.invoke('gauntlet:getWeakTosTopics', payload),
    getEdaStats: () => ipcRenderer.invoke('gauntlet:getEdaStats'),
    getExcludedQuestions: (payload?: {
      type?: 'flagged' | 'problem_solving' | 'all'
      subject?: string
      reason?: string
      search?: string
      limit?: number
      offset?: number
    }) => ipcRenderer.invoke('gauntlet:getExcludedQuestions', payload),
    reinsertQuestions: (payload: { cardIds: string[] }) =>
      ipcRenderer.invoke('gauntlet:reinsertQuestions', payload),
    getTopicAccuracyStats: (payload?: {
      subject?: string
      scope?: 'gauntlet' | 'all'
      sortBy?: 'code' | 'accuracy_asc' | 'accuracy_desc' | 'misses' | 'attempts'
    }) => ipcRenderer.invoke('gauntlet:getTopicAccuracyStats', payload),
  },
  file: {
    import: (filePath?: string) => ipcRenderer.invoke('file:import', filePath),
    export: (data: unknown, savePath?: string) => ipcRenderer.invoke('file:export', data, savePath),
  },
  saveImage: (srcPath: string): Promise<{ success: boolean; filename?: string; error?: string }> =>
    ipcRenderer.invoke('save-image', srcPath),
  explainQuestion: (payload: {
    question: string
    choices: string[]
    correctAnswerIndex: number
    // apiKey removed — key is managed exclusively in the main process
  }): Promise<{ text?: string; error?: string }> =>
    ipcRenderer.invoke('ai:explain', payload),
  explainFlashcard: (payload: { term: string; definition: string }) =>
    ipcRenderer.invoke('ai:explainFlashcard', payload),
  summarizeDeck: (payload: {
    title?: string
    subject?: string
    cardItems: string[]
    totalCards: number
  }): Promise<{ text?: string; error?: string; status?: number; detail?: string }> =>
    ipcRenderer.invoke('ai:summarizeDeck', payload),
  getUsageLimits: (): Promise<{ success: boolean; isConfigured: boolean; usage: any; error?: string }> =>
    ipcRenderer.invoke('ai:getUsageLimits'),
  refreshUsageLimits: (): Promise<{ success: boolean; isConfigured: boolean; usage: any; error?: string }> =>
    ipcRenderer.invoke('ai:refreshUsageLimits'),
  app: {
    getInfo: (): Promise<{ version: string; releaseDate?: string; copyright: string; supportsAutoUpdate?: boolean }> =>
      ipcRenderer.invoke('app:getInfo'),
    checkForUpdate: (): Promise<{ currentVersion: string; updateAvailable: boolean; latestVersion?: string; releaseUrl?: string; supportsAutoUpdate?: boolean; error?: string }> =>
      ipcRenderer.invoke('app:checkForUpdate'),
    downloadUpdate: (): Promise<{ success: boolean; error?: string }> =>
      ipcRenderer.invoke('app:downloadUpdate'),
    installUpdate: (): Promise<{ success: boolean; error?: string }> =>
      ipcRenderer.invoke('app:installUpdate'),
    onUpdateStatus: (
      callback: (
        status:
          | { state: 'checking' }
          | { state: 'downloading'; percent: number; bytesPerSecond: number; transferred: number; total: number }
          | { state: 'downloaded'; version?: string }
          | { state: 'error'; message: string }
      ) => void
    ): (() => void) => {
      const listener = (_event: Electron.IpcRendererEvent, payload: any) => callback(payload)
      ipcRenderer.on('app:updateStatus', listener)
      return () => ipcRenderer.removeListener('app:updateStatus', listener)
    },
    openReleasePage: (url: string): Promise<{ success: boolean }> => ipcRenderer.invoke('app:openReleasePage', url),
  },
  config: {
    /** Save the API key to userData/config.json in the main process */
    setApiKey: (key: string): Promise<{ success: boolean; error?: string }> =>
      ipcRenderer.invoke('config:setApiKey', key),
    /** Returns whether an API key is configured — never returns the key value */
    getApiKeyStatus: (): Promise<{ configured: boolean }> =>
      ipcRenderer.invoke('config:getApiKey'),
    getSettings: (): Promise<{ examDate?: string; preboardDate?: string | null; katexScale?: number; katexBold?: boolean; sidebarCollapsed?: boolean; windowControlsMode?: 'auto' | 'show' | 'hide'; windowControlsAutoHide?: boolean; windowControlsAutoReason?: string | null; autoCheckUpdates?: boolean }> =>
      ipcRenderer.invoke('config:getSettings'),
    updateSettings: (settings: { examDate?: string; preboardDate?: string | null; katexScale?: number; katexBold?: boolean; sidebarCollapsed?: boolean; windowControlsMode?: 'auto' | 'show' | 'hide'; autoCheckUpdates?: boolean }): Promise<{ success: boolean; error?: string }> =>
      ipcRenderer.invoke('config:updateSettings', settings),
    getImagesPath: (): Promise<{ imagesPath: string }> =>
      ipcRenderer.invoke('config:getImagesPath'),
    selectImagesPath: (): Promise<{ success: boolean; canceled?: boolean; imagesPath?: string; error?: string }> =>
      ipcRenderer.invoke('config:selectImagesPath'),
    setImagesPath: (imagesPath: string): Promise<{ success: boolean; imagesPath?: string; error?: string }> =>
      ipcRenderer.invoke('config:setImagesPath', imagesPath),
    /** Returns the active database file path (may differ from default after user change + restart) */
    getDBPath: (): Promise<{ dbPath: string }> =>
      ipcRenderer.invoke('config:getDBPath'),
    /** Opens a save-file dialog to choose a new database location. Requires restart. */
    selectDBPath: (): Promise<{ success: boolean; canceled?: boolean; dbPath?: string; error?: string }> =>
      ipcRenderer.invoke('config:selectDBPath'),
    /** Saves a manually typed database path. Requires restart. */
    setDBPath: (dbPath: string): Promise<{ success: boolean; dbPath?: string; error?: string }> =>
      ipcRenderer.invoke('config:setDBPath', dbPath),
  },
  shell: {
    openExternal: (url: string) => ipcRenderer.invoke('shell:openExternal', url),
  },
  tts: {
    synthesize: (text: string, modelPath?: string): Promise<{ success: boolean; audioData?: Uint8Array; error?: string }> =>
      ipcRenderer.invoke('tts:synthesize', text, modelPath),
    speak: (text: string, modelPath?: string, volume?: number): Promise<void> => ipcRenderer.invoke('tts:speak', text, modelPath, volume),
    setVolume: (volume: number): Promise<void> => ipcRenderer.invoke('tts:setVolume', volume),
    stop: (): Promise<void> => ipcRenderer.invoke('tts:stop'),
    isAvailable: (modelPath?: string): Promise<{ piperInstalled: boolean; modelConfigured: boolean; defaultModelPath?: string; availableModels?: string[] }> => ipcRenderer.invoke('tts:isAvailable', modelPath),
    selectVoiceModel: (): Promise<{ success: boolean; canceled?: boolean; filePath?: string; error?: string }> =>
      ipcRenderer.invoke('tts:selectVoiceModel'),
    onEnded: (callback: () => void) => {
      const listener = () => callback()
      ipcRenderer.on('tts:ended', listener)
      return () => { ipcRenderer.removeListener('tts:ended', listener) }
    },
  },
  windowControls: {
    minimize: () => ipcRenderer.send('window-minimize'),
    maximize: () => ipcRenderer.send('window-maximize'),
    close: () => ipcRenderer.send('window-close'),
    isMaximized: (): Promise<boolean> => ipcRenderer.invoke('window-is-maximized'),
    onMaximizedChanged: (callback: (isMaximized: boolean) => void) => {
      const listener = (_event: any, isMax: boolean) => callback(isMax)
      ipcRenderer.on('window:maximized', listener)
      return () => { ipcRenderer.removeListener('window:maximized', listener) }
    },
    onFullscreenChanged: (callback: (isFullscreen: boolean) => void) => {
      const listener = (_event: any, isFullscreen: boolean) => callback(isFullscreen)
      ipcRenderer.on('window:fullscreen', listener)
      return () => { ipcRenderer.removeListener('window:fullscreen', listener) }
    },
  },
  print: {
    open: (topicId: string, title: string): Promise<{ success: boolean; error?: string }> =>
      ipcRenderer.invoke('print:open', topicId, title),
    sendReady: () => ipcRenderer.send('print:ready'),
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
    ): Promise<{ success: boolean; canceled?: boolean; error?: string }> =>
      ipcRenderer.invoke('print:toPDF', suggestedName, themeVars, topicId, title, theme, layout, options),
  },
  zoom: {
    get: () => Math.round(webFrame.getZoomFactor() * 100),
    getZoomFactor: (): Promise<number> => ipcRenderer.invoke('zoom:getFactor'),
    onChanged: (callback: (percent: number) => void) => {
      const listener = (_event: unknown, percent: number) => callback(percent)
      ipcRenderer.on('zoom:changed', listener)
      return () => { ipcRenderer.removeListener('zoom:changed', listener) }
    },
    step: (direction: 1 | -1) => ipcRenderer.send('zoom:step', direction),
  },
})
