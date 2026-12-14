import { describe, it, expect, vi } from 'vitest'
vi.mock('electron', () => ({
  ipcMain: { handle: vi.fn() },
  app: { getVersion: () => '0.1.0', isPackaged: false, getAppPath: () => '' },
  shell: {},
  BrowserWindow: { getAllWindows: () => [] },
}))
import { isNewerVersion, supportsAutoUpdate } from './updater.ipc'

describe('isNewerVersion', () => {
  it('detects newer versions', () => {
    expect(isNewerVersion('v0.1.1', '0.1.0')).toBe(true)
    expect(isNewerVersion('0.2.0', '0.1.9')).toBe(true)
    expect(isNewerVersion('v1.0.0', '0.9.9')).toBe(true)
    expect(isNewerVersion('v0.10.0', '0.9.0')).toBe(true)
  })
  it('ignores same, older, or invalid', () => {
    expect(isNewerVersion('v0.1.0', '0.1.0')).toBe(false)
    expect(isNewerVersion('v0.0.9', '0.1.0')).toBe(false)
    expect(isNewerVersion('latest', '0.1.0')).toBe(false)
  })
})

describe('supportsAutoUpdate', () => {
  it('enables auto-update on packaged Windows and Linux AppImage only', () => {
    expect(supportsAutoUpdate(true, 'win32', {})).toBe(true)
    expect(supportsAutoUpdate(true, 'linux', { APPIMAGE: '/opt/ECEngine.AppImage' })).toBe(true)
    expect(supportsAutoUpdate(true, 'linux', {})).toBe(false)
    expect(supportsAutoUpdate(true, 'darwin', {})).toBe(false)
    expect(supportsAutoUpdate(false, 'win32', {})).toBe(false)
  })
})
