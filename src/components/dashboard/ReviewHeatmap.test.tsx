// @vitest-environment jsdom
;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

import React, { act } from 'react'
import { createRoot, Root } from 'react-dom/client'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import ReviewHeatmap from './ReviewHeatmap'

describe('ReviewHeatmap', () => {
  let container: HTMLDivElement | null = null
  let root: Root | null = null

  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-09-24T12:00:00Z'))
    container = document.createElement('div')
    document.body.appendChild(container)
    root = createRoot(container)
  })

  afterEach(() => {
    if (root && container) {
      act(() => {
        root!.unmount()
      })
      container.remove()
    }
    vi.useRealTimers()
  })

  it('starts from September when first study data is in September and continues for 12 months with year label', () => {
    const history = {
      '2026-09-10': { count: 10, timeSpent: 30 },
      '2026-09-15': { count: 5, timeSpent: 45 },
    }

    act(() => {
      root!.render(<ReviewHeatmap activityHistory={history} year={2026} />)
    })

    const text = container?.textContent || ''
    // Starts at SEP 2026 and continues for 12 months (through AUG 2027)
    expect(text).toContain('SEP')
    expect(text).toContain('OCT')
    expect(text).toContain("JAN '27")
    expect(text).toContain('AUG')

    const cells = container?.querySelectorAll('[data-date*="2026-09-10"]')
    expect(cells?.length).toBe(1)
  })

  it('starts from March when first study data is in March', () => {
    const history = {
      '2026-03-05': { count: 12, timeSpent: 40 },
      '2026-06-12': { count: 8, timeSpent: 20 },
      '2026-09-01': { count: 15, timeSpent: 60 },
    }

    act(() => {
      root!.render(<ReviewHeatmap activityHistory={history} year={2026} />)
    })

    const text = container?.textContent || ''
    expect(text).toContain('MAR')
    expect(text).toContain('SEP')
    expect(text).toContain("JAN '27")
  })

  it('starts from January when first study data is in January', () => {
    const history = {
      '2026-01-02': { count: 5, timeSpent: 15 },
      '2026-09-10': { count: 20, timeSpent: 90 },
    }

    act(() => {
      root!.render(<ReviewHeatmap activityHistory={history} year={2026} />)
    })

    const text = container?.textContent || ''
    expect(text).toContain('JAN')
    expect(text).toContain('SEP')
  })

  it('defaults to current month and continues for 12 months when no study data exists in current year', () => {
    const history = {}

    act(() => {
      root!.render(<ReviewHeatmap activityHistory={history} year={2026} />)
    })

    const text = container?.textContent || ''
    expect(text).toContain('SEP')
    expect(text).toContain("JAN '27")
    expect(text).toContain('AUG')
  })

  it('highlights today with glow and marks examDate and preboardDate', () => {
    act(() => {
      root!.render(
        <ReviewHeatmap
          activityHistory={{}}
          year={2026}
          examDate="2027-04-17"
          preboardDate="2027-02-10"
        />
      )
    })

    const todayCell = container?.querySelector('[data-date="2026-09-24"]')
    expect(todayCell?.getAttribute('data-today')).toBe('true')
    expect(todayCell?.className).toContain('ring-accent')

    const examCell = container?.querySelector('[data-date="2027-04-17"]')
    expect(examCell?.getAttribute('data-marker')).toBe('exam')
    expect(examCell?.className).toContain('bg-red-500/80')

    const preboardCell = container?.querySelector('[data-date="2027-02-10"]')
    expect(preboardCell?.getAttribute('data-marker')).toBe('preboard')
    expect(preboardCell?.className).toContain('bg-amber-500/80')
  })
})
