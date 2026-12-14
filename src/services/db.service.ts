import { Card, Progress, FlashcardSchedule } from '../types'
import { calculateSM2 } from '../lib/sm2'
import { z } from 'zod'
import { useDataVersionStore } from '../store/useDataVersionStore'

// ── IPC row schemas ───────────────────────────────────────────────────────────

export const CardRowSchema = z.object({
  id: z.string(),
  topic_id: z.string(),
  type: z.enum(['flashcard', 'mcq', 'formula', 'concept']),
  data: z.string(),
  difficulty: z.enum(['easy', 'medium', 'hard']).nullable().optional(),
  tags: z.string().nullable().optional(),
  tos_topic_id: z.string().nullable().optional(),
  is_custom: z.union([z.boolean(), z.number()]).optional(),
  created_at: z.union([z.number(), z.string()]).optional(),
})

export const CardWithProgressRowSchema = CardRowSchema.extend({
  ease_factor: z.number().optional(),
  interval: z.number().optional(),
  repetitions: z.number().optional(),
  next_review: z.string().nullable().optional(),
  last_reviewed: z.string().nullable().optional(),
  correct_count: z.number().optional(),
  total_count: z.number().optional(),
  last_result: z.string().nullable().optional(),
})

const CardPrioritizedRowSchema = CardWithProgressRowSchema

const AccuracyTrendRowSchema = z.object({
  day: z.string(),
  correct: z.coerce.number().default(0),
  total: z.coerce.number().default(0),
})

const ActivityHistoryRowSchema = z.object({
  day: z.string(),
  count: z.number(),
  time_spent: z.number().nullable().optional(),
})

export type AccuracyGranularity = 'day' | 'week' | 'month'
export type AccuracySubject = 'ALL' | 'MATH' | 'GEAS' | 'ELECS' | 'EST'

const toLocalDateString = (date: Date): string => {
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}


export function parseCardRow(row: z.infer<typeof CardWithProgressRowSchema>, topicId?: string): Card {
  let data: unknown = {}
  let tags: string[] = []

  try {
    data = JSON.parse(row.data)
  } catch {
    console.warn(`[db] Corrupt JSON in card.data for card id="${row.id}" — using empty object`)
  }

  try {
    tags = JSON.parse(row.tags || '[]')
  } catch {
    console.warn(`[db] Corrupt JSON in card.tags for card id="${row.id}" — using empty array`)
  }

  return {
    id: row.id,
    topicId: topicId ?? row.topic_id,
    type: row.type as Card['type'],
    data: data as Card['data'],
    difficulty: row.difficulty as Card['difficulty'],
    tags,
    tosTopicId: row.tos_topic_id ?? null,
    isCustom: Boolean(row.is_custom),
    createdAt: row.created_at != null ? String(row.created_at) : '',
    easeFactor: row.ease_factor ?? 2.5,
    repetitions: row.repetitions ?? 0,
    interval: row.interval ?? 1,
    nextReview: row.next_review ?? null,
    lastReviewed: row.last_reviewed ?? null,
    correct_count: row.correct_count ?? 0,
    total_count: row.total_count ?? 0,
    last_result: row.last_result ?? null,
  }
}

export const dbService = {
  getCards: async (topicId?: string): Promise<Card[]> => {
    const result = await window.electron.data.getCards(topicId)
    
    if (!result.success) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to get cards'}`)
    }

    return z.array(CardWithProgressRowSchema).parse(result.data || []).map(row => parseCardRow(row))
  },

  /** @deprecated SM-2 state is now preloaded via getCardsWithProgress.
   *  Only kept for any legacy callers. Do not use in new code. */
  getProgress: async (cardId: string): Promise<{ repetitions: number; interval: number; easeFactor: number } | null> => {
    const result = await window.electron.data.getProgress(cardId)
    if (!result.success) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to get progress'}`)
    }
    if (!result.data || result.data.length === 0) return null
    const row = result.data[0]
    return {
      repetitions: row.repetitions ?? 0,
      interval: row.interval ?? 1,
      easeFactor: row.ease_factor ?? 2.5,
    }
  },

  saveProgress: async (
    cardId: string,
    progressUpdates: Partial<Progress>,
    isCorrect: boolean,
    opts?: { mode?: 'learn' | 'test' | 'flashcard'; responseMs?: number | null; answeredAt?: number | null; quality?: number }
  ) => {
    const { easeFactor, interval, repetitions, nextReview, lastReviewed } = progressUpdates
    const correctIncrement = isCorrect ? 1 : 0
    const lastResult = isCorrect ? 'correct' : 'wrong'

    const result = await window.electron.data.saveProgress({
      cardId,
      easeFactor: easeFactor ?? 2.5,
      interval: interval ?? 1,
      repetitions: repetitions ?? 0,
      nextReview: nextReview || '',
      lastReviewed: lastReviewed || '',
      correctIncrement,
      lastResult,
      ...(opts?.quality != null ? { quality: opts.quality } : {}),
      ...(opts?.responseMs !== undefined ? { responseMs: opts.responseMs } : {}),
      ...(opts?.answeredAt !== undefined ? { answeredAt: opts.answeredAt } : {}),
      ...(opts?.mode != null ? { mode: opts.mode } : {}),
    })

    if (!result.success) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to update progress'}`)
    }

    // Also record activity for today (which also bumps the version)
    await dbService.recordActivity(isCorrect)
  },

  recordActivity: async (isCorrect?: boolean) => {
    const now = new Date()
    const pad = (n: number) => String(n).padStart(2, '0')
    const today = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`
    const correctInc = isCorrect ? 1 : 0
    const totalInc = isCorrect !== undefined ? 1 : 0
    
    const result = await window.electron.data.recordActivity({ today, correctInc, totalInc })
    if (!result.success) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to record activity'}`)
    }
    useDataVersionStore.getState().bump()
  },

  getActivityHistory: async (): Promise<Record<string, { count: number, timeSpent: number }>> => {
    const res = await window.electron.data.getActivityHistory()
    if (!res.success) {
      throw new Error(`Database Operation Failed: ${res.error || 'Failed to get study activity history'}`)
    }
    const history: Record<string, { count: number, timeSpent: number }> = {}
    if (res.data) {
      z.array(ActivityHistoryRowSchema).parse(res.data).forEach((row) => {
        history[row.day] = { 
          count: row.count, 
          timeSpent: row.time_spent || 0 
        }
      })
    }
    return history
  },

  getAccuracyTrend: async (
    subject: AccuracySubject,
    granularity: AccuracyGranularity
  ): Promise<{ date: string; acc: number | null }[]> => {

    const SUBJECT_FULL: Record<string, string> = {
      MATH:  'Mathematics',
      GEAS:  'General Engineering & Applied Sciences',
      ELECS: 'Electronics Engineering',
      EST:   'Electronics Systems & Technologies',
    }



    const lookback: Record<AccuracyGranularity, number> = {
      day:   13,
      week:  55,
      month: 179,
    }

    const getMonday = (dateStr: string): string => {
      const d = new Date(dateStr + 'T00:00:00')
      const mon = new Date(d)
      mon.setDate(d.getDate() - ((d.getDay() + 6) % 7))
      return toLocalDateString(mon)
    }

    const bucketKey = (day: string): string => {
      if (granularity === 'day')  return day
      if (granularity === 'week') return getMonday(day)
      return day.slice(0, 7)
    }

    const bucketLabel = (day: string): string => {
      const d = new Date(day + 'T00:00:00')
      if (granularity === 'day') {
        return d.toLocaleDateString('en-US', { month: 'short', day: '2-digit' })
      }
      if (granularity === 'week') {
        const mon = new Date(getMonday(day) + 'T00:00:00')
        return mon.toLocaleDateString('en-US', { month: 'short', day: '2-digit' })
      }
      return d.toLocaleDateString('en-US', { month: 'short', year: '2-digit' })
    }

    const lookbackDays = lookback[granularity]

    type RawRow = { day: string; correct: number; total: number }
    let rawRows: RawRow[] = []

    if (subject === 'ALL') {
      const res = await window.electron.data.getAccuracyTrendAll(lookbackDays)
      if (!res.success) {
        throw new Error(`Database Operation Failed: ${res.error || 'Failed to get accuracy trend'}`)
      }
      if (res.data) {
        rawRows = z.array(AccuracyTrendRowSchema).parse(res.data).map((r) => ({
          day:     String(r.day),
          correct: Number(r.correct) || 0,
          total:   Number(r.total)   || 0,
        }))
      }
    } else {
      const fullSubject = SUBJECT_FULL[subject] ?? subject
      const res = await window.electron.data.getAccuracyTrendSubject(fullSubject, lookbackDays)
      if (!res.success) {
        throw new Error(`Database Operation Failed: ${res.error || 'Failed to get subject accuracy trend'}`)
      }
      if (res.data) {
        rawRows = z.array(AccuracyTrendRowSchema).parse(
          res.data.filter((r: any) => r && r.day != null)
        ).map((r) => ({
          day:     String(r.day),
          correct: Number(r.correct) || 0,
          total:   Number(r.total)   || 0,
        }))
      }
    }

    const bucketMap = new Map<string, { label: string; correct: number; total: number }>()

    for (const row of rawRows) {
      const key   = bucketKey(row.day)
      const label = bucketLabel(row.day)
      if (!bucketMap.has(key)) {
        bucketMap.set(key, { label, correct: 0, total: 0 })
      }
      const b = bucketMap.get(key)!
      b.correct += row.correct
      b.total   += row.total
    }

    return Array.from(bucketMap.entries())
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([, b]) => ({
        date: b.label,
        acc:  b.total > 0 ? Math.round((b.correct / b.total) * 100) : null,
      }))
  },

  updateTimeSpent: async (minutes: number) => {
    const now = new Date()
    const pad = (n: number) => String(n).padStart(2, '0')
    const today = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`
    const result = await window.electron.data.updateTimeSpent(today, minutes)
    if (!result.success) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to update time spent'}`)
    }
    useDataVersionStore.getState().bump()
  },

  getDashboardStats: async () => {
    const result = await window.electron.data.getDashboardStats()
    if (!result.success || !result.data) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to get dashboard stats'}`)
    }
    
    const { totalStudied, dueToday, accuracy: accuracyVal, dates } = result.data
    const accuracy = accuracyVal != null ? Math.round(accuracyVal * 100) : 0

    let streak = 0
    if (dates.length > 0) {
      const today = toLocalDateString(new Date())
      const yesterdayDate = new Date()
      yesterdayDate.setDate(yesterdayDate.getDate() - 1)
      const yesterday = toLocalDateString(yesterdayDate)

      if (dates[0] !== today && dates[0] !== yesterday) {
        streak = 0
      } else {
        streak = 1
        for (let i = 0; i < dates.length - 1; i++) {
          const d1 = new Date(dates[i])
          const d2 = new Date(dates[i + 1])
          const diff = (d1.getTime() - d2.getTime()) / 86400000
          if (diff === 1) {
            streak++
          } else {
            break
          }
        }
      }
    }

    return { totalStudied, dueToday, accuracy, streak }
  },

  getSubjectBreakdown: async () => {
    const result = await window.electron.data.getSubjectBreakdown()
    if (!result.success) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to get subject breakdown'}`)
    }
    return result.data || []
  },

  getSubjectProgress: async () => {
    const result = await window.electron.data.getSubjectProgress()
    if (!result.success) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to get subject progress'}`)
    }
    return result.data || []
  },

  getGlobalStats: async () => {
    const result = await window.electron.data.getGlobalStats()
    if (!result.success || !result.data) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to get global stats'}`)
    }
    return result.data
  },

  clearAllData: async (): Promise<void> => {
    const r = await window.electron.data.clearAllData()
    if (!r.success) throw new Error(`Database Operation Failed: ${r.error || 'Failed to clear all data'}`)
    useDataVersionStore.getState().bump()
  },

  resetProgress: async (): Promise<void> => {
    const r = await window.electron.data.resetProgress()
    if (!r.success) throw new Error(`Database Operation Failed: ${r.error || 'Failed to reset progress'}`)
    useDataVersionStore.getState().bump()
  },

  exportDecks: async (opts?: { topicIds?: string[]; types?: string[] }): Promise<string> => {
    const r = await window.electron.data.exportDecks(opts)
    if (!r.success || !r.data) throw new Error(`Database Operation Failed: ${r.error || 'Failed to export decks'}`)
    return r.data
  },

  exportSelectedDecks: async (topicIds: string[]): Promise<string> => {
    const r = await window.electron.data.exportSelectedDecks(topicIds)
    if (!r.success || !r.data) throw new Error(r.error || 'Failed to export selected decks')
    return r.data
  },

  importDecks: async (
    jsonData: string,
    opts?: { topicIds?: string[]; resolutions?: Record<string, 'overwrite' | 'copy'> }
  ): Promise<{ success: boolean; message: string }> => {
    try {
      const parsed = JSON.parse(jsonData)
      const r = await window.electron.data.importDecks(parsed, opts)
      if (!r.success) throw new Error(`Database Operation Failed: ${r.error || 'Failed to import decks'}`)
      useDataVersionStore.getState().bump()
      return { success: true, message: r.data || 'Decks imported successfully' }
    } catch (e: unknown) {
      const message = e instanceof Error ? e.message : 'Failed to parse backup file'
      return { success: false, message }
    }
  },

  getAllCardsByTopic: async (topicId: string): Promise<Card[]> => {
    const result = await window.electron.data.getAllCardsByTopic(topicId)

    if (!result.success) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to get cards'}`)
    }

    return z.array(CardRowSchema).parse(result.data || []).map(row => parseCardRow(row, topicId))
  },

  getCardsPrioritized: async (topicId: string): Promise<Card[]> => {
    const result = await window.electron.data.getCardsPrioritized(topicId)
    if (!result.success) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to get prioritized cards'}`)
    }
    return z.array(CardPrioritizedRowSchema).parse(result.data || []).map(row => parseCardRow(row, topicId))
  },

  getDueCards: async (topicId: string): Promise<Card[]> => {
    const result = await window.electron.data.getDueCards(topicId)
    if (!result.success) throw new Error(result.error ?? 'Failed to get due cards')
    return z.array(CardPrioritizedRowSchema).parse(result.data ?? []).map(row => parseCardRow(row, topicId))
  },

  getDueCardCount: async (topicId: string): Promise<number> => {
    const result = await window.electron.data.getDueCardCount(topicId)
    if (!result.success) throw new Error(result.error ?? 'Failed to get due card count')
    return result.data as number
  },

  getFlashcardSchedule: async (): Promise<FlashcardSchedule> => {
    const result = await window.electron.data.getFlashcardSchedule()
    if (!result.success) throw new Error(result.error ?? 'Failed to get flashcard schedule')
    return result.data
  },

  getCardsWithProgress: async (topicId: string): Promise<Card[]> => {
    const result = await window.electron.data.getCardsWithProgress(topicId)
    if (!result.success) throw new Error(result.error ?? 'Failed to get cards with progress')
    return z.array(CardWithProgressRowSchema).parse(result.data ?? []).map(row => parseCardRow(row, topicId))
  },

  /**
   * High-performance batch MCQ progress write.
   * Atomically records all cards and updates daily activity in one transaction,
   * bumping the data version store once at the end.
   */
  recordCardResultsBatch: async (
    results: Array<{
      cardId: string
      isCorrect: boolean
      mode?: 'learn' | 'test'
      responseMs?: number | null
      answeredAt?: number | null
    }>
  ): Promise<void> => {
    if (results.length === 0) return
    const lastReviewed = new Date().toISOString()
    const payload = {
      results: results.map(r => ({
        cardId: r.cardId,
        isCorrect: r.isCorrect,
        lastReviewed,
        ...(r.mode != null ? { mode: r.mode } : {}),
        ...(r.responseMs !== undefined ? { responseMs: r.responseMs } : {}),
        ...(r.answeredAt !== undefined ? { answeredAt: r.answeredAt } : {}),
      }))
    }
    if (window.electron?.data?.recordCardResultsBatch) {
      const result = await window.electron.data.recordCardResultsBatch(payload)
      if (!result.success) {
        throw new Error(`Database Operation Failed: ${result.error || 'Failed to record card results batch'}`)
      }
    } else {
      // Fallback for environments/mocks without batch support
      for (const item of results) {
        await window.electron.data.recordCardResult({
          cardId: item.cardId,
          isCorrect: item.isCorrect,
          lastReviewed,
          mode: item.mode,
          responseMs: item.responseMs,
          answeredAt: item.answeredAt,
        })
      }
    }
    useDataVersionStore.getState().bump()
  },

  /**
   * Record a single MCQ answer without touching SM-2 scheduling fields.
   * Only call this for native DB MCQ cards (card.type === 'mcq' && !card.isGenerated).
   * Also records activity for dashboard streak tracking.
   */
  recordCardResult: async (
    cardId: string,
    isCorrect: boolean,
    opts?: { mode?: 'learn' | 'test'; responseMs?: number | null; answeredAt?: number | null }
  ): Promise<void> => {
    const lastReviewed = new Date().toISOString()
    const result = await window.electron.data.recordCardResult({
      cardId,
      isCorrect,
      lastReviewed,
      ...(opts?.mode != null ? { mode: opts.mode } : {}),
      ...(opts?.responseMs !== undefined ? { responseMs: opts.responseMs } : {}),
      ...(opts?.answeredAt !== undefined ? { answeredAt: opts.answeredAt } : {}),
    })
    if (!result.success) {
      throw new Error(`Database Operation Failed: ${result.error || 'Failed to record card result'}`)
    }
    // Count MCQ answers toward daily activity / streak, consistent with flashcard sessions.
    // recordActivity also bumps the data version store.
    await dbService.recordActivity(isCorrect)
  },

  saveExamSession: async (session: {
    id?: string
    topicId?: string | null
    mode: 'learn' | 'test' | 'exam' | string
    startedAt?: string | number
    finishedAt?: string | number
    score: number
    total: number
    answers?: string
  }): Promise<{ id: string }> => {
    const result = await window.electron.data.saveExamSession(session)
    if (!result.success) throw new Error(result.error ?? 'Failed to save exam session')
    useDataVersionStore.getState().bump()
    return result.data ?? { id: '' }
  },

  getExamSessions: async (limit: number = 100): Promise<ExamSessionRecord[]> => {
    const result = await window.electron.data.getExamSessions(limit)
    if (!result.success) throw new Error(result.error ?? 'Failed to get exam sessions')
    return (result.data || []).map((row: any) => {
      let parsedMetadata: Record<string, any> = {}
      if (row.answers) {
        try {
          parsedMetadata = typeof row.answers === 'string' ? JSON.parse(row.answers) : row.answers
        } catch {
          parsedMetadata = {}
        }
      }
      return {
        id: row.id,
        topicId: row.topic_id,
        topicName: row.topic_name || parsedMetadata.deckTitle || null,
        topicSubject: row.topic_subject || parsedMetadata.subject || null,
        topicDescription: row.topic_description || parsedMetadata.deckDescription || parsedMetadata.description || null,
        mode: row.mode,
        startedAt: String(row.started_at || ''),
        finishedAt: String(row.finished_at || ''),
        score: Number(row.score ?? 0),
        total: Number(row.total ?? 0),
        answers: row.answers,
        metadata: parsedMetadata,
      }
    })
  },

  deleteExamSession: async (id: string): Promise<void> => {
    const result = await window.electron.data.deleteExamSession(id)
    if (!result.success) throw new Error(result.error ?? 'Failed to delete exam session')
    useDataVersionStore.getState().bump()
  },

  clearExamSessions: async (): Promise<void> => {
    const result = await window.electron.data.clearExamSessions()
    if (!result.success) throw new Error(result.error ?? 'Failed to clear exam sessions')
    useDataVersionStore.getState().bump()
  },

  getContentCoverage: async () => {
    const result = await window.electron.data.getContentCoverage()
    if (!result.success) throw new Error(result.error ?? 'Failed to get content coverage')
    return result.data
  },

  getQuestionLengthDistribution: async () => {
    const result = await window.electron.data.getQuestionLengthDistribution()
    if (!result.success) throw new Error(result.error ?? 'Failed to get question length distribution')
    return result.data
  },

  getAnswerPositionCounts: async () => {
    const result = await window.electron.data.getAnswerPositionCounts()
    if (!result.success) throw new Error(result.error ?? 'Failed to get answer position counts')
    return result.data
  },

  getAnswerPositionBySubject: async () => {
    const result = await window.electron.data.getAnswerPositionBySubject()
    if (!result.success) throw new Error(result.error ?? 'Failed to get answer position by subject')
    return result.data
  },

  getResponseTimeDistribution: async () => {
    const result = await window.electron.data.getResponseTimeDistribution()
    if (!result.success) throw new Error(result.error ?? 'Failed to get response time distribution')
    return result.data
  },

  getTosCoverageMatrix: async () => {
    const result = await window.electron.data.getTosCoverageMatrix()
    if (!result.success) throw new Error(result.error ?? 'Failed to get ToS coverage matrix')
    return result.data
  },

  getCardsByTosTopic: async (payload?: {
    tosTopicId?: string | null
    subject?: string
    isUnclassified?: boolean
    search?: string
    limit?: number
    offset?: number
  }) => {
    const result = await window.electron.data.getCardsByTosTopic(payload)
    if (!result.success) throw new Error(result.error ?? 'Failed to get cards by ToS topic')
    return result.data
  },

  updateFolderOrder: async (
    folderOrders: Array<{ folderName: string; orderIndex: number }>
  ): Promise<{ success: boolean; error?: string }> => {
    return window.electron.decks.updateFolderOrder(folderOrders)
  },

  decks: {
    getFormulaMastery: async () => {
      return window.electron.decks.getFormulaMastery()
    },
    toggleFavorite: async (topicId: string) => {
      return window.electron.decks.toggleFavorite(topicId)
    },
    setFavorite: async (topicId: string, isFavorite: boolean) => {
      return window.electron.decks.setFavorite(topicId, isFavorite)
    },
    batchUpdateCardTosTopic: async (updates: Array<{ id: string; tos_topic_id: string | null }>) => {
      return window.electron.decks.batchUpdateCardTosTopic(updates)
    },
    getUntaggedCards: async () => {
      return window.electron.decks.getUntaggedCards()
    },
    classifyDatabaseTos: async (payload?: { deckId?: string; cardType?: string }) => {
      return window.electron.decks.classifyDatabaseTos(payload)
    },
    classifyCardsBatch: async (cards: Array<{ id: string; subject?: string; deckName?: string; deckDescription?: string; defaultTosTopicId?: string | null; text?: string; data?: string; type?: string }>) => {
      return window.electron.decks.classifyCardsBatch(cards)
    },
  },
}

export interface ExamSessionRecord {
  id: string
  topicId: string | null
  topicName?: string | null
  topicSubject?: string | null
  topicDescription?: string | null
  mode: 'learn' | 'test' | 'exam' | string
  startedAt: string
  finishedAt: string
  score: number
  total: number
  answers?: string | null
  metadata?: {
    deckTitle?: string
    deckDescription?: string
    subject?: string
    correctFirstTry?: number
    wrongFirstTry?: number
    bookmarkedCount?: number
    timeSpentSeconds?: number
    [key: string]: any
  }
}


