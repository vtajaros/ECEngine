import { ipcMain, dialog, BrowserWindow, app } from 'electron'
import { queryAll, execute, getDB, getActiveDatabasePath } from '../db/database'
import { resolveOrCreateFolderId } from '../db/folderHelpers'
import { upsertImportedTopic } from '../db/importHelpers'
import { buildDeckExport, analyzeImport, applyImport, ImportSummary } from '../db/deckTransfer'
import { clearGauntletData } from '../db/gauntlet'
import { serializeMcqCard } from './mcq.serializer'
import * as fs from 'fs'
import * as fsp from 'fs/promises'
import * as path from 'path'
import { z } from 'zod'
import crypto from 'crypto'
import archiver from 'archiver'
import { resolveImagesPath } from './config.ipc'

const TopicSchema = z.object({
  id: z.string(),
  name: z.string(),
  subject: z.string(),
  created_at: z.number().optional(),
  description: z.string().optional(),
  folder_name: z.string().optional(),
  tags: z.string().optional().nullable(),
  folder_id: z.string().optional().nullable(),
  parent_id: z.string().optional().nullable(),
  order_index: z.number().optional().nullable(),
  is_favorite: z.union([z.boolean(), z.number()]).optional().nullable(),
})

const CardSchema = z.object({
  id: z.string(),
  topic_id: z.string(),
  type: z.enum(['flashcard', 'mcq', 'formula', 'concept']),
  data: z.string(),
  // difficulty accepts z.string() in addition to the enum to tolerate backups
  // from schema versions with different/future difficulty values. This means
  // invalid difficulty strings will pass validation here — any downstream
  // code reading `difficulty` must not assume it's one of the three enum values.
  difficulty: z.union([z.enum(['easy', 'medium', 'hard']), z.string()]).optional().nullable(),
  tags: z.string().optional().nullable(),
  is_custom: z.union([z.boolean(), z.number()]).optional().nullable(),
  created_at: z.number().optional(),
  order_index: z.number().optional().nullable(),
})

const ImportPayloadSchema = z.object({
  topics: z.array(TopicSchema),
  cards: z.array(CardSchema),
  // `progress` (if present in older backups) is deliberately not parsed — decks only.
})



export function registerExportHandlers(): void {
  ipcMain.handle('decks:exportToText', async (_, topicId: string | number, topicName: string) => {
    try {
      // ── 1. Sanitize input ─────────────────────────────────────────────────
      // topic_id is a UUID string in the DB schema. parseInt() would silently
      // produce NaN for UUID strings and return 0 rows, so we coerce to string.
      const cleanTopicId = String(topicId ?? '').trim()
      if (!cleanTopicId) {
        return { success: false, error: 'Invalid deck ID provided.' }
      }

      // ── 2. Fetch rows with null-safe fallback ─────────────────────────────
      const rawRows = queryAll(
        'SELECT type, data FROM cards WHERE topic_id = ? ORDER BY rowid ASC',
        [cleanTopicId]
      )
      const rows: any[] = Array.isArray(rawRows) ? rawRows : []

      if (rows.length === 0) {
        return { success: false, error: 'No cards found for this deck. The deck may be empty or the ID is incorrect.' }
      }

      const mcqCards = rows.filter((r: any) => r.type === 'mcq')
      if (mcqCards.length === 0) {
        return { success: false, error: 'No MCQ questions found in this deck to export.' }
      }

      // ── 3. Serialization loop with per-card isolation ─────────────────────
      const blocks: string[] = []

      for (const card of mcqCards) {
        try {
          const serialized = serializeMcqCard(card.data)
          if (serialized !== null) {
            blocks.push(serialized)
          }
        } catch (cardErr) {
          console.warn('[exportToText] Skipping card due to unexpected error:', cardErr)
        }
      }

      if (blocks.length === 0) {
        return { success: false, error: 'No valid MCQ cards could be serialized. Cards may be missing question or choice data.' }
      }

      const payload = blocks.join('\n\n')

      // ── 5. Native save dialog ─────────────────────────────────────────────
      // Strip characters that are illegal in Windows/macOS filenames
      const safeName = String(topicName ?? 'Deck').replace(/[\\/:*?"<>|]/g, '_')
      const win = BrowserWindow.getFocusedWindow()
      const dialogOptions = {
        title: 'Export Deck to Text',
        defaultPath: `${safeName}_TOS_Export.txt`,
        filters: [
          { name: 'Text Files', extensions: ['txt'] },
          { name: 'All Files', extensions: ['*'] }
        ]
      }
      const result = win
        ? await dialog.showSaveDialog(win, dialogOptions)
        : await dialog.showSaveDialog(dialogOptions)

      if (result.canceled || !result.filePath) {
        return { success: false, error: 'Export canceled' }
      }

      await fsp.writeFile(result.filePath, payload, 'utf-8')
      return { success: true }
    } catch (error) {
      console.error('[Decks exportToText Error]', error)
      return { success: false, error: (error as Error).message }
    }
  })

  // Deck-only export: topics + cards. Study progress/usage data is never exported.
  ipcMain.handle('data:exportDecks', async (_, opts?: { topicIds?: string[]; types?: string[] }) => {
    try {
      const payload = buildDeckExport(getDB(), {
        topicIds: Array.isArray(opts?.topicIds) ? opts!.topicIds : undefined,
        types: Array.isArray(opts?.types) ? opts!.types : undefined,
      })
      if (payload.topics.length === 0) return { success: false, error: 'Nothing to export for this selection.' }
      return { success: true, data: JSON.stringify(payload, null, 2) }
    } catch (error) {
      return { success: false, error: (error as Error).message }
    }
  })

  ipcMain.handle('data:exportSelectedDecks', async (_, topicIds: string[]) => {
    try {
      if (!Array.isArray(topicIds) || topicIds.length === 0) {
        return { success: false, error: 'No decks selected' }
      }
      const payload = buildDeckExport(getDB(), { topicIds })
      return { success: true, data: JSON.stringify(payload, null, 2) }
    } catch (error) {
      return { success: false, error: (error as Error).message }
    }
  })

  // Decks with per-type card counts for the export picker.
  ipcMain.handle('data:getDeckCatalog', async () => {
    try {
      const rows = queryAll(`
        SELECT t.id, t.name, t.subject,
          SUM(CASE WHEN c.type='flashcard' THEN 1 ELSE 0 END) AS flashcard,
          SUM(CASE WHEN c.type='mcq' THEN 1 ELSE 0 END) AS mcq,
          SUM(CASE WHEN c.type='formula' THEN 1 ELSE 0 END) AS formula,
          SUM(CASE WHEN c.type='concept' THEN 1 ELSE 0 END) AS concept
        FROM topics t LEFT JOIN cards c ON c.topic_id = t.id
        GROUP BY t.id ORDER BY t.name`)
      return { success: true, data: rows }
    } catch (error) {
      return { success: false, error: (error as Error).message }
    }
  })

  const parseImportPayload = (parsed: unknown) => {
    const result = ImportPayloadSchema.safeParse(parsed)
    if (!result.success) {
      const message = result.error.issues.map(i => `${i.path.join('.')}: ${i.message}`).join('; ')
      return { error: `Invalid backup format — ${message}` } as const
    }
    return { data: result.data } as const
  }

  // Lists the decks found in a file and how each compares to the local library.
  ipcMain.handle('data:analyzeImport', async (_, parsed: unknown) => {
    try {
      const r = parseImportPayload(parsed)
      if ('error' in r) return { success: false, error: r.error }
      return { success: true, data: analyzeImport(getDB(), r.data as any) }
    } catch (error) {
      return { success: false, error: (error as Error).message }
    }
  })

  // Imports decks only. Any `progress` in the file is intentionally ignored.
  ipcMain.handle('data:importDecks', async (_, parsed: unknown, opts?: { topicIds?: string[]; resolutions?: Record<string, 'overwrite' | 'copy'> }) => {
    try {
      const r = parseImportPayload(parsed)
      if ('error' in r) return { success: false, error: r.error }
      const db = getDB()
      let summary!: ImportSummary
      db.transaction(() => {
        summary = applyImport(db, r.data as any, {
          topicIds: opts?.topicIds,
          resolutions: opts?.resolutions,
          insertTopic: (t, newId, newName) => {
            const importFolderId = resolveOrCreateFolderId(db, (t.folder_name as string) ?? 'Uncategorized', null, 'study')
            const folderExists = t.folder_id
              ? db.prepare('SELECT id FROM folders WHERE id = ? LIMIT 1').get(t.folder_id as string)
              : null
            const targetFolderId = folderExists ? (t.folder_id as string) : importFolderId
            upsertImportedTopic(db, { ...(t as any), id: newId, name: newName }, targetFolderId ?? null)
          },
        })
      })()
      const parts = [
        summary.imported && `${summary.imported} new`,
        summary.overwritten && `${summary.overwritten} overwritten`,
        summary.copied && `${summary.copied} copied`,
        summary.skipped && `${summary.skipped} already up to date`,
      ].filter(Boolean)
      return { success: true, data: parts.length ? `Decks imported: ${parts.join(', ')}` : 'No decks imported', summary }
    } catch (error) {
      return { success: false, error: (error as Error).message }
    }
  })

  ipcMain.handle('data:resetProgress', async () => {
    try {
      const dbPath = app.getPath('userData')
      const src = path.join(dbPath, 'ecengine.sqlite')
      const timestamp = new Date().toISOString().replace(/[:.]/g, '-')
      const dest = path.join(dbPath, `ecengine_backup_${timestamp}.sqlite`)
      try {
        await fsp.copyFile(src, dest)
      } catch {
        // src does not exist — skip backup silently
      }

      getDB().transaction(() => {
        execute('DELETE FROM progress')
        execute('DELETE FROM study_activity')
        execute('DELETE FROM exam_sessions')
        execute('DELETE FROM attempt_log')
      })()
      return { success: true }
    } catch (error) {
      return { success: false, error: (error as Error).message }
    }
  })

  ipcMain.handle('data:clearAllData', async () => {
    try {
      // Back up the DB file before destroying all data — single-file copy, instant, atomic at the OS level.
      const dbPath = app.getPath('userData')
      const src = path.join(dbPath, 'ecengine.sqlite')
      const timestamp = new Date().toISOString().replace(/[:.]/g, '-')
      const dest = path.join(dbPath, `ecengine_backup_${timestamp}.sqlite`)
      try {
        await fsp.copyFile(src, dest)
      } catch {
        // src does not exist — skip backup silently
      }

      getDB().transaction(() => {
        execute('DELETE FROM progress')
        execute('DELETE FROM study_activity')
        execute('DELETE FROM exam_sessions')
        execute('DELETE FROM cards')
        execute('DELETE FROM topics')
        clearGauntletData(getDB())
      })()
      return { success: true }
    } catch (error) {
      return { success: false, error: (error as Error).message }
    }
  })

  ipcMain.handle('data:exportDatabaseAndImages', async () => {
    try {
      const win = BrowserWindow.getFocusedWindow() || BrowserWindow.getAllWindows()[0]
      if (!win) return { success: false, error: 'No active window' }

      const { canceled, filePaths } = await dialog.showOpenDialog(win, {
        title: 'Export Database & Images — Select Destination Folder',
        buttonLabel: 'Export Here',
        properties: ['openDirectory', 'createDirectory']
      })

      if (canceled || !filePaths || filePaths.length === 0) {
        return { success: false, canceled: true }
      }

      const targetFolder = filePaths[0]
      const destDbPath = path.join(targetFolder, 'ecengine.sqlite')
      const destZipPath = path.join(targetFolder, 'ece-images.zip')

      // 1. Export database (ecengine.sqlite)
      try {
        await getDB().backup(destDbPath)
      } catch (dbErr) {
        const activeDbPath = getActiveDatabasePath()
        if (fs.existsSync(activeDbPath)) {
          await fsp.copyFile(activeDbPath, destDbPath)
        } else {
          throw new Error(`Database file not found: ${activeDbPath}`)
        }
      }

      // 2. Export images (ece-images.zip)
      const imagesDir = resolveImagesPath()
      await new Promise<void>((resolve, reject) => {
        const output = fs.createWriteStream(destZipPath)
        const archive = archiver('zip', { zlib: { level: 9 } })

        output.on('close', () => resolve())
        output.on('error', (err) => reject(err))
        archive.on('error', (err) => reject(err))

        archive.pipe(output)
        if (fs.existsSync(imagesDir)) {
          archive.directory(imagesDir, false)
        }
        archive.finalize().catch(reject)
      })

      return { success: true, folderPath: targetFolder }
    } catch (error) {
      console.error('[exportDatabaseAndImages] Error:', error)
      return { success: false, error: (error as Error).message }
    }
  })
}
