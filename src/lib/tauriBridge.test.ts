// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

const invokeMock = vi.fn().mockResolvedValue({ success: true, data: [] })
const listenMock = vi.fn().mockResolvedValue(() => {})
const winMock = {
  minimize: vi.fn().mockResolvedValue(undefined),
  toggleMaximize: vi.fn().mockResolvedValue(undefined),
  close: vi.fn().mockResolvedValue(undefined),
  isMaximized: vi.fn().mockResolvedValue(false),
  startDragging: vi.fn().mockResolvedValue(undefined),
}

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}))
vi.mock('@tauri-apps/api/event', () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}))
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => winMock,
}))

import { initTauriBridge } from './tauriBridge'

describe('tauriBridge', () => {
  const originalElectron = (window as any).electron
  const originalInternals = (window as any).__TAURI_INTERNALS__

  beforeEach(() => {
    invokeMock.mockClear()
    listenMock.mockClear()
    delete (window as any).electron
    delete (window as any).__TAURI_INTERNALS__
  })

  afterEach(() => {
    if (originalElectron !== undefined) (window as any).electron = originalElectron
    else delete (window as any).electron
    if (originalInternals !== undefined) (window as any).__TAURI_INTERNALS__ = originalInternals
    else delete (window as any).__TAURI_INTERNALS__
  })

  it('does not mount window.electron outside Tauri runtime', () => {
    initTauriBridge()
    expect((window as any).electron).toBeUndefined()
  })

  it('mounts complete window.electron surface inside Tauri runtime and forwards invoke calls', async () => {
    ;(window as any).__TAURI_INTERNALS__ = {}
    initTauriBridge()

    expect(window.electron).toBeDefined()
    expect(['linux', 'win32', 'darwin']).toContain(window.electron.platform)

    await window.electron.decks.getTopics()
    expect(invokeMock).toHaveBeenCalledWith('decks_get_topics')

    await window.electron.gauntlet.getPoolSizes({ allowSolutions: true })
    expect(invokeMock).toHaveBeenCalledWith('gauntlet_get_pool_sizes', { payload: { allowSolutions: true } })

    invokeMock.mockResolvedValueOnce({ success: true, audioData: [82, 73, 70, 70] })
    const synth = await window.electron.tts.synthesize('hello')
    expect(synth.success).toBe(true)
    expect(synth.audioData).toBeInstanceOf(Uint8Array)
    expect(Array.from(synth.audioData!)).toEqual([82, 73, 70, 70])
  })
})
