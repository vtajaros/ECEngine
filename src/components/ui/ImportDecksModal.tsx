import React, { useMemo, useState } from 'react'
import { motion } from 'framer-motion'
import { X, Search, Download } from 'lucide-react'
import { SUBJECT_MAP, getSubjectBadgeClasses } from '../../lib/subjectColors'
import { dbService } from '../../services/db.service'

export type DetectedDeck = {
  id: string
  name: string
  subject: string
  total: number
  counts: Record<string, number>
  status: 'new' | 'identical' | 'conflict'
}

export const ImportDecksModal: React.FC<{
  rawJson: string
  decks: DetectedDeck[]
  onClose: () => void
  onDone: (message: string, success: boolean) => void
}> = ({ rawJson, decks, onClose, onDone }) => {
  // Identical decks are already in the library, so they start unchecked.
  const [selected, setSelected] = useState<Set<string>>(new Set(decks.filter((d) => d.status !== 'identical').map((d) => d.id)))
  const [resolutions, setResolutions] = useState<Record<string, 'overwrite' | 'copy'>>({})
  const [query, setQuery] = useState('')
  const [busy, setBusy] = useState(false)

  const visible = useMemo(
    () => decks.filter((d) => !query.trim() || d.name.toLowerCase().includes(query.trim().toLowerCase())),
    [decks, query]
  )
  const allVisibleSelected = visible.length > 0 && visible.every((d) => selected.has(d.id))
  const toImport = decks.filter((d) => selected.has(d.id))
  const conflicts = toImport.filter((d) => d.status === 'conflict').length

  const run = async (ids: string[]) => {
    setBusy(true)
    const full: Record<string, 'overwrite' | 'copy'> = {}
    decks.forEach((d) => { if (d.status === 'conflict') full[d.id] = resolutions[d.id] ?? 'copy' })
    const res = await dbService.importDecks(rawJson, { topicIds: ids, resolutions: full })
    setBusy(false)
    onDone(res.message, res.success)
  }

  const summary = (d: DetectedDeck) =>
    [
      d.counts.flashcard && `${d.counts.flashcard} FC`,
      d.counts.mcq && `${d.counts.mcq} MCQ`,
      d.counts.formula && `${d.counts.formula} formulas`,
      d.counts.concept && `${d.counts.concept} concept`,
    ]
      .filter(Boolean)
      .join(' · ') || 'empty'

  return (
    <div className="fixed inset-0 z-[999] flex items-center justify-center p-4">
      <motion.div initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={onClose} className="absolute inset-0 bg-black/80 backdrop-blur-md" />
      <motion.div
        initial={{ scale: 0.9, opacity: 0, y: 20 }}
        animate={{ scale: 1, opacity: 1, y: 0 }}
        exit={{ scale: 0.9, opacity: 0, y: 20 }}
        className="relative w-full max-w-xl bg-[#111] border border-[#333] rounded-xl shadow-[0_0_50px_rgba(0,0,0,0.5)] flex flex-col overflow-hidden max-h-[85vh]"
      >
        <div className="h-1 w-full shrink-0 bg-gradient-to-r from-transparent via-[var(--accent-primary)] to-transparent" />
        <div className="p-7 flex flex-col flex-1 overflow-hidden">
          <h3 className="text-xl font-['Orbitron'] font-bold text-white tracking-widest uppercase text-center">Import Decks</h3>
          <p className="text-xs text-gray-500 font-['JetBrains_Mono'] text-center mt-2 mb-4">
            {decks.length} deck{decks.length !== 1 ? 's' : ''} found. Only deck content is imported — never progress.
          </p>

          <div className="relative mb-3 shrink-0">
            <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-gray-500" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search decks…"
              className="w-full bg-[#1a1a1a] border border-[#333] rounded-lg pl-9 pr-3 py-2 text-sm text-white font-['JetBrains_Mono'] outline-none focus:border-accent"
            />
          </div>

          <div className="flex justify-between items-center mb-2 shrink-0">
            <span className="text-gray-400 text-xs font-['JetBrains_Mono']">{toImport.length} selected</span>
            <button
              onClick={() => {
                const next = new Set(selected)
                visible.forEach((d) => (allVisibleSelected ? next.delete(d.id) : next.add(d.id)))
                setSelected(next)
              }}
              className="text-[var(--accent-primary)] text-xs font-['Rajdhani'] uppercase tracking-widest hover:underline"
            >
              {allVisibleSelected ? 'Deselect all' : 'Select all'}
            </button>
          </div>

          <div className="flex-1 overflow-y-auto show-scrollbar border border-[#333] rounded-lg p-2 space-y-1 min-h-[160px]">
            {visible.map((d) => {
              const code = SUBJECT_MAP[d.subject] ?? d.subject
              const isSel = selected.has(d.id)
              return (
                <div key={d.id} className="p-2.5 hover:bg-[#1c1c1c] rounded-lg">
                  <label className="flex items-center gap-3 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={isSel}
                      onChange={(e) => {
                        const next = new Set(selected)
                        e.target.checked ? next.add(d.id) : next.delete(d.id)
                        setSelected(next)
                      }}
                      className="w-4 h-4 rounded border-gray-600 bg-black"
                    />
                    <div className="flex-1 min-w-0">
                      <div className="text-white font-['JetBrains_Mono'] text-sm truncate">{d.name}</div>
                      <div className="text-[10px] text-gray-500 font-['JetBrains_Mono']">{summary(d)}</div>
                    </div>
                    {d.status === 'identical' && <span className="text-[10px] uppercase tracking-widest text-gray-400 border border-[#333] rounded px-1.5 py-0.5">Already added</span>}
                    {d.status === 'conflict' && <span className="text-[10px] uppercase tracking-widest text-amber-400 border border-amber-500/30 rounded px-1.5 py-0.5">Differs</span>}
                    <span className={`px-2 py-0.5 rounded text-[10px] font-['Rajdhani'] font-bold uppercase tracking-widest border ${getSubjectBadgeClasses(code)}`}>{code}</span>
                  </label>
                  {d.status === 'conflict' && isSel && (
                    <div className="mt-2 ml-7 flex gap-2 text-[11px] font-['Rajdhani'] uppercase tracking-widest">
                      {(['overwrite', 'copy'] as const).map((r) => {
                        const active = (resolutions[d.id] ?? 'copy') === r
                        return (
                          <button
                            key={r}
                            onClick={() => setResolutions({ ...resolutions, [d.id]: r })}
                            className={`px-3 py-1 rounded-full ${active ? 'bg-[var(--accent-primary)] text-black' : 'border border-[#333] text-gray-400 hover:text-white'}`}
                          >
                            {r === 'overwrite' ? 'Overwrite existing' : 'Keep both (copy)'}
                          </button>
                        )
                      })}
                    </div>
                  )}
                </div>
              )
            })}
          </div>

          {conflicts > 0 && (
            <p className="text-[11px] text-amber-400/80 font-['JetBrains_Mono'] mt-3 shrink-0">
              {conflicts} deck{conflicts !== 1 ? 's have' : ' has'} the same name as an existing deck but different cards. Choose to overwrite it or keep both.
            </p>
          )}

          <div className="flex gap-3 mt-5 shrink-0">
            <button onClick={onClose} className="py-3 px-5 bg-surface border border-[#333] hover:border-[#555] text-text-muted hover:text-white rounded font-['Rajdhani'] font-bold uppercase tracking-widest transition-all">
              Cancel
            </button>
            <button
              onClick={() => run(decks.map((d) => d.id))}
              disabled={busy}
              className="flex-1 py-3 border border-[#333] hover:border-accent text-gray-300 hover:text-accent disabled:opacity-50 rounded font-['Rajdhani'] font-bold uppercase tracking-widest transition-all"
            >
              Import all
            </button>
            <button
              onClick={() => run(toImport.map((d) => d.id))}
              disabled={busy || toImport.length === 0}
              className="flex-1 py-3 flex items-center justify-center gap-2 bg-[rgba(0,255,65,0.1)] border border-accent text-accent hover:bg-[rgba(0,255,65,0.2)] disabled:opacity-50 disabled:cursor-not-allowed rounded font-['Rajdhani'] font-bold uppercase tracking-widest transition-all"
            >
              <Download size={16} />
              {busy ? 'Importing…' : `Import ${toImport.length}`}
            </button>
          </div>
        </div>
        <button onClick={onClose} className="absolute top-4 right-4 text-[#444] hover:text-white transition-colors p-1" aria-label="Close">
          <X size={20} />
        </button>
      </motion.div>
    </div>
  )
}
