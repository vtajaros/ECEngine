use crate::error::{CoreError, Result};
use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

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
                    for pair in chunk[start_offset..].chunks_exact_mut(2) {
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

            if generation.load(Ordering::SeqCst) == gen {
                if let Ok(mut g) = active_ref.lock() {
                    *g = None;
                }
                on_ended();
            }
        });

        if let Ok(mut guard) = self.active.lock() {
            *guard = Some(ActivePlayback {
                piper_pid,
                aplay_pid,
                abort: Some(join.abort_handle()),
            });
        }
    }
}
