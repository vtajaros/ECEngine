use crate::error::{CoreError, Result};
use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TtsBackend {
    PiperLinux,
    MacOsNative,
    WindowsNative,
}

impl TtsBackend {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOsNative
        } else if cfg!(target_os = "windows") {
            Self::WindowsNative
        } else {
            Self::PiperLinux
        }
    }

    pub fn display_title(self) -> &'static str {
        match self {
            Self::PiperLinux => "Reading Voice (Piper TTS · Linux)",
            Self::MacOsNative => "Reading Voice (macOS Native Neural Voices)",
            Self::WindowsNative => "Reading Voice (Windows Native Neural Voices)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VoiceOption {
    /// On Linux: full path to `.onnx`. On macOS/Windows: native system voice name.
    pub id: String,
    pub label: String,
    pub recommended: bool,
}

pub fn is_recommended_piper_model(path_or_name: &str) -> bool {
    let lower = path_or_name.to_lowercase();
    lower.contains("ryan") && lower.contains("medium")
}

/// Lists available reading voices for the current OS:
/// - Linux: installed Piper `.onnx` models (badging `en_US-ryan-medium` as recommended)
/// - macOS: system voices via `say -v ?` (prioritizing Enhanced/Premium/Siri English voices)
/// - Windows: installed Windows OneCore/Natural & SAPI voices via PowerShell
pub fn list_available_voices() -> Vec<VoiceOption> {
    match TtsBackend::current() {
        TtsBackend::PiperLinux => find_installed_voice_models()
            .into_iter()
            .map(|p| {
                let name = Path::new(&p)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| p.clone());
                let recommended = is_recommended_piper_model(&name);
                VoiceOption {
                    id: p,
                    label: name,
                    recommended,
                }
            })
            .collect(),
        TtsBackend::MacOsNative => list_macos_voices(),
        TtsBackend::WindowsNative => list_windows_voices(),
    }
}

fn list_macos_voices() -> Vec<VoiceOption> {
    let Ok(out) = std::process::Command::new("say").args(["-v", "?"]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut voices: Vec<(u8, VoiceOption)> = Vec::new();
    for line in stdout.lines() {
        // Format: "Samantha (Enhanced)   en_US    # Hello..."
        let Some((left, _)) = line.split_once('#') else {
            continue;
        };
        let parts: Vec<&str> = left.split_whitespace().collect();
        if parts.len() < 2 {
            continue;
        }
        let locale = parts[parts.len() - 1];
        if !locale.starts_with("en_") && !locale.starts_with("en-") {
            continue;
        }
        let name = parts[..parts.len() - 1].join(" ");
        let lower = name.to_lowercase();
        let priority = if lower.contains("premium") || lower.contains("siri") {
            0
        } else if lower.contains("enhanced") {
            1
        } else if lower == "samantha" || lower == "alex" || lower == "daniel" {
            2
        } else {
            3
        };
        voices.push((
            priority,
            VoiceOption {
                id: name.clone(),
                label: format!("{name} ({locale})"),
                recommended: false,
            },
        ));
    }
    voices.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.label.cmp(&b.1.label)));
    let mut out: Vec<VoiceOption> = voices.into_iter().take(16).map(|(_, v)| v).collect();
    if let Some(first) = out.first_mut() {
        first.recommended = true;
    }
    out
}

fn list_windows_voices() -> Vec<VoiceOption> {
    let script = r#"
try {
  Add-Type -AssemblyName System.Speech
  $synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
  $synth.GetInstalledVoices() | Where-Object { $_.Enabled } | ForEach-Object {
    $info = $_.VoiceInfo
    if ($info.Culture.Name -like 'en*') {
      Write-Output ($info.Name + '|' + $info.Culture.Name)
    }
  }
} catch {}
"#;
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut voices: Vec<(u8, VoiceOption)> = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        let Some((name, locale)) = trimmed.split_once('|') else {
            continue;
        };
        let lower = name.to_lowercase();
        let priority = if lower.contains("natural") || lower.contains("neural") {
            0
        } else if lower.contains("aria") || lower.contains("guy") || lower.contains("jenny") {
            1
        } else if lower.contains("zira") || lower.contains("david") {
            2
        } else {
            3
        };
        voices.push((
            priority,
            VoiceOption {
                id: name.to_string(),
                label: format!("{name} ({locale})"),
                recommended: false,
            },
        ));
    }
    voices.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.label.cmp(&b.1.label)));
    let mut result: Vec<VoiceOption> = voices.into_iter().take(16).map(|(_, v)| v).collect();
    if let Some(first) = result.first_mut() {
        first.recommended = true;
    }
    result
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsAvailability {
    pub piper_installed: bool,
    pub model_configured: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_model_path: Option<String>,
    pub available_models: Vec<String>,
}

static PIPER_INSTALLED: OnceLock<bool> = OnceLock::new();

pub fn check_piper_available() -> bool {
    *PIPER_INSTALLED.get_or_init(|| {
        if !cfg!(target_os = "linux") {
            return false;
        }
        std::process::Command::new("which")
            .arg("piper")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

pub fn check_voice_model_configured(model_path: &str) -> bool {
    if model_path.trim().is_empty() {
        return false;
    }
    let p = Path::new(model_path);
    let sidecar = PathBuf::from(format!("{model_path}.json"));
    p.exists() && sidecar.exists()
}

pub fn find_installed_voice_models() -> Vec<String> {
    let mut search_dirs: Vec<PathBuf> = vec![
        PathBuf::from("/usr/share/piper-voices"),
        PathBuf::from("/usr/local/share/piper-voices"),
    ];
    if let Some(base) = BaseDirs::new() {
        let home = base.home_dir();
        search_dirs.insert(0, home.join(".local/share/piper-voices"));
        search_dirs.insert(1, home.join(".local/share/piper"));
        search_dirs.push(home.join("piper-voices"));
    }

    let mut models = Vec::new();
    for dir in search_dirs {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("onnx") {
                    let s = path.to_string_lossy().to_string();
                    if check_voice_model_configured(&s) && !models.contains(&s) {
                        models.push(s);
                    }
                }
            }
        }
    }

    models.sort_by(|a, b| {
        let a_ryan = a.to_lowercase().contains("ryan");
        let b_ryan = b.to_lowercase().contains("ryan");
        match (a_ryan, b_ryan) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.cmp(b),
        }
    });
    models
}

struct ActivePlayback {
    piper_pid: Option<u32>,
    aplay_pid: Option<u32>,
    abort: Option<tokio::task::AbortHandle>,
}

#[derive(Clone)]
pub struct TtsManager {
    active: Arc<Mutex<Option<ActivePlayback>>>,
    volume_bits: Arc<AtomicU32>,
    generation: Arc<AtomicU64>,
}

impl Default for TtsManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TtsManager {
    pub fn new() -> Self {
        Self {
            active: Arc::new(Mutex::new(None)),
            volume_bits: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    fn current_volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    pub fn is_available(&self, model_path: Option<&str>) -> TtsAvailability {
        match TtsBackend::current() {
            TtsBackend::PiperLinux => {
                let piper_installed = check_piper_available();
                let available_models = if piper_installed {
                    find_installed_voice_models()
                } else {
                    Vec::new()
                };
                let default_model_path = available_models.first().cloned();
                let effective = model_path
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| default_model_path.clone());
                let model_configured = piper_installed
                    && effective
                        .as_deref()
                        .map(check_voice_model_configured)
                        .unwrap_or(false);
                TtsAvailability {
                    piper_installed,
                    model_configured,
                    default_model_path,
                    available_models,
                }
            }
            TtsBackend::MacOsNative | TtsBackend::WindowsNative => {
                let available_models: Vec<String> =
                    list_available_voices().into_iter().map(|v| v.id).collect();
                let default_model_path = available_models.first().cloned();
                let native_ready = !available_models.is_empty();
                TtsAvailability {
                    piper_installed: native_ready,
                    model_configured: native_ready,
                    default_model_path,
                    available_models,
                }
            }
        }
    }

    fn resolve_model(&self, model_path: Option<&str>) -> Option<String> {
        if let Some(p) = model_path.map(str::trim).filter(|s| !s.is_empty()) {
            if check_voice_model_configured(p) {
                return Some(p.to_string());
            }
        }
        find_installed_voice_models().into_iter().next()
    }

    pub fn kill_all(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.active.lock() {
            if let Some(pb) = guard.take() {
                if let Some(handle) = pb.abort {
                    handle.abort();
                }
                #[cfg(unix)]
                {
                    if let Some(pid) = pb.piper_pid {
                        let _ = std::process::Command::new("kill")
                            .args(["-TERM", &pid.to_string()])
                            .status();
                    }
                    if let Some(pid) = pb.aplay_pid {
                        let _ = std::process::Command::new("kill")
                            .args(["-TERM", &pid.to_string()])
                            .status();
                    }
                }
                #[cfg(not(unix))]
                {
                    let _ = (pb.piper_pid, pb.aplay_pid);
                }
            }
        }
    }

    pub fn set_volume(&self, volume: f32, on_ended: Option<Box<dyn FnOnce() + Send>>) {
        let clamped = volume.clamp(0.0, 1.0);
        self.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
        if clamped <= 0.0 {
            let had_active = self.active.lock().map(|g| g.is_some()).unwrap_or(false);
            if had_active {
                self.kill_all();
                if let Some(cb) = on_ended {
                    cb();
                }
            }
        }
    }

    pub async fn synthesize(&self, text: &str, model_path: Option<&str>) -> Result<Vec<u8>> {
        self.kill_all();
        if text.trim().is_empty() {
            return Err(CoreError::Validation("Empty text".into()));
        }
        let Some(model) = self.resolve_model(model_path) else {
            return Err(CoreError::NotFound("No valid voice model found".into()));
        };

        let mut child = Command::new("piper")
            .args(["--model", &model, "--output_file", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| CoreError::Other(e.to_string()))?;

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes()).await;
        }
        let output = child.wait_with_output().await?;
        if output.status.success() && !output.stdout.is_empty() {
            Ok(output.stdout)
        } else {
            Err(CoreError::Other(format!(
                "Piper exited with code {:?}",
                output.status.code()
            )))
        }
    }

    pub async fn speak<F>(&self, text: &str, model_path: Option<&str>, volume: Option<f32>, on_ended: F)
    where
        F: FnOnce() + Send + 'static,
    {
        self.kill_all();
        if let Some(v) = volume {
            self.volume_bits
                .store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        }
        if text.trim().is_empty() || self.current_volume() <= 0.0 {
            on_ended();
            return;
        }

        // Cross-platform native speech on macOS (`say`) and Windows (PowerShell System.Speech)
        match TtsBackend::current() {
            TtsBackend::MacOsNative => {
                let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
                let mut cmd = Command::new("say");
                if let Some(v) = model_path.map(str::trim).filter(|s| !s.is_empty()) {
                    cmd.args(["-v", v]);
                }
                cmd.arg("--")
                    .arg(text)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .kill_on_drop(true);
                let Ok(mut child) = cmd.spawn() else {
                    on_ended();
                    return;
                };
                let pid = child.id();
                let generation = self.generation.clone();
                let active_ref = self.active.clone();
                if let Ok(mut guard) = self.active.lock() {
                    let join = tokio::spawn(async move {
                        let _ = child.wait().await;
                        let should_notify = {
                            let mut g = active_ref.lock().unwrap_or_else(|e| e.into_inner());
                            if generation.load(Ordering::SeqCst) == gen {
                                *g = None;
                                true
                            } else {
                                false
                            }
                        };
                        if should_notify {
                            on_ended();
                        }
                    });
                    *guard = Some(ActivePlayback {
                        piper_pid: pid,
                        aplay_pid: None,
                        abort: Some(join.abort_handle()),
                    });
                }
                return;
            }
            TtsBackend::WindowsNative => {
                let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
                let vol_pct = (self.current_volume() * 100.0).round().clamp(0.0, 100.0) as u32;
                let voice_name = model_path
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("")
                    .to_string();
                let script = r#"
Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$synth.Volume = [int]$env:ECE_TTS_VOL
if ($env:ECE_TTS_VOICE) { try { $synth.SelectVoice($env:ECE_TTS_VOICE) } catch {} }
$synth.Speak($env:ECE_TTS_TEXT)
"#;
                let mut cmd = Command::new("powershell");
                cmd.args(["-NoProfile", "-NonInteractive", "-Command", script])
                    .env("ECE_TTS_TEXT", text)
                    .env("ECE_TTS_VOICE", &voice_name)
                    .env("ECE_TTS_VOL", vol_pct.to_string())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .kill_on_drop(true);
                #[cfg(target_os = "windows")]
                {
                    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
                }
                let Ok(mut child) = cmd.spawn() else {
                    on_ended();
                    return;
                };
                let pid = child.id();
                let generation = self.generation.clone();
                let active_ref = self.active.clone();
                if let Ok(mut guard) = self.active.lock() {
                    let join = tokio::spawn(async move {
                        let _ = child.wait().await;
                        let should_notify = {
                            let mut g = active_ref.lock().unwrap_or_else(|e| e.into_inner());
                            if generation.load(Ordering::SeqCst) == gen {
                                *g = None;
                                true
                            } else {
                                false
                            }
                        };
                        if should_notify {
                            on_ended();
                        }
                    });
                    *guard = Some(ActivePlayback {
                        piper_pid: pid,
                        aplay_pid: None,
                        abort: Some(join.abort_handle()),
                    });
                }
                return;
            }
            TtsBackend::PiperLinux => {}
        }

        let Some(model) = self.resolve_model(model_path) else {
            on_ended();
            return;
        };

        let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let mut piper = match Command::new("piper")
            .args(["--model", &model, "--output_file", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(_) => {
                on_ended();
                return;
            }
        };

        let mut aplay = match Command::new("aplay")
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(_) => {
                let _ = piper.kill().await;
                on_ended();
                return;
            }
        };

        let piper_pid = piper.id();
        let aplay_pid = aplay.id();
        let text_owned = text.to_string();
        let volume_bits = self.volume_bits.clone();
        let generation = self.generation.clone();
        let active_ref = self.active.clone();

        if let Ok(mut guard) = self.active.lock() {
            let join = tokio::spawn(async move {
                if let Some(mut p_in) = piper.stdin.take() {
                    let _ = p_in.write_all(text_owned.as_bytes()).await;
                }
                if let (Some(mut p_out), Some(mut a_in)) = (piper.stdout.take(), aplay.stdin.take()) {
                    let mut buf = [0u8; 4096];
                    let mut header_bytes_read = 0usize;
                    let mut leftover: Option<u8> = None;

                    while let Ok(n) = p_out.read(&mut buf).await {
                        if n == 0 {
                            break;
                        }
                        let mut chunk = Vec::with_capacity(n + 1);
                        if let Some(b) = leftover.take() {
                            chunk.push(b);
                        }
                        chunk.extend_from_slice(&buf[..n]);

                        let start_offset = if header_bytes_read < 44 {
                            let need = 44 - header_bytes_read;
                            if chunk.len() <= need {
                                header_bytes_read += chunk.len();
                                if a_in.write_all(&chunk).await.is_err() {
                                    break;
                                }
                                continue;
                            } else {
                                header_bytes_read = 44;
                                need
                            }
                        } else {
                            0
                        };

                        let audio_len = chunk.len() - start_offset;
                        if audio_len % 2 != 0 {
                            leftover = chunk.pop();
                        }
                        let vol = f32::from_bits(volume_bits.load(Ordering::Relaxed));
                        for pair in chunk[start_offset..].as_chunks_mut::<2>().0 {
                            let sample = i16::from_le_bytes([pair[0], pair[1]]) as f32;
                            let scaled = (sample * vol).round().clamp(-32768.0, 32767.0) as i16;
                            let bytes = scaled.to_le_bytes();
                            pair[0] = bytes[0];
                            pair[1] = bytes[1];
                        }
                        if a_in.write_all(&chunk).await.is_err() {
                            break;
                        }
                    }
                    if let Some(b) = leftover {
                        let _ = a_in.write_all(&[b]).await;
                    }
                }
                let _ = piper.wait().await;
                let _ = aplay.wait().await;

                let should_notify = {
                    let mut g = active_ref.lock().unwrap_or_else(|e| e.into_inner());
                    if generation.load(Ordering::SeqCst) == gen {
                        *g = None;
                        true
                    } else {
                        false
                    }
                };
                if should_notify {
                    on_ended();
                }
            });

            *guard = Some(ActivePlayback {
                piper_pid,
                aplay_pid,
                abort: Some(join.abort_handle()),
            });
        }
    }
}
