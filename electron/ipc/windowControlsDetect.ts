import { execFileSync } from 'child_process'

const TILING_WMS = [
  'hyprland',
  'sway',
  'i3',
  'niri',
  'river',
  'bspwm',
  'awesome',
  'dwm',
  'qtile',
  'xmonad',
  'herbstluftwm',
  'leftwm',
]

export interface WindowControlsEnvResult {
  shouldHide: boolean
  reason: string | null
}

export function detectShouldHideWindowControls(
  platform: NodeJS.Platform = process.platform,
  env: NodeJS.ProcessEnv = process.env,
  readGsettings?: () => string | null
): WindowControlsEnvResult {
  if (platform !== 'linux') {
    return { shouldHide: false, reason: null }
  }

  if (env.HYPRLAND_INSTANCE_SIGNATURE) {
    return { shouldHide: true, reason: 'Hyprland' }
  }
  if (env.SWAYSOCK) {
    return { shouldHide: true, reason: 'Sway' }
  }
  if (env.I3SOCK) {
    return { shouldHide: true, reason: 'i3' }
  }
  if (env.NIRI_SOCKET) {
    return { shouldHide: true, reason: 'Niri' }
  }

  const desktopHint = [env.XDG_CURRENT_DESKTOP, env.XDG_SESSION_DESKTOP, env.DESKTOP_SESSION]
    .filter(Boolean)
    .join(':')
    .toLowerCase()

  for (const wm of TILING_WMS) {
    if (desktopHint.split(':').some((part) => part.trim() === wm)) {
      return { shouldHide: true, reason: wm }
    }
  }

  // Fallback for GNOME / GTK desktops where window buttons are disabled via gsettings
  const getLayout =
    readGsettings ??
    (() => {
      try {
        return execFileSync('gsettings', ['get', 'org.gnome.desktop.wm.preferences', 'button-layout'], {
          encoding: 'utf8',
          timeout: 500,
          stdio: ['ignore', 'pipe', 'ignore'],
        })
      } catch {
        return null
      }
    })

  const layout = getLayout()
  if (layout !== null) {
    const cleaned = layout.trim().replace(/^['"]|['"]$/g, '').toLowerCase()
    const hasAnyControl =
      cleaned.includes('minimize') || cleaned.includes('maximize') || cleaned.includes('close')
    if (!hasAnyControl) {
      return { shouldHide: true, reason: 'desktop button layout' }
    }
  }

  return { shouldHide: false, reason: null }
}
