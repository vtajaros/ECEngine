import { ipcMain, app, shell, BrowserWindow } from 'electron'
import fs from 'fs'
import path from 'path'

const REPO = 'vtajaros/ECEngine'
const COMPANION_REPO = 'vtajaros/ECEngine-companion-app'
const LATEST_API = `https://api.github.com/repos/${REPO}/releases/latest`
const RELEASE_URL_PREFIX = `https://github.com/${REPO}/releases`
const ALLOWED_EXTERNAL_URLS = new Set([
  `https://github.com/${REPO}`,
  `https://github.com/${COMPANION_REPO}`,
])

export interface UpdateCheckResult {
  currentVersion: string
  updateAvailable: boolean
  latestVersion?: string
  releaseUrl?: string
  supportsAutoUpdate?: boolean
  error?: string
}

export type UpdateStatusPayload =
  | { state: 'checking' }
  | { state: 'downloading'; percent: number; bytesPerSecond: number; transferred: number; total: number }
  | { state: 'downloaded'; version?: string }
  | { state: 'error'; message: string }

/**
 * In-app auto-update via electron-updater is enabled on packaged Windows (NSIS)
 * and Linux (AppImage) builds. Unsigned macOS builds and unpackaged dev runs
 * fall back to opening the GitHub release page.
 */
export function supportsAutoUpdate(
  isPackaged: boolean = app.isPackaged,
  platform: NodeJS.Platform = process.platform,
  env: NodeJS.ProcessEnv = process.env
): boolean {
  if (!isPackaged) return false
  if (platform === 'win32') return true
  if (platform === 'linux' && Boolean(env.APPIMAGE)) return true
  return false
}

/** Parses "v1.2.3" / "1.2.3-beta" into numeric parts; returns null if unparseable. */
export function parseVersion(v: string): number[] | null {
  const m = /^v?(\d+)\.(\d+)\.(\d+)/.exec(v.trim())
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null
}

export function isNewerVersion(latest: string, current: string): boolean {
  const a = parseVersion(latest)
  const b = parseVersion(current)
  if (!a || !b) return false
  for (let i = 0; i < 3; i++) {
    if (a[i] !== b[i]) return a[i] > b[i]
  }
  return false
}

export async function checkForUpdate(currentVersion: string): Promise<UpdateCheckResult> {
  const canAutoUpdate = supportsAutoUpdate()
  try {
    const controller = new AbortController()
    const timer = setTimeout(() => controller.abort(), 8000)
    const res = await fetch(LATEST_API, {
      headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'ECEngine-UpdateChecker' },
      signal: controller.signal,
    })
    clearTimeout(timer)
    if (!res.ok) return { currentVersion, updateAvailable: false, supportsAutoUpdate: canAutoUpdate, error: `HTTP ${res.status}` }
    const data = (await res.json()) as { tag_name?: string; html_url?: string; draft?: boolean; prerelease?: boolean }
    if (!data.tag_name || data.draft || data.prerelease) {
      return { currentVersion, updateAvailable: false, supportsAutoUpdate: canAutoUpdate }
    }
    const releaseUrl =
      data.html_url && data.html_url.startsWith(RELEASE_URL_PREFIX)
        ? data.html_url
        : `${RELEASE_URL_PREFIX}/tag/${data.tag_name}`
    return {
      currentVersion,
      updateAvailable: isNewerVersion(data.tag_name, currentVersion),
      latestVersion: data.tag_name.replace(/^v/, ''),
      releaseUrl,
      supportsAutoUpdate: canAutoUpdate,
    }
  } catch (err) {
    // Offline or blocked — fail silently from the user's perspective.
    return {
      currentVersion,
      updateAvailable: false,
      supportsAutoUpdate: canAutoUpdate,
      error: err instanceof Error ? err.message : String(err),
    }
  }
}

function getReleaseDate(): string {
  try {
    const pkgPath = path.join(app.getAppPath(), 'package.json')
    const raw = fs.readFileSync(pkgPath, 'utf8')
    const pkg = JSON.parse(raw) as { releaseDate?: string }
    if (typeof pkg.releaseDate === 'string' && pkg.releaseDate.trim()) {
      return pkg.releaseDate.trim()
    }
  } catch {
    // ignore
  }
  return '2026-12-14'
}

function broadcastUpdateStatus(payload: UpdateStatusPayload): void {
  for (const win of BrowserWindow.getAllWindows()) {
    if (!win.isDestroyed()) {
      win.webContents.send('app:updateStatus', payload)
    }
  }
}

let autoUpdaterInitialized = false
let cachedAutoUpdater: any = null

async function getAutoUpdater() {
  if (cachedAutoUpdater) return cachedAutoUpdater
  const mod = await import('electron-updater')
  const updater = mod.autoUpdater ?? (mod as any).default?.autoUpdater
  if (!updater) throw new Error('electron-updater unavailable')

  if (!autoUpdaterInitialized) {
    autoUpdaterInitialized = true
    updater.autoDownload = false
    updater.autoInstallOnAppQuit = true

    updater.on('checking-for-update', () => {
      broadcastUpdateStatus({ state: 'checking' })
    })
    updater.on('download-progress', (p: any) => {
      broadcastUpdateStatus({
        state: 'downloading',
        percent: Math.round((p.percent ?? 0) * 10) / 10,
        bytesPerSecond: p.bytesPerSecond ?? 0,
        transferred: p.transferred ?? 0,
        total: p.total ?? 0,
      })
    })
    updater.on('update-downloaded', (info: any) => {
      broadcastUpdateStatus({
        state: 'downloaded',
        version: info?.version,
      })
    })
    updater.on('error', (err: Error) => {
      broadcastUpdateStatus({
        state: 'error',
        message: err?.message || 'Update download failed.',
      })
    })
  }

  cachedAutoUpdater = updater
  return updater
}

export function registerUpdaterHandlers(): void {
  ipcMain.handle('app:getInfo', () => ({
    version: app.getVersion(),
    releaseDate: getReleaseDate(),
    copyright: '© vtajaros',
    supportsAutoUpdate: supportsAutoUpdate(),
  }))

  ipcMain.handle('app:checkForUpdate', () => checkForUpdate(app.getVersion()))

  ipcMain.handle('app:downloadUpdate', async () => {
    if (!supportsAutoUpdate()) {
      return { success: false, error: 'In-app auto-update is not supported on this platform.' }
    }
    try {
      const updater = await getAutoUpdater()
      broadcastUpdateStatus({ state: 'checking' })
      const result = await updater.checkForUpdates()
      if (!result || !result.updateInfo) {
        const msg = 'No downloadable update package found for this release.'
        broadcastUpdateStatus({ state: 'error', message: msg })
        return { success: false, error: msg }
      }
      await updater.downloadUpdate()
      return { success: true }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      broadcastUpdateStatus({ state: 'error', message: msg })
      return { success: false, error: msg }
    }
  })

  ipcMain.handle('app:installUpdate', async () => {
    if (!supportsAutoUpdate()) return { success: false }
    try {
      const updater = await getAutoUpdater()
      // Close app and immediately relaunch into the updated version
      setImmediate(() => {
        updater.quitAndInstall(false, true)
      })
      return { success: true }
    } catch (err) {
      return { success: false, error: err instanceof Error ? err.message : String(err) }
    }
  })

  ipcMain.handle('app:openReleasePage', async (_e, url: unknown) => {
    if (typeof url !== 'string' || !(url.startsWith(RELEASE_URL_PREFIX) || ALLOWED_EXTERNAL_URLS.has(url))) {
      return { success: false }
    }
    await shell.openExternal(url)
    return { success: true }
  })
}
