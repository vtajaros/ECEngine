import React, { useEffect, useState } from 'react'
import { motion, AnimatePresence } from 'framer-motion'
import { Download, RefreshCw, AlertTriangle, CheckCircle, ExternalLink } from 'lucide-react'

const DISMISSED_KEY = 'ecengine:update-dismissed-version'

export interface PendingUpdate {
  version: string
  url: string
  current: string
  supportsAutoUpdate: boolean
}

type DownloadPhase =
  | { phase: 'prompt' }
  | { phase: 'checking' }
  | { phase: 'downloading'; percent: number; bytesPerSecond: number; transferred: number; total: number }
  | { phase: 'downloaded'; countdown: number }
  | { phase: 'error'; message: string }

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return '0 MB'
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

export const UpdateNotifier: React.FC = () => {
  const [update, setUpdate] = useState<PendingUpdate | null>(null)
  const [status, setStatus] = useState<DownloadPhase>({ phase: 'prompt' })

  // Startup auto-check (respects autoCheckUpdates setting)
  useEffect(() => {
    let cancelled = false
    const checkOnStart = async () => {
      try {
        const settings = await window.electron?.config?.getSettings()
        if (cancelled || settings?.autoCheckUpdates === false) return
        const r = await window.electron?.app?.checkForUpdate()
        if (cancelled || !r || !r.updateAvailable || !r.latestVersion || !r.releaseUrl) return
        if (localStorage.getItem(DISMISSED_KEY) === r.latestVersion) return
        setStatus({ phase: 'prompt' })
        setUpdate({
          version: r.latestVersion,
          url: r.releaseUrl,
          current: r.currentVersion,
          supportsAutoUpdate: Boolean(r.supportsAutoUpdate),
        })
      } catch {
        // ignore
      }
    }
    checkOnStart()
    return () => {
      cancelled = true
    }
  }, [])

  // Allow Settings "Check for Updates" to open the update modal directly
  useEffect(() => {
    const onOpenModal = (e: Event) => {
      const detail = (e as CustomEvent<PendingUpdate>).detail
      if (!detail) return
      setStatus({ phase: 'prompt' })
      setUpdate(detail)
    }
    window.addEventListener('ecengine:open-update-modal', onOpenModal)
    return () => window.removeEventListener('ecengine:open-update-modal', onOpenModal)
  }, [])

  // Subscribe to main-process electron-updater progress events
  useEffect(() => {
    if (!window.electron?.app?.onUpdateStatus) return
    return window.electron.app.onUpdateStatus((payload) => {
      if (payload.state === 'checking') {
        setStatus({ phase: 'checking' })
      } else if (payload.state === 'downloading') {
        setStatus({
          phase: 'downloading',
          percent: payload.percent,
          bytesPerSecond: payload.bytesPerSecond,
          transferred: payload.transferred,
          total: payload.total,
        })
      } else if (payload.state === 'downloaded') {
        setStatus({ phase: 'downloaded', countdown: 3 })
      } else if (payload.state === 'error') {
        setStatus({ phase: 'error', message: payload.message })
      }
    })
  }, [])

  // Auto-restart countdown once download completes
  useEffect(() => {
    if (status.phase !== 'downloaded') return
    if (status.countdown <= 0) {
      window.electron?.app?.installUpdate()
      return
    }
    const timer = setTimeout(() => {
      setStatus((prev) =>
        prev.phase === 'downloaded' ? { phase: 'downloaded', countdown: prev.countdown - 1 } : prev
      )
    }, 1000)
    return () => clearTimeout(timer)
  }, [status])

  const dismiss = () => {
    if (status.phase === 'downloading' || status.phase === 'checking') return
    if (update && status.phase === 'prompt') {
      localStorage.setItem(DISMISSED_KEY, update.version)
    }
    setUpdate(null)
    setStatus({ phase: 'prompt' })
  }

  const startDownload = async () => {
    setStatus({ phase: 'checking' })
    const res = await window.electron?.app?.downloadUpdate()
    if (res && !res.success && res.error) {
      setStatus({ phase: 'error', message: res.error })
    }
  }

  const isBusy = status.phase === 'checking' || status.phase === 'downloading'

  return (
    <AnimatePresence>
      {update && (
        <div className="fixed inset-0 z-[1000] flex items-center justify-center p-4">
          <div
            className="absolute inset-0 bg-black/75 backdrop-blur-sm"
            onClick={isBusy ? undefined : dismiss}
          />
          <motion.div
            initial={{ scale: 0.9, opacity: 0, y: 20 }}
            animate={{ scale: 1, opacity: 1, y: 0 }}
            exit={{ scale: 0.9, opacity: 0, y: 20 }}
            role="dialog"
            aria-label="Update available"
            className="relative w-full max-w-md bg-[#111] border border-accent/40 rounded-xl p-6 shadow-[0_0_40px_rgba(0,255,65,0.15)]"
          >
            <div className="flex items-center gap-3 mb-3">
              {status.phase === 'error' ? (
                <AlertTriangle className="w-5 h-5 text-amber-400" />
              ) : status.phase === 'downloaded' ? (
                <CheckCircle className="w-5 h-5 text-accent" />
              ) : status.phase === 'checking' || status.phase === 'downloading' ? (
                <RefreshCw className="w-5 h-5 text-accent animate-spin" />
              ) : (
                <Download className="w-5 h-5 text-accent" />
              )}
              <h2 className="font-['Orbitron'] font-bold text-sm uppercase tracking-wider text-text-primary">
                {status.phase === 'downloaded'
                  ? 'Update Ready'
                  : status.phase === 'downloading' || status.phase === 'checking'
                    ? `Updating to v${update.version}`
                    : status.phase === 'error'
                      ? 'Update Failed'
                      : 'Update Available'}
              </h2>
            </div>

            {status.phase === 'prompt' && (
              <>
                <p className="text-sm text-text-secondary mb-5 font-['Rajdhani']">
                  ECEngine v{update.version} is out (you have v{update.current}).{' '}
                  {update.supportsAutoUpdate
                    ? 'Download and install now, or view the release notes on GitHub.'
                    : 'Open the GitHub release page to download and install it.'}
                </p>
                <div className="flex items-center justify-end gap-2.5">
                  <button
                    onClick={dismiss}
                    className="px-3.5 py-2 text-sm text-[#888] hover:text-text-primary transition-colors"
                  >
                    Later
                  </button>
                  {update.supportsAutoUpdate ? (
                    <>
                      <button
                        onClick={() => {
                          window.electron.app.openReleasePage(update.url)
                        }}
                        className="px-3.5 py-2 text-sm text-gray-300 border border-[#333] hover:border-[#555] rounded-lg transition-colors flex items-center gap-1.5"
                      >
                        <ExternalLink size={14} />
                        Release
                      </button>
                      <button
                        onClick={startDownload}
                        className="px-4 py-2 text-sm font-bold rounded-lg bg-accent text-black hover:opacity-90 transition-opacity"
                      >
                        Download &amp; Update
                      </button>
                    </>
                  ) : (
                    <button
                      onClick={() => {
                        window.electron.app.openReleasePage(update.url)
                        dismiss()
                      }}
                      className="px-4 py-2 text-sm font-bold rounded-lg bg-accent text-black hover:opacity-90 transition-opacity"
                    >
                      View release
                    </button>
                  )}
                </div>
              </>
            )}

            {status.phase === 'checking' && (
              <div className="py-3">
                <p className="text-xs font-['JetBrains_Mono'] text-[#aaa]">
                  Connecting to GitHub release package...
                </p>
              </div>
            )}

            {status.phase === 'downloading' && (
              <div className="space-y-3 py-1">
                <div className="w-full h-2.5 bg-[#222] rounded-full overflow-hidden border border-[#333]">
                  <div
                    className="h-full bg-accent transition-all duration-200 shadow-[0_0_10px_rgba(0,255,65,0.6)]"
                    style={{ width: `${Math.min(100, Math.max(0, status.percent))}%` }}
                  />
                </div>
                <div className="flex items-center justify-between text-xs font-['JetBrains_Mono'] text-[#aaa]">
                  <span>{status.percent.toFixed(0)}%</span>
                  <span>
                    {formatBytes(status.transferred)} / {formatBytes(status.total)}
                    {status.bytesPerSecond > 0 ? ` · ${formatBytes(status.bytesPerSecond)}/s` : ''}
                  </span>
                </div>
              </div>
            )}

            {status.phase === 'downloaded' && (
              <>
                <p className="text-sm text-text-secondary mb-5 font-['Rajdhani']">
                  ECEngine v{update.version} has finished downloading. Restarting automatically in{' '}
                  <span className="text-accent font-bold">{status.countdown}s</span>...
                </p>
                <div className="flex justify-end gap-2.5">
                  <button
                    onClick={dismiss}
                    className="px-3.5 py-2 text-sm text-[#888] hover:text-text-primary transition-colors"
                  >
                    Install on quit
                  </button>
                  <button
                    onClick={() => window.electron.app.installUpdate()}
                    className="px-4 py-2 text-sm font-bold rounded-lg bg-accent text-black hover:opacity-90 transition-opacity"
                  >
                    Restart Now
                  </button>
                </div>
              </>
            )}

            {status.phase === 'error' && (
              <>
                <p className="text-xs font-['JetBrains_Mono'] text-amber-400/90 mb-5 break-words">
                  {status.message}
                </p>
                <div className="flex justify-end gap-2.5">
                  <button
                    onClick={dismiss}
                    className="px-3.5 py-2 text-sm text-[#888] hover:text-text-primary transition-colors"
                  >
                    Close
                  </button>
                  <button
                    onClick={() => {
                      window.electron.app.openReleasePage(update.url)
                      dismiss()
                    }}
                    className="px-4 py-2 text-sm font-bold rounded-lg bg-accent text-black hover:opacity-90 transition-opacity"
                  >
                    Download Manually
                  </button>
                </div>
              </>
            )}
          </motion.div>
        </div>
      )}
    </AnimatePresence>
  )
}
