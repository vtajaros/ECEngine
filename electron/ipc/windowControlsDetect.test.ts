import { describe, it, expect } from 'vitest'
import { detectShouldHideWindowControls } from './windowControlsDetect'

describe('detectShouldHideWindowControls', () => {
  it('returns false on non-linux platforms', () => {
    expect(detectShouldHideWindowControls('win32', { HYPRLAND_INSTANCE_SIGNATURE: 'abc' })).toEqual({
      shouldHide: false,
      reason: null,
    })
    expect(detectShouldHideWindowControls('darwin', { XDG_CURRENT_DESKTOP: 'Hyprland' })).toEqual({
      shouldHide: false,
      reason: null,
    })
  })

  it('detects Hyprland via env var', () => {
    expect(detectShouldHideWindowControls('linux', { HYPRLAND_INSTANCE_SIGNATURE: '12345' }, () => null)).toEqual({
      shouldHide: true,
      reason: 'Hyprland',
    })
  })

  it('detects tiling WMs via XDG_CURRENT_DESKTOP', () => {
    expect(detectShouldHideWindowControls('linux', { XDG_CURRENT_DESKTOP: 'sway' }, () => null)).toEqual({
      shouldHide: true,
      reason: 'sway',
    })
    expect(detectShouldHideWindowControls('linux', { XDG_SESSION_DESKTOP: 'niri' }, () => null)).toEqual({
      shouldHide: true,
      reason: 'niri',
    })
  })

  it('detects disabled buttons via gsettings button-layout', () => {
    expect(detectShouldHideWindowControls('linux', { XDG_CURRENT_DESKTOP: 'GNOME' }, () => "':'\n")).toEqual({
      shouldHide: true,
      reason: 'desktop button layout',
    })
    expect(
      detectShouldHideWindowControls('linux', { XDG_CURRENT_DESKTOP: 'GNOME' }, () => "'appmenu:minimize,maximize,close'\n")
    ).toEqual({
      shouldHide: false,
      reason: null,
    })
  })

  it('defaults to false when no tiling WM and gsettings unavailable', () => {
    expect(detectShouldHideWindowControls('linux', { XDG_CURRENT_DESKTOP: 'KDE' }, () => null)).toEqual({
      shouldHide: false,
      reason: null,
    })
  })
})
