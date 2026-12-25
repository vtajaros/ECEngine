use serde::{Deserialize, Serialize};
use std::process::Command;

const TILING_WMS: [&str; 12] = [
    "hyprland",
    "sway",
    "i3",
    "niri",
    "river",
    "bspwm",
    "awesome",
    "dwm",
    "qtile",
    "xmonad",
    "herbstluftwm",
    "leftwm",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowControlsEnvResult {
    pub should_hide: bool,
    pub reason: Option<String>,
}

pub fn detect_should_hide_window_controls() -> WindowControlsEnvResult {
    if !cfg!(target_os = "linux") {
        return WindowControlsEnvResult {
            should_hide: false,
            reason: None,
        };
    }

    for (var, label) in [
        ("HYPRLAND_INSTANCE_SIGNATURE", "Hyprland"),
        ("SWAYSOCK", "Sway"),
        ("I3SOCK", "i3"),
        ("NIRI_SOCKET", "Niri"),
    ] {
        if std::env::var(var).map(|v| !v.is_empty()).unwrap_or(false) {
            return WindowControlsEnvResult {
                should_hide: true,
                reason: Some(label.to_string()),
            };
        }
    }

    let desktop_hint = ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .collect::<Vec<_>>()
        .join(":")
        .to_lowercase();

    for wm in TILING_WMS {
        if desktop_hint.split(':').any(|p| p.trim() == wm) {
            return WindowControlsEnvResult {
                should_hide: true,
                reason: Some(wm.to_string()),
            };
        }
    }

    if let Ok(output) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.wm.preferences", "button-layout"])
        .output()
    {
        if output.status.success() {
            let layout = String::from_utf8_lossy(&output.stdout);
            let cleaned = layout.trim().trim_matches(|c| c == '\'' || c == '"').to_lowercase();
            let has_any = cleaned.contains("minimize")
                || cleaned.contains("maximize")
                || cleaned.contains("close");
            if !has_any {
                return WindowControlsEnvResult {
                    should_hide: true,
                    reason: Some("desktop button layout".to_string()),
                };
            }
        }
    }

    WindowControlsEnvResult {
        should_hide: false,
        reason: None,
    }
}
