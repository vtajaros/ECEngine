//! Non-blocking pure-Rust UI & study feedback sound player + adaptive Gauntlet
//! dynamic background music engine using `rodio 0.23`, matching Electron's
//! `src/hooks/useSound.ts` and `src/hooks/useGauntletMusic.ts` 1:1.

use std::io::{BufReader, Cursor};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rodio::source::{SineWave, Source, UniformSourceIterator};
use rodio::{ChannelCount, Decoder, SampleRate};

const SFX_PLUS_ONE: &[u8] = include_bytes!("../assets/sounds/plusone.mp3");
const SFX_WRONG: &[u8] = include_bytes!("../assets/sounds/wrong.wav");
const SFX_GAME_OVER: &[u8] = include_bytes!("../assets/sounds/gameover.mp3");
const MUSIC_GAUNTLET_BG: &[u8] = include_bytes!("../assets/sounds/gauntletbg.mp3");
const MUSIC_LOW_HEALTH: &[u8] = include_bytes!("../assets/sounds/lowhealth_quiet.mp3");

#[derive(Debug, Clone, Copy)]
pub enum SoundCue {
    Correct,
    Wrong,
    Flip,
    RoundComplete,
    Finish,
    Tick,
    PlusOne,
    GameOver,
    PomoChime,
    TimerAlarm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicRegion {
    Stealth,
    EnemiesNearby,
    Battle1,
    Battle2,
    Battle3,
    CombatOver,
}

impl MusicRegion {
    /// Exact region timestamps & loop flags from Electron `useGauntletMusic.ts`.
    pub fn bounds(self) -> (f32, f32, bool) {
        match self {
            Self::Stealth => (0.0, 53.0, true),
            Self::EnemiesNearby => (54.0, 78.0, true),
            Self::Battle1 => (78.0, 105.0, true),
            Self::Battle2 => (106.0, 130.0, true),
            Self::Battle3 => (131.0, 157.0, true),
            Self::CombatOver => (158.0, 217.0, false),
        }
    }
}

/// Exact port of Electron `getTimedMusicRegion`.
pub fn timed_music_region(time_remaining_sec: f64, total_duration_sec: f64) -> MusicRegion {
    if total_duration_sec <= 0.0 {
        return MusicRegion::Battle3;
    }
    let effective = (time_remaining_sec - 2.0).max(0.0);
    let pct = (effective / total_duration_sec) * 100.0;
    if pct >= 60.0 {
        MusicRegion::EnemiesNearby
    } else if pct >= 35.0 {
        MusicRegion::Battle1
    } else if pct >= 15.0 {
        MusicRegion::Battle2
    } else {
        MusicRegion::Battle3
    }
}

/// Exact port of Electron `getSurvivalMusicRegion`.
pub fn survival_music_region(lives_left: i64, starting_lives: i64) -> MusicRegion {
    if starting_lives <= 0 {
        return MusicRegion::EnemiesNearby;
    }
    if lives_left <= 1 {
        return MusicRegion::Battle3;
    }
    if lives_left >= starting_lives {
        return MusicRegion::EnemiesNearby;
    }
    let ratio = (lives_left - 1) as f64 / (starting_lives - 1).max(1) as f64;
    if ratio >= 0.66 {
        MusicRegion::Battle1
    } else if ratio >= 0.33 {
        MusicRegion::Battle2
    } else {
        MusicRegion::Battle3
    }
}

#[derive(Debug, Clone)]
enum AudioCommand {
    Sfx(SoundCue),
    PlayMediaFile(PathBuf),
    StopMedia,
    MusicRegion(MusicRegion),
    MusicLowHealth(bool),
    MusicVolume(f32),
    MusicStop,
}

#[derive(Clone)]
struct DecodedTrack {
    samples: Arc<Vec<f32>>,
    channels: ChannelCount,
    sample_rate: SampleRate,
}

fn decode_mp3(bytes: &'static [u8]) -> Option<DecodedTrack> {
    let dec = Decoder::new(Cursor::new(bytes)).ok()?;
    let channels = dec.channels();
    let sample_rate = dec.sample_rate();
    let samples: Vec<f32> = dec.collect();
    if samples.is_empty() {
        return None;
    }
    Some(DecodedTrack {
        samples: Arc::new(samples),
        channels,
        sample_rate,
    })
}

fn decode_mp3_matching(
    bytes: &'static [u8],
    channels: ChannelCount,
    sample_rate: SampleRate,
) -> Option<Arc<Vec<f32>>> {
    let dec = Decoder::new(Cursor::new(bytes)).ok()?;
    let conv = UniformSourceIterator::new(dec, channels, sample_rate);
    let samples: Vec<f32> = conv.collect();
    if samples.is_empty() {
        None
    } else {
        Some(Arc::new(samples))
    }
}

struct RegionVoice {
    pos: usize,
    start: usize,
    end: usize,
    looping: bool,
    gain: f32,
    target_gain: f32,
    gain_step: f32,
    done: bool,
}

impl RegionVoice {
    fn new(
        region: MusicRegion,
        total_len: usize,
        channels: usize,
        sample_rate: usize,
        fade_sec: f32,
    ) -> Self {
        let (s_sec, e_sec, looping) = region.bounds();
        let ch_rate = channels * sample_rate;
        let start = ((s_sec * ch_rate as f32) as usize / channels * channels).min(total_len);
        let end = ((e_sec * ch_rate as f32) as usize / channels * channels)
            .min(total_len)
            .max(start);
        let fade_samples = (fade_sec * ch_rate as f32).max(1.0);
        Self {
            pos: start,
            start,
            end,
            looping,
            gain: 0.0,
            target_gain: 1.0,
            gain_step: 1.0 / fade_samples,
            done: start >= end,
        }
    }

    fn fade_out(&mut self, channels: usize, sample_rate: usize, fade_sec: f32) {
        let fade_samples = (fade_sec * (channels * sample_rate) as f32).max(1.0);
        self.target_gain = 0.0;
        self.gain_step = 1.0 / fade_samples;
    }

    #[inline]
    fn next_sample(&mut self, buf: &[f32]) -> f32 {
        if self.done {
            return 0.0;
        }
        if self.gain < self.target_gain {
            self.gain = (self.gain + self.gain_step).min(self.target_gain);
        } else if self.gain > self.target_gain {
            self.gain = (self.gain - self.gain_step).max(self.target_gain);
            if self.gain <= 0.0001 && self.target_gain <= 0.0 {
                self.done = true;
                return 0.0;
            }
        }
        let s = buf.get(self.pos).copied().unwrap_or(0.0) * self.gain;
        self.pos += 1;
        if self.pos >= self.end {
            if self.looping {
                self.pos = self.start;
            } else {
                self.done = true;
            }
        }
        s
    }
}

struct MusicEngineShared {
    active_region: Option<MusicRegion>,
    active_voice: Option<RegionVoice>,
    outgoing_voice: Option<RegionVoice>,
    low_health_active: bool,
    low_health_pos: usize,
    low_health_gain: f32,
    master_gain: f32,
    target_master_gain: f32,
    user_volume: f32,
}

impl MusicEngineShared {
    fn new() -> Self {
        Self {
            active_region: None,
            active_voice: None,
            outgoing_voice: None,
            low_health_active: false,
            low_health_pos: 0,
            low_health_gain: 0.0,
            master_gain: 0.0,
            target_master_gain: 0.0,
            user_volume: 0.35,
        }
    }
}

struct AdaptiveMusicSource {
    bg: Arc<Vec<f32>>,
    low_health: Option<Arc<Vec<f32>>>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    shared: Arc<Mutex<MusicEngineShared>>,
    enabled: Arc<AtomicBool>,
    music_muted: Arc<AtomicBool>,
    /// Local batched sample ring to minimize lock acquisitions (~10ms chunks).
    chunk: Vec<f32>,
    chunk_pos: usize,
}

impl AdaptiveMusicSource {
    fn new(
        bg: DecodedTrack,
        low_health: Option<Arc<Vec<f32>>>,
        shared: Arc<Mutex<MusicEngineShared>>,
        enabled: Arc<AtomicBool>,
        music_muted: Arc<AtomicBool>,
    ) -> Self {
        Self {
            bg: bg.samples,
            low_health,
            channels: bg.channels,
            sample_rate: bg.sample_rate,
            shared,
            enabled,
            music_muted,
            chunk: Vec::with_capacity(1024),
            chunk_pos: 0,
        }
    }

    fn refill_chunk(&mut self) {
        self.chunk.clear();
        self.chunk_pos = 0;

        let muted = !self.enabled.load(Ordering::Relaxed) || self.music_muted.load(Ordering::Relaxed);
        let ch_rate = (self.channels.get() as usize * self.sample_rate.get() as usize).max(1);
        let lh_step = 1.0 / (0.8 * ch_rate as f32);
        let master_step = 1.0 / (0.35 * ch_rate as f32);

        let Ok(mut st) = self.shared.lock() else {
            self.chunk.resize(1024, 0.0);
            return;
        };

        let target_master = if muted {
            0.0
        } else {
            st.target_master_gain * st.user_volume
        };

        // Fast silence path when stopped and faded out
        if st.master_gain <= 0.0001 && target_master <= 0.0 && st.active_voice.is_none() {
            self.chunk.resize(1024, 0.0);
            return;
        }

        let lh_target = if st.low_health_active && !muted {
            0.42
        } else {
            0.0
        };

        for _ in 0..1024 {
            if st.master_gain < target_master {
                st.master_gain = (st.master_gain + master_step).min(target_master);
            } else if st.master_gain > target_master {
                st.master_gain = (st.master_gain - master_step).max(target_master);
            }

            let mut out = 0.0f32;
            if let Some(ref mut v) = st.active_voice {
                out += v.next_sample(&self.bg);
                if v.done {
                    st.active_voice = None;
                }
            }
            if let Some(ref mut v) = st.outgoing_voice {
                out += v.next_sample(&self.bg);
                if v.done {
                    st.outgoing_voice = None;
                }
            }

            if st.low_health_gain < lh_target {
                st.low_health_gain = (st.low_health_gain + lh_step).min(lh_target);
            } else if st.low_health_gain > lh_target {
                st.low_health_gain = (st.low_health_gain - lh_step).max(lh_target);
            }

            if st.low_health_gain > 0.0005 {
                if let Some(ref lh) = self.low_health {
                    if !lh.is_empty() {
                        let s = lh[st.low_health_pos % lh.len()];
                        st.low_health_pos = (st.low_health_pos + 1) % lh.len();
                        out += s * st.low_health_gain;
                    }
                }
            }

            self.chunk.push((out * st.master_gain).clamp(-0.95, 0.95));
        }
    }
}

impl Iterator for AdaptiveMusicSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.chunk_pos >= self.chunk.len() {
            self.refill_chunk();
        }
        let s = self.chunk[self.chunk_pos];
        self.chunk_pos += 1;
        Some(s)
    }
}

impl Source for AdaptiveMusicSource {
    #[inline]
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    #[inline]
    fn channels(&self) -> ChannelCount {
        self.channels
    }

    #[inline]
    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[derive(Clone)]
pub struct SoundPlayer {
    tx: Sender<AudioCommand>,
    enabled: Arc<AtomicBool>,
    custom_wrong: Arc<AtomicBool>,
    music_muted: Arc<AtomicBool>,
}

impl SoundPlayer {
    pub fn new(initial_enabled: bool, initial_custom_wrong: bool) -> Self {
        let (tx, rx) = mpsc::channel::<AudioCommand>();
        let enabled = Arc::new(AtomicBool::new(initial_enabled));
        let custom_wrong = Arc::new(AtomicBool::new(initial_custom_wrong));
        let music_muted = Arc::new(AtomicBool::new(false));
        let enabled_bg = enabled.clone();
        let custom_wrong_bg = custom_wrong.clone();
        let music_muted_bg = music_muted.clone();

        std::thread::Builder::new()
            .name("ecengine-audio".into())
            .spawn(move || {
                let mut sink_handle = None;
                let mut media_player: Option<rodio::Player> = None;
                let mut music_shared: Option<(Arc<Mutex<MusicEngineShared>>, usize, usize, usize)> =
                    None;
                let mut pending_volume: f32 = 1.0;

                while let Ok(cmd) = rx.recv() {
                    if let AudioCommand::MusicVolume(vol) = cmd {
                        pending_volume = vol.clamp(0.0, 1.0);
                        if let Some((ref shared, _, _, _)) = music_shared {
                            if let Ok(mut st) = shared.lock() {
                                st.user_volume = pending_volume;
                            }
                        }
                        continue;
                    }
                    if sink_handle.is_none() {
                        sink_handle = rodio::DeviceSinkBuilder::open_default_sink().ok();
                    }
                    let Some(ref handle) = sink_handle else {
                        continue;
                    };

                    match cmd {
                        AudioCommand::Sfx(cue) => match cue {
                            // Clean 2-note sine chime (C5 523.25Hz -> E5 659.25Hz) matching useSound.ts
                            SoundCue::Correct => {
                                let n1 = SineWave::new(523.25)
                                    .take_duration(Duration::from_millis(85))
                                    .fade_in(Duration::from_millis(6))
                                    .amplify(0.14);
                                let n2 = SineWave::new(659.25)
                                    .take_duration(Duration::from_millis(190))
                                    .fade_in(Duration::from_millis(6))
                                    .amplify(0.14)
                                    .delay(Duration::from_millis(80));
                                handle.mixer().add(n1);
                                handle.mixer().add(n2);
                            }
                            // Custom wrong.wav ("FAH!") or clean synth low tone (220Hz -> 180Hz)
                            SoundCue::Wrong => {
                                if custom_wrong_bg.load(Ordering::Relaxed) {
                                    if let Ok(src) = Decoder::new(Cursor::new(SFX_WRONG)) {
                                        handle.mixer().add(src.amplify(0.28));
                                        continue;
                                    }
                                }
                                let n1 = SineWave::new(220.0)
                                    .take_duration(Duration::from_millis(100))
                                    .fade_in(Duration::from_millis(5))
                                    .amplify(0.12);
                                let n2 = SineWave::new(180.0)
                                    .take_duration(Duration::from_millis(150))
                                    .fade_in(Duration::from_millis(5))
                                    .amplify(0.10)
                                    .delay(Duration::from_millis(95));
                                handle.mixer().add(n1);
                                handle.mixer().add(n2);
                            }
                            SoundCue::Flip => {
                                let tick = SineWave::new(520.0)
                                    .take_duration(Duration::from_millis(24))
                                    .fade_in(Duration::from_millis(4))
                                    .amplify(0.05);
                                handle.mixer().add(tick);
                            }
                            SoundCue::RoundComplete => {
                                for (idx, freq) in
                                    [523.25f32, 659.25, 783.99].into_iter().enumerate()
                                {
                                    let note = SineWave::new(freq)
                                        .take_duration(Duration::from_millis(if idx == 2 {
                                            220
                                        } else {
                                            95
                                        }))
                                        .fade_in(Duration::from_millis(5))
                                        .amplify(0.13)
                                        .delay(Duration::from_millis(idx as u64 * 90));
                                    handle.mixer().add(note);
                                }
                            }
                            SoundCue::Finish => {
                                for (idx, freq) in
                                    [523.25f32, 659.25, 783.99, 1046.50].into_iter().enumerate()
                                {
                                    let note = SineWave::new(freq)
                                        .take_duration(Duration::from_millis(if idx == 3 {
                                            260
                                        } else {
                                            100
                                        }))
                                        .fade_in(Duration::from_millis(5))
                                        .amplify(0.14)
                                        .delay(Duration::from_millis(idx as u64 * 95));
                                    handle.mixer().add(note);
                                }
                            }
                            SoundCue::Tick => {
                                let tick = SineWave::new(880.0)
                                    .take_duration(Duration::from_millis(55))
                                    .fade_in(Duration::from_millis(3))
                                    .amplify(0.12);
                                handle.mixer().add(tick);
                            }
                            SoundCue::PlusOne => {
                                if let Ok(src) = Decoder::new(Cursor::new(SFX_PLUS_ONE)) {
                                    handle.mixer().add(src.amplify(0.32));
                                }
                            }
                            SoundCue::GameOver => {
                                if let Ok(src) = Decoder::new(Cursor::new(SFX_GAME_OVER)) {
                                    handle.mixer().add(src.amplify(0.32));
                                }
                            }
                            SoundCue::PomoChime => {
                                // Warm 3-note harmonic ascending chime (D5 -> A5 -> D6)
                                for (idx, freq) in [587.33f32, 880.0, 1174.66].into_iter().enumerate() {
                                    let note = SineWave::new(freq)
                                        .take_duration(Duration::from_millis(if idx == 2 {
                                            320
                                        } else {
                                            130
                                        }))
                                        .fade_in(Duration::from_millis(8))
                                        .amplify(0.14)
                                        .delay(Duration::from_millis(idx as u64 * 120));
                                    handle.mixer().add(note);
                                }
                            }
                            SoundCue::TimerAlarm => {
                                // Crisp 3-pulse lab kitchen-timer chime (C6)
                                for idx in 0..3u64 {
                                    let beep = SineWave::new(1046.50)
                                        .take_duration(Duration::from_millis(120))
                                        .fade_in(Duration::from_millis(4))
                                        .amplify(0.16)
                                        .delay(Duration::from_millis(idx * 200));
                                    handle.mixer().add(beep);
                                }
                            }
                        },
                        AudioCommand::PlayMediaFile(path) => {
                            if let Some(prev) = media_player.take() {
                                prev.stop();
                            }
                            if let Ok(file) = std::fs::File::open(&path) {
                                if let Ok(dec) = Decoder::new(BufReader::new(file)) {
                                    let player = rodio::Player::connect_new(handle.mixer());
                                    player.set_volume(0.9);
                                    player.append(dec);
                                    media_player = Some(player);
                                }
                            }
                        }
                        AudioCommand::StopMedia => {
                            if let Some(prev) = media_player.take() {
                                prev.stop();
                            }
                        }
                        AudioCommand::MusicRegion(region) => {
                            if music_shared.is_none() {
                                if let Some(bg) = decode_mp3(MUSIC_GAUNTLET_BG) {
                                    let lh = decode_mp3_matching(
                                        MUSIC_LOW_HEALTH,
                                        bg.channels,
                                        bg.sample_rate,
                                    );
                                    let total_len = bg.samples.len();
                                    let ch = bg.channels.get() as usize;
                                    let sr = bg.sample_rate.get() as usize;
                                    let mut engine = MusicEngineShared::new();
                                    engine.user_volume = pending_volume;
                                    let shared = Arc::new(Mutex::new(engine));
                                    let src = AdaptiveMusicSource::new(
                                        bg,
                                        lh,
                                        shared.clone(),
                                        enabled_bg.clone(),
                                        music_muted_bg.clone(),
                                    );
                                    handle.mixer().add(src);
                                    music_shared = Some((shared, total_len, ch, sr));
                                }
                            }
                            if let Some((ref shared, total_len, ch, sr)) = music_shared {
                                if let Ok(mut st) = shared.lock() {
                                    st.target_master_gain = 0.65;
                                    if st.active_region == Some(region) && st.active_voice.is_some()
                                    {
                                        continue;
                                    }
                                    let fade_sec = 1.8;
                                    if let Some(mut old) = st.active_voice.take() {
                                        old.fade_out(ch, sr, fade_sec);
                                        st.outgoing_voice = Some(old);
                                    }
                                    st.active_region = Some(region);
                                    st.active_voice =
                                        Some(RegionVoice::new(region, total_len, ch, sr, fade_sec));
                                }
                            }
                        }
                        AudioCommand::MusicLowHealth(active) => {
                            if let Some((ref shared, _, _, _)) = music_shared {
                                if let Ok(mut st) = shared.lock() {
                                    st.low_health_active = active;
                                }
                            }
                        }
                        AudioCommand::MusicVolume(vol) => {
                            if let Some((ref shared, _, _, _)) = music_shared {
                                if let Ok(mut st) = shared.lock() {
                                    st.user_volume = vol.clamp(0.0, 1.0);
                                }
                            }
                        }
                        AudioCommand::MusicStop => {
                            if let Some((ref shared, _, ch, sr)) = music_shared {
                                if let Ok(mut st) = shared.lock() {
                                    st.active_region = None;
                                    st.low_health_active = false;
                                    st.target_master_gain = 0.0;
                                    if let Some(mut old) = st.active_voice.take() {
                                        old.fade_out(ch, sr, 0.9);
                                        st.outgoing_voice = Some(old);
                                    }
                                }
                            }
                        }
                    }
                }
            })
            .ok();

        Self {
            tx,
            enabled,
            custom_wrong,
            music_muted,
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn set_custom_wrong(&self, enabled: bool) {
        self.custom_wrong.store(enabled, Ordering::Relaxed);
    }

    pub fn is_music_muted(&self) -> bool {
        self.music_muted.load(Ordering::Relaxed)
    }

    pub fn toggle_music_muted(&self) -> bool {
        let next = !self.music_muted.load(Ordering::Relaxed);
        self.music_muted.store(next, Ordering::Relaxed);
        next
    }

    pub fn play(&self, cue: SoundCue) {
        if self.enabled.load(Ordering::Relaxed) {
            let _ = self.tx.send(AudioCommand::Sfx(cue));
        }
    }

    /// Plays an imported flashcard audio clip (MP3, WAV, OGG Vorbis) non-blockingly,
    /// stopping any previously playing clip first.
    pub fn play_media_file(&self, path: PathBuf) {
        let _ = self.tx.send(AudioCommand::PlayMediaFile(path));
    }

    pub fn stop_media(&self) {
        let _ = self.tx.send(AudioCommand::StopMedia);
    }

    pub fn music_set_region(&self, region: MusicRegion) {
        let _ = self.tx.send(AudioCommand::MusicRegion(region));
    }

    pub fn music_set_low_health(&self, active: bool) {
        let _ = self.tx.send(AudioCommand::MusicLowHealth(active));
    }

    pub fn music_set_volume(&self, volume: f32) {
        let _ = self.tx.send(AudioCommand::MusicVolume(volume.clamp(0.0, 1.0)));
    }

    pub fn music_stop(&self) {
        let _ = self.tx.send(AudioCommand::MusicStop);
    }
}
