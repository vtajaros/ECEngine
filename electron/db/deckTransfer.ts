import Database from 'better-sqlite3'
import crypto from 'crypto'

export type CardType = 'flashcard' | 'mcq' | 'formula' | 'concept'
export const EXPORTABLE_TYPES: CardType[] = ['flashcard', 'mcq', 'formula', 'concept']

export interface TopicRow {
  id: string
  name: string
  subject: string
  [k: string]: unknown
}
export interface CardRow {
  id: string
  topic_id: string
  type: string
  data: string
  difficulty?: string | null
  tags?: string | null
  is_custom?: number | boolean | null
  created_at?: number
  order_index?: number | null
  [k: string]: unknown
}

export interface DeckPayload {
  version: number
  topics: TopicRow[]
  cards: CardRow[]
}

/**
 * Builds a deck-only export payload (topics + cards). Never includes
 * progress / attempt / activity data.
 * @param topicIds  restrict to these decks (omit = all decks)
 * @param types     restrict to these card types (omit = all types)
 */
export function buildDeckExport(
  db: Database.Database,
  opts: { topicIds?: string[]; types?: string[] } = {}
): DeckPayload {
  const { topicIds, types } = opts
  let topics = db.prepare('SELECT * FROM topics').all() as TopicRow[]
  if (topicIds) {
    const set = new Set(topicIds)
    topics = topics.filter((t) => set.has(t.id))
  }
  const topicSet = new Set(topics.map((t) => t.id))
  const typeSet = types ? new Set(types) : null
  const cards = (db.prepare('SELECT * FROM cards').all() as CardRow[]).filter(
    (c) => topicSet.has(c.topic_id) && (!typeSet || typeSet.has(c.type))
  )
  // When filtering by type, drop decks left with no cards.
  if (typeSet) {
    const withCards = new Set(cards.map((c) => c.topic_id))
    topics = topics.filter((t) => withCards.has(t.id))
  }
  return { version: 2, topics, cards }
}

export type ImportStatus = 'new' | 'identical' | 'conflict'

export interface DeckAnalysis {
  id: string
  name: string
  subject: string
  total: number
  counts: Record<string, number>
  status: ImportStatus
  existingTopicId?: string
}

const sig = (c: { type: string; data: string }) => `${c.type}\u0000${c.data}`

function findExisting(db: Database.Database, t: { id: string; name: string }): { id: string } | undefined {
  const byId = db.prepare('SELECT id FROM topics WHERE id = ?').get(t.id) as { id: string } | undefined
  if (byId) return byId
  return db
    .prepare('SELECT id FROM topics WHERE lower(trim(name)) = lower(trim(?)) LIMIT 1')
    .get(t.name) as { id: string } | undefined
}

export function analyzeImport(
  db: Database.Database,
  payload: { topics: TopicRow[]; cards: CardRow[] }
): DeckAnalysis[] {
  return payload.topics.map((t) => {
    const cards = payload.cards.filter((c) => c.topic_id === t.id)
    const counts: Record<string, number> = {}
    for (const c of cards) counts[c.type] = (counts[c.type] ?? 0) + 1
    const existing = findExisting(db, t)
    let status: ImportStatus = 'new'
    if (existing) {
      const local = db.prepare('SELECT type, data FROM cards WHERE topic_id = ?').all(existing.id) as {
        type: string
        data: string
      }[]
      const a = new Set(cards.map(sig))
      const b = new Set(local.map(sig))
      const same = a.size === b.size && [...a].every((s) => b.has(s))
      status = same ? 'identical' : 'conflict'
    }
    return {
      id: t.id,
      name: t.name,
      subject: t.subject,
      total: cards.length,
      counts,
      status,
      existingTopicId: existing?.id,
    }
  })
}

export type Resolution = 'overwrite' | 'copy'

export interface ImportSummary {
  imported: number
  overwritten: number
  copied: number
  skipped: number
}

function uniqueName(db: Database.Database, base: string): string {
  for (let n = 2; ; n++) {
    const candidate = `${base} (${n})`
    const hit = db.prepare('SELECT 1 FROM topics WHERE lower(trim(name)) = lower(trim(?))').get(candidate)
    if (!hit) return candidate
  }
}

/**
 * Imports decks (never progress). Identical existing decks are skipped; conflicting
 * decks follow `resolutions[topicId]` (default 'overwrite' when unspecified).
 * `insertTopic` lets the caller resolve folders. The caller owns the transaction.
 */
export function applyImport(
  db: Database.Database,
  payload: { topics: TopicRow[]; cards: CardRow[] },
  opts: {
    topicIds?: string[]
    resolutions?: Record<string, Resolution>
    insertTopic: (t: TopicRow, newId: string, newName: string) => void
  }
): ImportSummary {
  const summary: ImportSummary = { imported: 0, overwritten: 0, copied: 0, skipped: 0 }
  const selected = opts.topicIds ? new Set(opts.topicIds) : null
  const analysis = new Map(analyzeImport(db, payload).map((a) => [a.id, a]))

  const upsertCard = db.prepare(
    `INSERT INTO cards (id, topic_id, type, data, difficulty, tags, is_custom, created_at, order_index)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
     ON CONFLICT(id) DO UPDATE SET topic_id=excluded.topic_id, type=excluded.type, data=excluded.data,
       difficulty=excluded.difficulty, tags=excluded.tags, is_custom=excluded.is_custom,
       order_index=excluded.order_index`
  )
  const writeCard = (c: CardRow, id: string, topicId: string) =>
    upsertCard.run(
      id,
      topicId,
      c.type,
      c.data,
      c.difficulty ?? 'medium',
      c.tags ?? '[]',
      c.is_custom ? 1 : 0,
      c.created_at ?? Date.now() / 1000,
      c.order_index ?? null
    )

  for (const t of payload.topics) {
    if (selected && !selected.has(t.id)) continue
    const a = analysis.get(t.id)!
    const cards = payload.cards.filter((c) => c.topic_id === t.id)

    if (a.status === 'identical') {
      summary.skipped++
      continue
    }
    if (a.status === 'conflict' && (opts.resolutions?.[t.id] ?? 'overwrite') === 'copy') {
      const newId = crypto.randomUUID()
      opts.insertTopic(t, newId, uniqueName(db, t.name))
      for (const c of cards) writeCard(c, crypto.randomUUID(), newId)
      summary.copied++
      continue
    }
    if (a.status === 'conflict') {
      const targetId = a.existingTopicId!
      opts.insertTopic({ ...t, id: targetId }, targetId, t.name)
      for (const c of cards) writeCard(c, c.id, targetId)
      summary.overwritten++
      continue
    }
    opts.insertTopic(t, t.id, t.name)
    for (const c of cards) writeCard(c, c.id, t.id)
    summary.imported++
  }
  return summary
}
