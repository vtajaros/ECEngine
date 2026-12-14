import { describe, it, expect } from 'vitest'
import { computeDropInfo } from './FolderPanel'
import type { FolderRow } from '../../types/window'

const rows: FolderRow[] = [
  { id: 'excel', name: 'EXCEL', parent_id: null, order_index: 0 },
  { id: 'lecture', name: 'LECTURE', parent_id: 'excel', order_index: 0 },
  { id: 'rc', name: 'RC EXAM', parent_id: null, order_index: 1 },
  { id: 'meda', name: 'MEDA', parent_id: null, order_index: 2 },
]

describe('FolderPanel computeDropInfo', () => {
  it('returns into for the middle 60% of a root folder', () => {
    const over = { id: 'rc', rect: { top: 100, height: 34 } }
    expect(computeDropInfo({ id: 'meda' }, over, rows, 117)).toEqual({
      targetId: 'rc',
      intent: 'into',
      isTopLevel: false,
    })
  })

  it('returns before for top 20% and after for bottom 20%', () => {
    const over = { id: 'rc', rect: { top: 100, height: 34 } }
    expect(computeDropInfo({ id: 'meda' }, over, rows, 103).intent).toBe('before')
    expect(computeDropInfo({ id: 'meda' }, over, rows, 132).intent).toBe('after')
  })

  it('resolves dropping onto a subfolder to nesting into its parent root folder', () => {
    const over = { id: 'lecture', rect: { top: 140, height: 34 } }
    expect(computeDropInfo({ id: 'meda' }, over, rows, 155)).toEqual({
      targetId: 'excel',
      intent: 'into',
      isTopLevel: false,
    })
  })

  it('disallows nesting a folder that already has children (reorder only)', () => {
    const over = { id: 'rc', rect: { top: 100, height: 34 } }
    expect(computeDropInfo({ id: 'excel' }, over, rows, 110).intent).toBe('before')
    expect(computeDropInfo({ id: 'excel' }, over, rows, 125).intent).toBe('after')
  })

  it('detects top-level drop zone', () => {
    const over = { id: '__TOP_LEVEL_DROP__', rect: { top: 40, height: 36 } }
    expect(computeDropInfo({ id: 'lecture' }, over, rows, 55)).toEqual({
      targetId: null,
      intent: null,
      isTopLevel: true,
    })
  })
})
