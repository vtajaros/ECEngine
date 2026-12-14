import { describe, it, expect, beforeEach } from 'vitest'
import Database from 'better-sqlite3'
import { buildDeckExport, analyzeImport, applyImport } from './deckTransfer'

let db: Database.Database
const insertTopic = (t: any, id: string, name: string) =>
  db.prepare('INSERT OR REPLACE INTO topics (id,name,subject) VALUES (?,?,?)').run(id, name, t.subject)

beforeEach(() => {
  db = new Database(':memory:')
  db.exec(`
    CREATE TABLE topics (id TEXT PRIMARY KEY, name TEXT, subject TEXT);
    CREATE TABLE cards (id TEXT PRIMARY KEY, topic_id TEXT, type TEXT, data TEXT, difficulty TEXT, tags TEXT, is_custom INTEGER, created_at REAL, order_index INTEGER);
    CREATE TABLE progress (card_id TEXT PRIMARY KEY, correct_count INTEGER);
  `)
  db.prepare("INSERT INTO topics VALUES ('t1','Deck A','MATH'),('t2','Deck B','ELECS')").run()
  db.prepare("INSERT INTO cards (id,topic_id,type,data) VALUES ('c1','t1','flashcard','f1'),('c2','t1','formula','x1'),('c3','t2','mcq','m1')").run()
  db.prepare("INSERT INTO progress VALUES ('c1', 5)").run()
})

describe('buildDeckExport', () => {
  it('never includes progress', () => {
    expect(Object.keys(buildDeckExport(db))).not.toContain('progress')
  })
  it('filters by deck and card type, dropping empty decks', () => {
    const p = buildDeckExport(db, { types: ['formula'] })
    expect(p.topics.map((t) => t.id)).toEqual(['t1'])
    expect(p.cards.map((c) => c.id)).toEqual(['c2'])
    expect(buildDeckExport(db, { topicIds: ['t2'] }).cards).toHaveLength(1)
  })
})

describe('import', () => {
  const file = (cards: any[], name = 'Deck A') => ({
    topics: [{ id: 'x1', name, subject: 'MATH' }],
    cards: cards.map((c, i) => ({ id: `n${i}`, topic_id: 'x1', ...c })),
  })

  it('flags identical decks by name and skips them', () => {
    const f = file([{ type: 'flashcard', data: 'f1' }, { type: 'formula', data: 'x1' }], 'deck a')
    expect(analyzeImport(db, f)[0].status).toBe('identical')
    const s = applyImport(db, f, { insertTopic })
    expect(s.skipped).toBe(1)
  })
  it('detects conflicts and can copy with a generic name', () => {
    const f = file([{ type: 'flashcard', data: 'different' }])
    expect(analyzeImport(db, f)[0].status).toBe('conflict')
    const s = applyImport(db, f, { insertTopic, resolutions: { x1: 'copy' } })
    expect(s.copied).toBe(1)
    expect(db.prepare("SELECT name FROM topics WHERE name='Deck A (2)'").get()).toBeTruthy()
    expect(db.prepare("SELECT count(*) n FROM cards WHERE data='different'").get()).toEqual({ n: 1 })
  })
  it('overwrite keeps local progress of retained cards and never imports progress', () => {
    const f: any = file([{ type: 'flashcard', data: 'changed' }])
    f.cards[0].id = 'c1'
    f.progress = [{ card_id: 'c1', correct_count: 99 }]
    const s = applyImport(db, f, { insertTopic, resolutions: { x1: 'overwrite' } })
    expect(s.overwritten).toBe(1)
    expect(db.prepare("SELECT data FROM cards WHERE id='c1'").get()).toEqual({ data: 'changed' })
    expect(db.prepare("SELECT correct_count FROM progress WHERE card_id='c1'").get()).toEqual({ correct_count: 5 })
  })
  it('imports only selected new decks', () => {
    const f = {
      topics: [{ id: 'a', name: 'New1', subject: 'GEAS' }, { id: 'b', name: 'New2', subject: 'GEAS' }],
      cards: [{ id: 'k1', topic_id: 'a', type: 'mcq', data: 'q' }, { id: 'k2', topic_id: 'b', type: 'mcq', data: 'q2' }],
    }
    const s = applyImport(db, f, { insertTopic, topicIds: ['b'] })
    expect(s.imported).toBe(1)
    expect(db.prepare("SELECT id FROM topics WHERE id='a'").get()).toBeUndefined()
  })
})
