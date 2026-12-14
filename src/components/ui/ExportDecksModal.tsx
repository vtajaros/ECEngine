import React, { useEffect, useMemo, useState } from 'react'
import { motion } from 'framer-motion'
import { X, Search, Layers, ListChecks, FunctionSquare, FileJson } from 'lucide-react'
import { SUBJECT_MAP, getSubjectBadgeClasses } from '../../lib/subjectColors'
import { dbService } from '../../services/db.service'

type CatalogDeck = { id: string; name: string; subject: string; flashcard: number; mcq: number; formula: number; concept: number }
type TypeKey = 'flashcard' | 'mcq' | 'formula'

const TYPE_OPTIONS: { key: TypeKey; label: string; icon: React.ReactNode }[] = [
  { key: 'flashcard', label: 'Flashcards', icon: <Layers size={14} /> },
  { key: 'mcq', label: 'MCQ', icon: <ListChecks size={14} /> },
  { key: 'formula', label: 'Formulas', icon: <FunctionSquare size={14} /> },
]

export const ExportDecksModal: React.FC<{ onClose: () => void; onDone: (message: string) => void }> = ({ onClose, onDone }) => {
  const [decks, setDecks] = useState<CatalogDeck[]>([])
  const [loading, setLoading] = useState(true)
  const [selected, setSelected] = useState<Set<string>>(new Set())
  const [types, setTypes] = useState<Set<TypeKey>>(new Set(['flashcard', 'mcq', 'formula']))
  const [subject, setSubject] = useState('ALL')
  const [query, setQuery] = useState('')
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    window.electron.data.getDeckCatalog().then((r) => {
      const list = r.data ?? []
      setDecks(list)
      setSelected(new Set(list.map((d) => d.id))) // everything selected by default
      setLoading(false)
    })
  }, [])

  // Cards of the enabled types in a deck (concept cards follow flashcards).
  const countFor = (d: CatalogDeck) =>
    (types.has('flashcard') ? d.flashcard + d.concept : 0) + (types.has('mcq') ? d.mcq : 0) + (types.has('formula') ? d.formula : 0)

  const visible = useMemo(
    () =>
      decks.filter((d) => {
        if (countFor(d) === 0) return false
        if (subject !== 'ALL' && (SUBJECT_MAP[d.subject] ?? d.subject) !== subject) return false
        return !query.trim() || d.name.toLowerCase().includes(query.trim().toLowerCase())
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [decks, types, subject, query]
  )

  const chosen = visible.filter((d) => selected.has(d.id))
  const totalCards = chosen.reduce((n, d) => n + countFor(d), 0)
  const allVisibleSelected = visible.length > 0 && visible.every((d) => selected.has(d.id))

  const toggleType = (k: TypeKey) => {
    const next = new Set(types)
    next.has(k) ? next.delete(k) : next.add(k)
    setTypes(next)
  }

  const handleExport = async () => {
    if (chosen.length === 0 || types.size === 0) return
    setBusy(true)
    try {
      const typeList: string[] = [...types]
      if (types.has('flashcard')) typeList.push('concept')
      const data = await dbService.exportDecks({ topicIds: chosen.map((d) => d.id), types: typeList })
      const res = await window.electron.file.export(data)
      if (res.success) onDone(`Exported ${chosen.length} deck${chosen.length !== 1 ? 's' : ''} (${totalCards} cards)`)
      else if (!res.canceled) onDone(res.error || 'Export failed.')
    } catch (e) {
      onDone(e instanceof Error ? e.message : 'Export failed.')
    } finally {
      setBusy(false)
    }
  }

  const chip = (active: boolean) =>
    `font-['Rajdhani'] text-[11px] uppercase tracking-widest px-3 py-1 rounded-full transition-colors ${
      active ? 'bg-[var(--accent-primary)] text-black' : 'border border-[#333] text-gray-400 hover:border-accent hover:text-accent'
    }`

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
          <h3 className="text-xl font-['Orbitron'] font-bold text-white tracking-widest uppercase text-center">Export Decks</h3>
          <p className="text-xs text-gray-500 font-['JetBrains_Mono'] text-center mt-2 mb-5">
            Exports deck content only — no progress, mastery or study history.
          </p>

          <div className="shrink-0 mb-3">
            <div className="text-[10px] uppercase tracking-widest text-gray-500 font-['Rajdhani'] mb-1.5">1 · Include card types</div>
            <div className="flex gap-2 flex-wrap">
              {TYPE_OPTIONS.map((t) => (
                <button key={t.key} onClick={() => toggleType(t.key)} className={`${chip(types.has(t.key))} flex items-center gap-1.5`}>
                  {t.icon}
                  {t.label}
                </button>
              ))}
            </div>
          </div>

          <div className="shrink-0 mb-3">
            <div className="text-[10px] uppercase tracking-widest text-gray-500 font-['Rajdhani'] mb-1.5">2 · Choose decks</div>
            <div className="flex gap-2 flex-wrap mb-2">
              {['ALL', 'MATH', 'GEAS', 'ELECS', 'EST'].map((f) => (
                <button key={f} onClick={() => setSubject(f)} className={chip(subject === f)}>{f}</button>
              ))}
            </div>
            <div className="relative">
              <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-gray-500" />
              <input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search decks…"
                className="w-full bg-[#1a1a1a] border border-[#333] rounded-lg pl-9 pr-3 py-2 text-sm text-white font-['JetBrains_Mono'] outline-none focus:border-accent"
              />
            </div>
          </div>

          <div className="flex justify-between items-center mb-2 shrink-0">
            <span className="text-gray-400 text-xs font-['JetBrains_Mono']">
              {chosen.length} deck{chosen.length !== 1 ? 's' : ''} · {totalCards} cards
            </span>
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
            {loading ? (
              <p className="text-center text-gray-500 text-sm py-8 font-['JetBrains_Mono']">Loading decks…</p>
            ) : visible.length === 0 ? (
              <p className="text-center text-gray-500 text-sm py-8 font-['JetBrains_Mono']">No decks match these filters.</p>
            ) : (
              visible.map((d) => {
                const code = SUBJECT_MAP[d.subject] ?? d.subject
                return (
                  <label key={d.id} className="flex items-center gap-3 p-2.5 hover:bg-[#222] rounded-lg cursor-pointer transition-colors">
                    <input
                      type="checkbox"
                      checked={selected.has(d.id)}
                      onChange={(e) => {
                        const next = new Set(selected)
                        e.target.checked ? next.add(d.id) : next.delete(d.id)
                        setSelected(next)
                      }}
                      className="w-4 h-4 rounded border-gray-600 bg-black"
                    />
                    <span className="text-white font-['JetBrains_Mono'] text-sm truncate flex-1">{d.name}</span>
                    <span className="text-[10px] text-gray-500 font-['JetBrains_Mono'] shrink-0">{countFor(d)} cards</span>
                    <span className={`px-2 py-0.5 rounded text-[10px] font-['Rajdhani'] font-bold uppercase tracking-widest border ${getSubjectBadgeClasses(code)}`}>{code}</span>
                  </label>
                )
              })
            )}
          </div>

          <div className="flex gap-3 mt-5 shrink-0">
            <button onClick={onClose} className="flex-1 py-3 bg-surface border border-[#333] hover:border-[#555] text-text-muted hover:text-white rounded font-['Rajdhani'] font-bold uppercase tracking-widest transition-all">
              Cancel
            </button>
            <button
              onClick={handleExport}
              disabled={busy || chosen.length === 0 || types.size === 0}
              className="flex-1 py-3 flex items-center justify-center gap-2 bg-[rgba(0,255,65,0.1)] border border-accent text-accent hover:bg-[rgba(0,255,65,0.2)] disabled:opacity-50 disabled:cursor-not-allowed rounded font-['Rajdhani'] font-bold uppercase tracking-widest transition-all"
            >
              <FileJson size={16} />
              {busy ? 'Exporting…' : `Export ${chosen.length} deck${chosen.length !== 1 ? 's' : ''}`}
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
