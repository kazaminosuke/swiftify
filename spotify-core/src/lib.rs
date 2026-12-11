/*
 * Swiftify, a spotify player for desktop
 * Copyright (C) 2026  shred0s
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[cfg(feature = "spotify")]
use librespot::{
    core::{
        SpotifyId, SpotifyUri, authentication::Credentials, cache::Cache, config::SessionConfig,
        session::Session,
    },
    metadata::{Lyrics, lyrics::SyncType},
    playback::{
        config::{Bitrate, PlayerConfig, VolumeCtrl},
        mixer::{self, Mixer, MixerConfig, VolumeGetter},
        player::{Player, PlayerEvent, PlayerEventChannel},
    },
    protocol::authentication::AuthenticationType,
};
#[cfg(feature = "spotify")]
use serde::Serialize;
use tokio::sync::watch;
#[cfg(feature = "spotify")]
use tokio::time::timeout;

mod analysis;
#[cfg(feature = "spotify")]
mod artist;
mod dsp;
mod file_playback;
#[cfg(feature = "youtube-music")]
mod hearing;
#[cfg(feature = "youtube-music")]
mod http_audio;
#[cfg(feature = "youtube-music")]
mod youtube;
pub mod live_input;
pub mod local;
mod output;
#[cfg(feature = "spotify")]
mod playlist;
mod crossfeed;
mod automix;
mod karaoke;
mod silence;
mod spectrum;

use dsp::{EQ_BAND_COUNT, SharedDsp};
use rodio::Source;
use swiftify_native_audio::media::MediaCancellation;
use file_playback::{OpenedMedia, PlaybackMedia};
use spectrum::{OutputHealth, SharedSpectrum};
#[cfg(feature = "spotify")]
use spectrum::SpectrumSink;

#[cfg(feature = "capi")]
pub mod capi;
#[cfg(feature = "swift")]
mod swift_ffi;

/// the bands the equalizer is built from, so the ui can label its own sliders
/// from the filters that actually run rather than a copy of the list.
pub fn equalizer_frequencies() -> Vec<f32> {
    dsp::EQ_FREQUENCIES.to_vec()
}

pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

struct SpotifyState {
    #[cfg(feature = "spotify")]
    session: Option<Session>,
    #[cfg(feature = "spotify")]
    player: Option<PlayerSlot>,
    #[cfg(feature = "spotify")]
    standby_player: Option<PlayerSlot>,
    #[cfg(feature = "spotify")]
    mixer: Option<Arc<dyn Mixer>>,
    volume: f32,
    #[cfg(feature = "spotify")]
    stream_bitrate: Bitrate,
    #[cfg(feature = "spotify")]
    volume_normalization: bool,
    /// where streamed songs are kept, and the most it may hold in bytes
    #[cfg(feature = "spotify")]
    audio_cache: Option<(String, u64)>,
    local_playback: Option<file_playback::LocalPlayback>,
    /// Device and control thread owned by this core, also used for live PCM.
    local_sink: Option<Arc<output::LocalOutput>>,
    /// a live buffer playing through the file output, and what stops it
    live: Option<(Arc<live_input::LiveBuffer>, Arc<AtomicBool>)>,
}

impl Default for SpotifyState {
    fn default() -> Self {
        Self {
            #[cfg(feature = "spotify")]
            session: None,
            #[cfg(feature = "spotify")]
            player: None,
            #[cfg(feature = "spotify")]
            standby_player: None,
            #[cfg(feature = "spotify")]
            mixer: None,
            volume: 0.75,
            #[cfg(feature = "spotify")]
            stream_bitrate: Bitrate::default(),
            #[cfg(feature = "spotify")]
            volume_normalization: false,
            #[cfg(feature = "spotify")]
            audio_cache: None,
            local_playback: None,
            local_sink: None,
            live: None,
        }
    }
}

#[cfg(feature = "spotify")]
#[derive(Clone)]
struct PlayerSlot {
    #[cfg(feature = "spotify")]
    player: Arc<Player>,
    gain: Arc<AtomicU64>,
    active: Arc<AtomicBool>,
    normalisation: bool,
}

#[cfg(feature = "spotify")]
impl PlayerSlot {
    fn set_gain(&self, gain: f64) {
        self.gain.store(gain.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}

#[cfg(feature = "spotify")]
struct PlayerVolume {
    base: Box<dyn VolumeGetter + Send>,
    gain: Arc<AtomicU64>,
}

#[cfg(feature = "spotify")]
impl VolumeGetter for PlayerVolume {
    fn attenuation_factor(&self) -> f64 {
        self.base.attenuation_factor()
            * f64::from_bits(self.gain.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }
}

#[derive(Default)]
struct PlaybackTimeline {
    position_ms: u32,
    duration_ms: u32,
    is_playing: bool,
    end_of_track: bool,
    observed_at: Option<Instant>,
}

impl PlaybackTimeline {
    /// how long the timeline will keep extrapolating between position updates.
    const STALL_TIMEOUT: Duration = Duration::from_secs(6);

    fn reset(&mut self) {
        *self = Self::default();
    }

    /// true once the player has claimed to be playing for longer than it can
    /// go without reporting a position.
    fn is_stalled(&self) -> bool {
        self.is_playing
            && self
                .observed_at
                .is_some_and(|observed_at| observed_at.elapsed() >= Self::STALL_TIMEOUT)
    }

    fn observe_position(&mut self, position_ms: u32, is_playing: Option<bool>) {
        self.position_ms = position_ms;
        if let Some(is_playing) = is_playing {
            self.is_playing = is_playing;
        }
        self.observed_at = Some(Instant::now());
    }

    fn current_position_ms(&self) -> u32 {
        let elapsed_ms = if self.is_playing {
            self.observed_at
                .map(|observed_at| {
                    observed_at.elapsed().min(Self::STALL_TIMEOUT).as_millis() as u32
                })
                .unwrap_or(0)
        } else {
            0
        };
        let position_ms = self.position_ms.saturating_add(elapsed_ms);

        if self.duration_ms == 0 {
            position_ms
        } else {
            position_ms.min(self.duration_ms)
        }
    }
}

/// what a play request that a newer one replaced ends with
/// (SWIFTIFY_CORE_SUPERSEDED in the c header). never shown: the front end has
/// withdrawn it already, or asks again for the song it still wants.
pub const SUPERSEDED: &str = "the request was replaced by a newer one";

/// what a play request ends with when the service will not give this account
/// the track, or it is nothing that can be played
/// (SWIFTIFY_CORE_UNAVAILABLE in the c header). the front end skips it
pub const UNAVAILABLE: &str = "This song cannot be played.";
/// a crossfade shorter than this is played as a plain change of song
const CROSSFADE_SHORTEST: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Default)]
#[cfg_attr(not(feature = "capi"), allow(dead_code))]
pub(crate) struct PlaybackClock {
    pub(crate) revision: u64,
    pub(crate) position_ms: u32,
    pub(crate) duration_ms: u32,
    pub(crate) submitted_ms: u32,
    pub(crate) latency_ms: Option<u32>,
    pub(crate) local: bool,
    pub(crate) drained: bool,
    pub(crate) input_error: bool,
    /// the input error is the service's refusal
    pub(crate) refused: bool,
}

pub struct SpotifyCore {
    state: Mutex<SpotifyState>,
    /// bumped by every request that changes what plays: each song asked for,
    /// an output rebuilt, a session replaced. a request keeps the number it
    /// started with, and once that is no longer the latest it gives up
    /// without touching either output: requests overlap on the runtime's
    /// workers, and one that finished switching after a newer one had played
    /// its song over the newer one
    playback_generation: watch::Sender<u64>,
    /// held while a request switches the outputs over, so two never
    /// interleave: one clearing the file sink between another's clearing
    /// and its starting left both songs playing
    switching: Mutex<()>,
    opening_output: Mutex<()>,
    clock_revision: AtomicU64,
    #[cfg(feature = "spotify")]
    session_generation: AtomicU64,
    seek_generation: AtomicU64,
    seek_input: Mutex<Option<(u64, MediaCancellation)>>,
    spectrum: SharedSpectrum,
    dsp: SharedDsp,
    timeline: Arc<Mutex<PlaybackTimeline>>,
    local_playback_active: Arc<AtomicBool>,
    volume_normalization: Arc<AtomicBool>,
    /// shortens long silences in files and YouTube Music songs
    skip_silence: Arc<AtomicBool>,
    analysis: analysis::SharedAnalysis,
    automix: automix::Automix,
    /// which replaygain value files play at, and the pre-amp and untagged adjustment
    replay_gain_policy: Mutex<local::ReplayGainPolicy>,
    /// shared with every sink this core builds, streaming and files alike.
    output_health: OutputHealth,
    /// what `analyse_live` has gathered towards the spectrum's next run
    live_analysis: Mutex<live_input::LiveAnalysis>,
}

impl Default for SpotifyCore {
    fn default() -> Self {
        Self::new()
    }
}

/// librespot and the core log through the log crate, which drops everything
/// until a logger is set. this sets one that reads RUST_LOG (Logging.cpp fills
/// it in when logging is on), unless the host set its own first
fn start_logging() {
    let _ = env_logger::Builder::from_default_env().try_init();
}

impl SpotifyCore {
    pub fn new() -> Self {
        start_logging();
        Self {
            state: Mutex::new(SpotifyState::default()),
            playback_generation: watch::Sender::new(0),
            switching: Mutex::new(()),
            opening_output: Mutex::new(()),
            clock_revision: AtomicU64::new(0),
            #[cfg(feature = "spotify")]
            session_generation: AtomicU64::new(0),
            seek_generation: AtomicU64::new(0),
            seek_input: Mutex::new(None),
            spectrum: SharedSpectrum::new(),
            dsp: SharedDsp::new(),
            timeline: Arc::new(Mutex::new(PlaybackTimeline::default())),
            local_playback_active: Arc::new(AtomicBool::new(false)),
            volume_normalization: Arc::new(AtomicBool::new(false)),
            skip_silence: Arc::new(AtomicBool::new(false)),
            analysis: analysis::SharedAnalysis::default(),
            automix: automix::Automix::default(),
            replay_gain_policy: Mutex::new(local::ReplayGainPolicy::default()),
            output_health: OutputHealth::new(),
            live_analysis: Mutex::new(live_input::LiveAnalysis::new()),
        }
    }

    #[cfg(feature = "spotify")]
    fn player_config(bitrate: Bitrate, normalisation: bool) -> PlayerConfig {
        PlayerConfig {
            position_update_interval: Some(Duration::from_secs(1)),
            bitrate,
            normalisation,
            ..PlayerConfig::default()
        }
    }

    #[cfg(feature = "spotify")]
    fn make_player_slot(
        &self,
        session: &Session,
        mixer: &Arc<dyn Mixer>,
        config: PlayerConfig,
        initially_active: bool,
        initial_gain: f64,
    ) -> PlayerSlot {
        let normalisation = config.normalisation;
        let gain = Arc::new(AtomicU64::new(initial_gain.clamp(0.0, 1.0).to_bits()));
        let active = Arc::new(AtomicBool::new(initially_active));
        let volume = PlayerVolume {
            base: mixer.get_soft_volume(),
            gain: Arc::clone(&gain),
        };
        let output_volume: Box<dyn VolumeGetter + Send> = Box::new(PlayerVolume {
            base: mixer.get_soft_volume(),
            gain: Arc::clone(&gain),
        });
        let spectrum = self.spectrum.clone();
        let dsp = self.dsp.clone();
        let health = self.output_health.clone();
        let player = Player::new(config, session.clone(), Box::new(volume), move || {
            Box::new(SpectrumSink::new(spectrum, output_volume, dsp, health))
        });
        tokio::spawn(monitor_player_events(
            player.get_player_event_channel(),
            Arc::clone(&self.timeline),
            Arc::clone(&self.local_playback_active),
            Arc::clone(&active),
        ));
        PlayerSlot {
            player,
            gain,
            active,
            normalisation,
        }
    }

    #[cfg(feature = "spotify")]
    pub async fn connect(&self, access_token: String, client_id: String) -> Result<(), String> {
        self.connect_returning_login(access_token, client_id)
            .await
            .map(|_| ())
    }

    /// connects as `connect` does, and completes with what the session can
    /// log in with again without a token (librespot's reusable credentials),
    /// as json. keeping it means reconnecting never spends the oauth refresh
    /// token, which spotify rotates and revokes once an old one is reused
    #[cfg(feature = "spotify")]
    pub async fn connect_returning_login(
        &self,
        access_token: String,
        client_id: String,
    ) -> Result<String, String> {
        if access_token.trim().is_empty() {
            return Err("access token cannot be empty".to_owned());
        }
        self.connect_with(Credentials::with_access_token(access_token), client_id)
            .await
    }

    /// connects with a login `connect_returning_login` gave, and completes
    /// with the one to keep from then on
    #[cfg(feature = "spotify")]
    pub async fn connect_stored(&self, login: String, client_id: String) -> Result<String, String> {
        let credentials: Credentials = serde_json::from_str(&login)
            .map_err(|error| format!("the saved playback login is damaged: {error}"))?;
        if credentials.auth_type != AuthenticationType::AUTHENTICATION_STORED_SPOTIFY_CREDENTIALS
            || credentials.username.as_deref().is_none_or(str::is_empty)
            || credentials.auth_data.is_empty()
        {
            return Err("the saved playback login is incomplete".to_owned());
        }
        self.connect_with(credentials, client_id).await
    }

    #[cfg(feature = "spotify")]
    async fn connect_with(
        &self,
        credentials: Credentials,
        client_id: String,
    ) -> Result<String, String> {
        let generation = self.session_generation.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        let client_id = client_id.trim();
        if client_id.is_empty() {
            return Err("spotify client ID cannot be empty".to_owned());
        }

        let session_config = SessionConfig {
            client_id: client_id.to_owned(),
            ..SessionConfig::default()
        };

        self.output_health.clear();
        // the songs streamed are kept (still encrypted, as spotify sends them)
        // so playing one again does not fetch it again; the oldest go first
        // once the cache is full. a cache that cannot be made is done without
        let audio_cache = self.lock_state()?.audio_cache.clone();
        let cache = audio_cache.and_then(|(path, limit)| {
            Cache::new(None, None, Some(path.as_str()), Some(limit))
                .map_err(|error| eprintln!("spotify-core: no song cache: {error}"))
                .ok()
        });
        let session = Session::new(session_config, cache);
        session
            .connect(credentials, false)
            .await
            .map_err(|error| format!("failed to connect to spotify: {error}"))?;
        let login = serde_json::to_string(&Credentials {
            username: Some(session.username()),
            auth_type: AuthenticationType::AUTHENTICATION_STORED_SPOTIFY_CREDENTIALS,
            auth_data: session.auth_data(),
        })
        .map_err(|error| format!("could not keep the playback login: {error}"))?;

        let mixer_builder =
            mixer::find(None).ok_or_else(|| "no librespot volume mixer is available".to_owned())?;
        let mixer = mixer_builder(MixerConfig::default())
            .map_err(|error| format!("failed to create volume mixer: {error}"))?;
        let (stream_bitrate, volume_normalization) = {
            let state = self.lock_state()?;
            (state.stream_bitrate, state.volume_normalization)
        };
        let player_config = Self::player_config(stream_bitrate, volume_normalization);
        let player = self.make_player_slot(&session, &mixer, player_config.clone(), true, 1.0);
        let standby = self.make_player_slot(&session, &mixer, player_config, false, 0.0);

        // a request still waiting on the old player would keep it alive, and
        // its song would play beside whatever the new one plays
        let (previous, old_standby, previous_session) = {
            let _switching = self.lock_switching();
            if self.session_generation.load(Ordering::Acquire) != generation {
                session.shutdown();
                return Err(SUPERSEDED.to_owned());
            }
            self.begin_playback_request();
            let mut state = self.lock_state()?;
            mixer.set_volume((state.volume * VolumeCtrl::MAX_VOLUME as f32).round() as u16);
            let previous_session = state.session.replace(session);
            state.mixer = Some(mixer);
            (state.player.replace(player), state.standby_player.replace(standby), previous_session)
        };
        // drop outside the state lock because this may wait on the player thread
        if let Some(previous) = previous {
            previous.player.stop();
            drop(previous);
        }
        if let Some(old_standby) = old_standby {
            old_standby.player.stop();
        }

        if let Some(previous_session) = previous_session {
            previous_session.shutdown();
        }
        Ok(login)
    }

    pub fn disconnect(&self) {
        let switching = self.lock_switching();
        #[cfg(feature = "spotify")]
        self.session_generation.fetch_add(1, Ordering::AcqRel);
        self.begin_playback_request();
        self.clear_local_playback();
        #[cfg(not(feature = "spotify"))]
        if let Ok(mut state) = self.lock_state() {
            state.local_sink = None;
        }
        #[cfg(feature = "spotify")]
        let players = self.lock_state().ok().map(|mut state| {
            let players = (state.player.take(), state.standby_player.take(), state.session.take());
            state.mixer = None;
            state.local_sink = None;
            players
        });
        drop(switching);
        #[cfg(feature = "spotify")]
        if let Some((active, standby, session)) = players {
            if let Some(active) = active {
                active.player.pause();
            }
            if let Some(standby) = standby {
                standby.player.pause();
            }
            if let Some(session) = session {
                session.shutdown();
            }
        }
        self.spectrum.set_enabled(false);
        self.reset_timeline();
    }

    /// overall gain applied before the equalizer, in decibels. offsets the gain
    /// of all audio and normalization.
    pub fn set_preamp_gain(&self, preamp_db: f32) -> Result<(), String> {
        let mut settings = self.dsp.get();
        settings.preamp_db = preamp_db;
        self.dsp.set(settings);
        Ok(())
    }

    /// one gain per band, in decibels, in the order equalizer_frequencies
    /// reports. applied to streaming and file playback alike.
    pub fn set_equalizer(&self, gains_db: Vec<f32>) -> Result<(), String> {
        if gains_db.len() != EQ_BAND_COUNT {
            return Err(format!(
                "the equalizer takes {EQ_BAND_COUNT} gains, not {}",
                gains_db.len()
            ));
        }
        let mut settings = self.dsp.get();
        for (band, gain) in settings.gains_db.iter_mut().zip(gains_db) {
            *band = gain;
        }
        self.dsp.set(settings);
        Ok(())
    }

    /// a parametric profile after the equalizer, as Equalizer APO and AutoEq
    /// write them: `bands` of (kind, frequency, gain, q), kind 0 peaking,
    /// 1 low shelf, 2 high shelf, 3 low pass, 4 high pass. no bands clears it
    pub fn set_parametric_eq(&self, preamp_db: f32, bands: &[[f32; 4]]) -> Result<(), String> {
        if bands.len() > dsp::MAX_PARAMETRIC_BANDS {
            return Err(format!("a parametric profile holds at most {} filters", dsp::MAX_PARAMETRIC_BANDS));
        }
        let mut settings = self.dsp.get();
        for (slot, [kind, frequency, gain_db, q]) in settings.parametric.iter_mut().zip(bands) {
            let kind = dsp::FilterKind::from_code(*kind as u32).ok_or_else(|| "unknown filter kind".to_owned())?;
            *slot = dsp::ParametricBand { kind, frequency: *frequency, gain_db: *gain_db, q: *q };
        }
        settings.parametric_count = bands.len();
        settings.parametric_preamp_db = preamp_db;
        self.dsp.set(settings);
        Ok(())
    }

    /// balance -1 (left) to 1 (right), a mono fold, swapped sides and a
    /// headphone crossfeed level (0 off, 1 default, 2 Chu Moy, 3 Jan Meier)
    pub fn set_channel_mix(&self, balance: f32, mono: bool, swap: bool, crossfeed: u8) -> Result<(), String> {
        let mut settings = self.dsp.get();
        settings.channels = dsp::ChannelMix {
            balance,
            mono,
            swap,
            crossfeed: crossfeed::CrossfeedLevel::from_code(crossfeed),
        };
        self.dsp.set(settings);
        Ok(())
    }

    /// karaoke: how much of the voice is taken out of songs, 0 to 1
    pub fn set_vocal_reduction(&self, strength: f32) -> Result<(), String> {
        let mut settings = self.dsp.get();
        settings.vocal_reduction = strength;
        self.dsp.set(settings);
        Ok(())
    }

    /// tempo is a duration factor: 0.5 takes twice as long. preserves_pitch
    /// off is the slowed or nightcore sound, where the recording is simply
    /// played at another rate.
    pub fn set_playback_shaping(
        &self,
        tempo: f32,
        pitch_semitones: f32,
        preserves_pitch: bool,
    ) -> Result<(), String> {
        let mut settings = self.dsp.get();
        settings.tempo = tempo;
        settings.pitch_semitones = pitch_semitones;
        settings.preserves_pitch = preserves_pitch;
        self.dsp.set(settings);
        Ok(())
    }

    /// checks if the librespot session can still be used
    #[cfg(feature = "spotify")]
    pub fn session_is_valid(&self) -> bool {
        let state = match self.lock_state() {
            Ok(state) => state,
            Err(_) => return false,
        };
        match &state.session {
            Some(session) => !session.is_invalid(),
            None => false,
        }
    }

    /// whether the audio device has stopped taking what we hand it.
    pub fn audio_output_stalled(&self) -> bool {
        if self.output_health.is_stalled() {
            return true;
        }
        // File playback uses a separate sink and does not emit librespot
        // clock events.
        if self.local_playback_active.load(Ordering::Acquire) {
            return self.lock_state().is_ok_and(|state| {
                state.local_sink.as_ref().is_some_and(|sink| sink.is_lost())
            });
        }
        self.timeline
            .lock()
            .map(|timeline| timeline.is_stalled())
            .unwrap_or(false)
    }

    /// rebuilds every audio output this core owns, keeping the spotify session.
    pub async fn restart_audio_output(&self) -> Result<(), String> {
        // whatever was loading belongs to the output being thrown away
        self.begin_playback_request();
        self.output_health.clear();
        self.clear_local_playback();
        self.lock_state()?.local_sink = None;

        #[cfg(feature = "spotify")]
        {
            let (session, mixer, stream_bitrate, volume_normalization) = {
                let state = self.lock_state()?;
                (
                    state.session.clone(),
                    state.mixer.clone(),
                    state.stream_bitrate,
                    state.volume_normalization,
                )
            };
            let (Some(session), Some(mixer)) = (session, mixer) else {
                // nothing streaming to rebuild. the file sink above is enough.
                return Ok(());
            };

            // drop outside the state lock because a stalled output may take time
            // to stop. stopped, not paused: a request still waiting on it keeps it
            // alive a little longer, and a paused load would start if played
            let previous = {
                let mut state = self.lock_state()?;
                (state.player.take(), state.standby_player.take())
            };
            if let Some(previous) = previous.0 {
                previous.player.stop();
                drop(previous);
            }
            if let Some(previous) = previous.1 {
                previous.player.stop();
                drop(previous);
            }

            let player_config = Self::player_config(stream_bitrate, volume_normalization);
            let player = self.make_player_slot(&session, &mixer, player_config.clone(), true, 1.0);
            let standby = self.make_player_slot(&session, &mixer, player_config, false, 0.0);
            let mut state = self.lock_state()?;
            state.player = Some(player);
            state.standby_player = Some(standby);
            self.reset_timeline();
        }
        Ok(())
    }

    /// the number a new request that changes what plays starts with. taken
    /// as the request is made, in the order requests are made, rather than
    /// when its future first runs, which two workers may do the other way
    /// round
    pub fn begin_playback_request(&self) -> u64 {
        let mut ticket = 0;
        self.playback_generation.send_modify(|generation| {
            *generation += 1;
            ticket = *generation;
        });
        self.cancel_seek_input();
        ticket
    }

    #[cfg(feature = "youtube-music")]
    async fn until_replaced(&self, ticket: u64) {
        let mut generation = self.playback_generation.subscribe();
        let _ = generation.wait_for(|current| *current != ticket).await;
    }

    #[cfg(feature = "youtube-music")]
    async fn play_youtube_as(
        self: &Arc<Self>, music: &youtube::YoutubeMusic, id: &str, ticket: u64, quality: youtube::Quality,
        fade: Duration,
    ) -> Result<youtube::StreamFormat, String> {
        let (media, duration, format) = tokio::select! {
            biased;
            _ = self.until_replaced(ticket) => return Err(SUPERSEDED.to_owned()),
            offer = music.media(id, quality) => offer.map_err(|error| match error {
                youtube::YoutubeError::Unavailable => UNAVAILABLE.to_owned(),
                error => error.to_string(),
            })?,
        };
        let core = Arc::clone(self);
        let name = id.to_owned();
        // A cancelled coroutine also has to stop the decoder's blocking open.
        let input = MediaCancellation::default();
        let mut guard = youtube::CancelInput(Some(input.clone()));
        // Like ReplayGain for a file, the gain applies while normalisation is on.
        let gain = youtube::loudness_gain(format.loudness_db);
        let open = tokio::task::spawn_blocking(move || {
            let opened = media.open(input)?;
            core.install_media(&name, media, opened, duration, gain, ticket, fade)
        });
        let result = tokio::select! {
            biased;
            _ = self.until_replaced(ticket) => return Err(SUPERSEDED.to_owned()),
            result = open => result.map_err(|_| "YouTube Music audio worker failed".to_owned())?,
        };
        if result.is_ok() {
            guard.0 = None;
        }
        result.map(|()| format)
    }

    #[cfg(feature = "youtube-music")]
    fn stop_youtube(&self) {
        self.begin_playback_request();
        let _switching = self.lock_switching();
        if self.lock_state().is_ok_and(|state| state.local_playback.as_ref()
            .is_some_and(|playback| !playback.media.is_local()))
        {
            self.clear_local_playback();
        }
    }

    fn is_latest_request(&self, ticket: u64) -> bool {
        *self.playback_generation.borrow() == ticket
    }

    #[cfg(feature = "spotify")]
    pub async fn play_track(&self, spotify_uri: String) -> Result<(), String> {
        let ticket = self.begin_playback_request();
        self.play_track_as(spotify_uri, ticket).await
    }

    /// plays a streamed track for the request numbered `ticket`
    /// (begin_playback_request). a newer request ends it with SUPERSEDED, at
    /// once and without touching the outputs if it has not switched them yet.
    #[cfg(feature = "spotify")]
    pub async fn play_track_as(&self, spotify_uri: String, ticket: u64) -> Result<(), String> {
        let uri = Self::parse_playable_uri(&spotify_uri)?;
        let mut newer = self.playback_generation.subscribe();
        if !self.is_latest_request(ticket) {
            return Err(SUPERSEDED.to_owned());
        }
        let (active, standby) = self.ensure_player_slots()?;
        let player = Arc::clone(&active.player);
        let mut events = player.get_player_event_channel();

        {
            let _switching = self.lock_switching();
            if !self.is_latest_request(ticket) {
                return Err(SUPERSEDED.to_owned());
            }
            self.clear_local_playback();
            self.spectrum.clear();
            active.set_gain(1.0);
            if let Some(standby) = &standby {
                standby.set_gain(0.0);
                standby.player.stop();
            }
            self.reset_timeline();
            player.load(uri.clone(), true, 0);
        }

        loop {
            let event = tokio::select! {
                event = timeout(Duration::from_secs(30), events.recv()) => event
                    .map_err(|_| "timed out while loading the Spotify track".to_owned())?
                    .ok_or_else(|| "the librespot player stopped unexpectedly".to_owned())?,
                _ = newer.wait_for(|generation| *generation != ticket) => {
                    self.release_if_orphaned(&player);
                    return Err(SUPERSEDED.to_owned());
                }
            };
            if !self.is_latest_request(ticket) {
                self.release_if_orphaned(&player);
                return Err(SUPERSEDED.to_owned());
            }

            match event {
                PlayerEvent::Playing { track_id, .. } if track_id == uri => return Ok(()),
                PlayerEvent::Unavailable { track_id, .. } if track_id == uri => {
                    return Err(UNAVAILABLE.to_owned());
                }
                PlayerEvent::Stopped { track_id, .. } if track_id == uri => {
                    return Err("the Spotify track stopped before playback began".to_owned());
                }
                _ => {}
            }
        }
    }

    /// prepares the active player and, when crossfade is enabled, the standby
    /// player so the next track is ready for a normal start or a handoff.
    #[cfg(feature = "spotify")]
    pub fn preload_track(&self, spotify_uri: String, preload_standby: bool) -> Result<(), String> {
        let uri = Self::parse_playable_uri(&spotify_uri)?;
        let normalisation = self.volume_normalization();
        let (active, standby) = self.player_slots()?;
        if active.normalisation == normalisation {
            active.player.preload(uri.clone());
        }
        if preload_standby
            && let Some(standby) = standby
            && standby.normalisation == normalisation
        {
            standby.player.preload(uri);
        }
        Ok(())
    }

    /// loads the next song on the standby player's output and starts an
    /// equal-power fade between the two players once it is ready.
    #[cfg(feature = "spotify")]
    pub async fn crossfade_track_as(
        self: &Arc<Self>,
        spotify_uri: String,
        duration_ms: u32,
        ticket: u64,
    ) -> Result<(), String> {
        let uri = Self::parse_playable_uri(&spotify_uri)?;
        let mut newer = self.playback_generation.subscribe();
        if !self.is_latest_request(ticket) {
            return Err(SUPERSEDED.to_owned());
        }
        if self.local_active()? {
            return Err("crossfade is unavailable for local-file playback".to_owned());
        }
        let (outgoing, incoming) = self.ensure_crossfade_slots()?;
        let mut events = incoming.player.get_player_event_channel();

        {
            let _switching = self.lock_switching();
            if !self.is_latest_request(ticket) {
                return Err(SUPERSEDED.to_owned());
            }
            self.clear_local_playback();
            incoming.set_gain(0.0);
            incoming.player.load(uri.clone(), true, 0);
        }

        let mut duration = 0;
        loop {
            let event = tokio::select! {
                event = timeout(Duration::from_secs(30), events.recv()) => event
                    .map_err(|_| "timed out while loading the Spotify track".to_owned())?
                    .ok_or_else(|| "the standby Spotify player stopped unexpectedly".to_owned())?,
                _ = newer.wait_for(|generation| *generation != ticket) => {
                    incoming.set_gain(0.0);
                    incoming.player.stop();
                    return Err(SUPERSEDED.to_owned());
                }
            };
            if !self.is_latest_request(ticket) {
                incoming.set_gain(0.0);
                incoming.player.stop();
                return Err(SUPERSEDED.to_owned());
            }
            match event {
                PlayerEvent::TrackChanged { audio_item } => duration = audio_item.duration_ms,
                PlayerEvent::Playing { track_id, position_ms, .. } if track_id == uri => {
                    let mut state = self.lock_state()?;
                    if !state.player.as_ref().is_some_and(|slot| Arc::ptr_eq(&slot.player, &outgoing.player))
                        || !state.standby_player.as_ref().is_some_and(|slot| Arc::ptr_eq(&slot.player, &incoming.player))
                    {
                        incoming.set_gain(0.0);
                        incoming.player.stop();
                        return Err(SUPERSEDED.to_owned());
                    }
                    outgoing.active.store(false, Ordering::Release);
                    incoming.active.store(true, Ordering::Release);
                    state.player = Some(incoming.clone());
                    state.standby_player = Some(outgoing.clone());
                    self.spectrum.clear();
                    if let Ok(mut timeline) = self.timeline.lock() {
                        timeline.reset();
                        timeline.duration_ms = duration;
                        timeline.observe_position(position_ms, Some(true));
                    }
                    break;
                }
                PlayerEvent::Unavailable { track_id, .. } if track_id == uri => {
                    incoming.set_gain(0.0);
                    incoming.player.stop();
                    return Err(UNAVAILABLE.to_owned());
                }
                PlayerEvent::Stopped { track_id, .. } if track_id == uri => {
                    incoming.set_gain(0.0);
                    incoming.player.stop();
                    return Err("the Spotify track stopped before playback began".to_owned());
                }
                _ => {}
            }
        }

        let fade_ms = duration_ms.clamp(500, 12_000);
        let core = Arc::clone(self);
        tokio::spawn(async move {
            let started = Instant::now();
            let fade_duration = Duration::from_millis(u64::from(fade_ms));
            loop {
                if !core.is_latest_request(ticket) {
                    incoming.set_gain(1.0);
                    outgoing.set_gain(0.0);
                    outgoing.player.stop();
                    return;
                }
                let progress = (started.elapsed().as_secs_f64() / fade_duration.as_secs_f64()).clamp(0.0, 1.0);
                let angle = progress * std::f64::consts::FRAC_PI_2;
                outgoing.set_gain(angle.cos());
                incoming.set_gain(angle.sin());
                if progress >= 1.0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            outgoing.set_gain(0.0);
            incoming.set_gain(1.0);
            outgoing.player.stop();
        });
        Ok(())
    }

    #[cfg(feature = "spotify")]
    pub fn load_track(&self, spotify_uri: String) -> Result<(), String> {
        self.clear_local_playback();
        let uri = Self::parse_playable_uri(&spotify_uri)?;

        self.spectrum.clear();
        self.reset_timeline();
        self.ensure_player_slots()?.0.player.load(uri, true, 0);
        Ok(())
    }

    pub fn play(&self) -> Result<(), String> {
        if self.local_active()? {
            let sink = self.resolve_live_sink()?;
            if let Ok(mut timeline) = self.timeline.lock() {
                let position = timeline.position_ms;
                timeline.observe_position(position, Some(true));
            }
            sink.play();
            return Ok(());
        }
        #[cfg(feature = "spotify")]
        {
            self.player()?.play();
            Ok(())
        }
        #[cfg(not(feature = "spotify"))]
        Err(spotify_disabled())
    }

    /// pauses both outputs, not only the one in use: a stream still loading
    /// behind a file, or the other way round, must not start up
    /// and play over it
    pub fn pause(&self) -> Result<(), String> {
        self.begin_playback_request();
        let local = self.local_active()?;
        #[cfg(feature = "spotify")]
        let (active, standby, sink) = {
            let state = self.lock_state()?;
            (state.player.clone(), state.standby_player.clone(), state.local_sink.clone())
        };
        #[cfg(not(feature = "spotify"))]
        let sink = {
            if !local {
                return Err(spotify_disabled());
            }
            self.lock_state()?.local_sink.clone()
        };
        if local && let Ok(mut timeline) = self.timeline.lock() {
            let position = timeline.position_ms;
            timeline.observe_position(position, Some(false));
        }
        if let Some(sink) = sink {
            sink.pause();
        }
        #[cfg(feature = "spotify")]
        {
            if let Some(active) = active {
                active.player.pause();
            } else if !local {
                return Err("there is no Spotify player to pause".to_owned());
            }
            if let Some(standby) = standby {
                standby.player.pause();
            }
        }
        self.spectrum.clear();
        Ok(())
    }

    pub fn seek(&self, position_ms: u32) -> Result<(), String> {
        self.seek_as(position_ms, self.begin_seek())
    }

    pub(crate) fn begin_seek(&self) -> (u64, u64) {
        let sequence = self.seek_generation.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        self.cancel_seek_input();
        (sequence, *self.playback_generation.borrow())
    }

    fn cancel_seek_input(&self) {
        if let Ok(mut pending) = self.seek_input.lock()
            && let Some((_, token)) = pending.take()
        {
            token.cancel();
        }
    }

    fn current_seek(&self, (sequence, playback): (u64, u64)) -> bool {
        sequence == self.seek_generation.load(Ordering::Acquire) && self.is_latest_request(playback)
    }

    pub(crate) fn seek_as(&self, position_ms: u32, ticket: (u64, u64)) -> Result<(), String> {
        if !self.current_seek(ticket) {
            return Err(SUPERSEDED.to_owned());
        }
        if self.local_active()? {
            return self.local_seek(position_ms, ticket);
        }
        #[cfg(feature = "spotify")]
        {
            let _switching = self.lock_switching();
            if !self.current_seek(ticket) {
                return Err(SUPERSEDED.to_owned());
            }
            self.player()?.seek(position_ms);
            if let Ok(mut timeline) = self.timeline.lock() {
                timeline.end_of_track = false;
                timeline.observe_position(position_ms, None);
            }
            Ok(())
        }
        #[cfg(not(feature = "spotify"))]
        Err(spotify_disabled())
    }

    pub(crate) fn playback_clock(&self) -> PlaybackClock {
        let ms = |time: Duration| time.as_millis().min(u128::from(u32::MAX)) as u32;
        if let Ok(state) = self.lock_state()
            && let Some(local) = &state.local_playback
        {
            let duration = local.duration_ms.min(u64::from(u32::MAX)) as u32;
            let clamp = |time: u32| if duration == 0 { time } else { time.min(duration) };
            let base = ms(Duration::from_millis(local.base_position_ms));
            let snapshot = state.local_sink.as_ref().and_then(|sink| sink.position(&local.queue));
            let (position, submitted, latency, drained) = snapshot.map_or(
                (base, base, None, false),
                |snap| {
                    let submitted = ms(snap.submitted);
                    let position = if snap.drained {
                        submitted
                    } else if snap.latency.is_some() {
                        snap.audible.map_or(base, ms)
                    } else {
                        submitted
                    };
                    (position, submitted, snap.latency.map(ms), snap.drained)
                }
            );
            return PlaybackClock {
                revision: local.revision,
                position_ms: clamp(position),
                duration_ms: duration,
                submitted_ms: clamp(submitted),
                latency_ms: latency,
                local: true,
                drained,
                input_error: snapshot.is_some_and(|snap| snap.input_error.is_some()),
                refused: snapshot.is_some_and(|snap| snap.input_error == Some(std::io::ErrorKind::PermissionDenied)),
            };
        }
        self.timeline.lock().map_or_else(|_| PlaybackClock::default(), |timeline| {
            let position = timeline.current_position_ms();
            PlaybackClock { position_ms: position, duration_ms: timeline.duration_ms,
                            submitted_ms: position, ..PlaybackClock::default() }
        })
    }

    pub fn playback_position_ms(&self) -> u32 {
        self.playback_clock().position_ms
    }

    pub fn playback_duration_ms(&self) -> u32 {
        self.playback_clock().duration_ms
    }

    pub fn take_end_of_track(&self) -> bool {
        if let Ok(state) = self.lock_state()
            && let Some(local) = &state.local_playback
        {
            return state.local_sink.as_ref().is_some_and(|sink| sink.take_drained(&local.queue));
        }
        self.timeline
            .lock()
            .map(|mut timeline| std::mem::take(&mut timeline.end_of_track))
            .unwrap_or(false)
    }

    pub fn is_playing_local(&self) -> bool {
        self.lock_state()
            .map(|state| state.local_playback.as_ref().is_some_and(|source| source.media.is_local()))
            .unwrap_or(false)
    }

    /// spotify serves 96, 160 or 320 kbps. anything else is refused rather
    /// than silently rounded, so a bad value is visible at the call site.
    #[cfg(feature = "spotify")]
    fn bitrate(kbps: u32) -> Result<Bitrate, String> {
        match kbps {
            96 => Ok(Bitrate::Bitrate96),
            160 => Ok(Bitrate::Bitrate160),
            320 => Ok(Bitrate::Bitrate320),
            other => Err(format!("unsupported bitrate: {other} kbps")),
        }
    }

    /// applies to the next player, since librespot fixes the bitrate when the
    /// player is built. reconnecting playback picks it up.
    #[cfg(feature = "spotify")]
    pub fn set_stream_quality(&self, kbps: u32) -> Result<(), String> {
        let bitrate = Self::bitrate(kbps)?;
        self.lock_state()?.stream_bitrate = bitrate;
        Ok(())
    }

    /// levels loud and quiet songs to a common target: spotify's track gain
    /// and limiter on streams, and replaygain tags on files of the person's own.
    pub fn set_volume_normalization(&self, enabled: bool) -> Result<(), String> {
        self.volume_normalization.store(enabled, Ordering::Relaxed);
        #[cfg(feature = "spotify")]
        {
            self.lock_state()?.volume_normalization = enabled;
        }
        Ok(())
    }

    /// applies to the next file loaded
    pub fn set_replay_gain_policy(&self, prefer_album: bool, preamp_db: f32, untagged_db: f32) -> Result<(), String> {
        *self.replay_gain_policy.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
            local::ReplayGainPolicy::new(prefer_album, preamp_db, untagged_db);
        Ok(())
    }

    /// whether songs are analysed for their waveform, and for their tempo.
    /// A file playing is read through at once for what it was not read for;
    /// a stream is followed from the next song or seek on
    pub fn set_analysis(&self, waveform: bool, tempo: bool) {
        if !self.analysis.set_wanted(waveform, tempo) {
            return;
        }
        let playing = self.lock_state().ok().and_then(|state| {
            state.local_playback.as_ref().map(|playback| (playback.analysis_generation, playback.media.clone()))
        });
        if let Some((generation, PlaybackMedia::File(path))) = playing {
            self.analysis.analyse_file(generation, path);
        }
    }

    /// the waveform and tempo of the song playing, as far as known
    pub(crate) fn analysis(&self) -> analysis::AnalysisSnapshot {
        self.analysis.snapshot()
    }

    /// silences over two seconds, before, inside and after a song, are cut
    /// to half a second at either side. takes effect at once
    pub fn set_skip_silence(&self, enabled: bool) {
        self.skip_silence.store(enabled, Ordering::Relaxed);
    }

    pub fn volume_normalization(&self) -> bool {
        self.volume_normalization.load(Ordering::Relaxed)
    }

    /// keeps streamed songs in `path`, up to `limit_bytes`; an empty path
    /// keeps none. like the bitrate, it applies the next time playback connects
    #[cfg(feature = "spotify")]
    pub fn set_audio_cache(&self, path: String, limit_bytes: u64) -> Result<(), String> {
        self.lock_state()?.audio_cache = (!path.trim().is_empty()).then_some((path, limit_bytes));
        Ok(())
    }

    /// plays what is pushed into `buffer` from now on, through the equalizer
    /// and the spectrum, until something else plays or `stop_live` is called.
    /// a buffer already playing keeps playing undisturbed.
    pub fn play_live(
        &self,
        buffer: Arc<live_input::LiveBuffer>,
        rate: u32,
        channels: u32,
    ) -> Result<(), String> {
        let sink = self.resolve_live_sink()?;
        {
            let state = self.lock_state()?;
            if state.local_playback.is_none()
                && state
                    .live
                    .as_ref()
                    .is_some_and(|(playing, cancel)| Arc::ptr_eq(playing, &buffer) && !cancel.load(Ordering::Relaxed))
                && !sink.empty()
            {
                drop(state);
                sink.play();
                return Ok(());
            }
        }
        let _switching = self.lock_switching();
        // takes over from a file, and from librespot, which must not start
        // a song it was still loading over this
        self.begin_playback_request();
        self.clear_local_playback();
        #[cfg(feature = "spotify")]
        if let Ok((active, standby)) = self.player_slots() {
            active.player.stop();
            if let Some(standby) = standby {
                standby.set_gain(0.0);
                standby.player.stop();
            }
        }
        let cancel = Arc::new(AtomicBool::new(false));
        buffer.clear();
        let source = live_input::LiveSource::new(
            Arc::clone(&buffer),
            rate,
            channels,
            Arc::clone(&cancel),
            self.dsp.clone(),
            self.spectrum.clone(),
        );
        sink.stop();
        sink.append(source)?;
        sink.play();
        if let Some((_, previous)) = self.lock_state()?.live.replace((buffer, cancel)) {
            previous.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    /// the rate the file output runs at, opening it if it is not yet: live
    /// audio recorded at it plays without being resampled. 0 if there is none
    pub fn output_rate(&self) -> u32 {
        self.resolve_live_sink().map(|sink| sink.rate()).unwrap_or(0)
    }

    /// stops playing a live buffer, if one is
    pub fn stop_live(&self) {
        let Ok(live) = self.lock_state().map(|mut state| state.live.take()) else {
            return;
        };
        if let Some((_, cancel)) = live {
            cancel.store(true, Ordering::Relaxed);
            if let Ok(sink) = self.resolve_live_sink() {
                sink.stop();
            }
            self.spectrum.clear();
        }
    }

    /// plays a music file of the person's own, from anywhere on disk
    pub async fn play_file(&self, path: String) -> Result<(), String> {
        let ticket = self.begin_playback_request();
        self.play_file_as(path, ticket, Duration::ZERO).await
    }

    /// `fade`, when not zero, overlaps the file with the song playing from a
    /// file or YouTube Music (see `install_media`)
    pub async fn play_file_as(&self, path: String, ticket: u64, fade: Duration) -> Result<(), String> {
        if !self.is_latest_request(ticket) {
            return Err(SUPERSEDED.to_owned());
        }
        let path = PathBuf::from(path);
        if !path.is_file() {
            return Err(format!("{} is no longer there", path.display()));
        }
        self.play_path_as(path, ticket, fade)
    }

    fn play_path_as(&self, path: PathBuf, ticket: u64, fade: Duration) -> Result<(), String> {
        let media = PlaybackMedia::File(path.clone());
        let opened = media.open(MediaCancellation::default())?;
        let duration_ms = opened.decoder.total_duration()
            .map(|d| d.as_millis() as u64)
            .or_else(|| local::measure_duration_ms(&path))
            .unwrap_or(0);
        let policy = *self.replay_gain_policy.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let replay_gain = local::replay_gain(&path, policy);
        self.install_media(&path.to_string_lossy(), media, opened, duration_ms, replay_gain, ticket, fade)
    }

    /// whether a song that crossfades into another meets its beat
    pub fn set_automix(&self, wanted: bool) {
        self.automix.set_wanted(wanted);
    }

    #[cfg(feature = "youtube-music")]
    pub(crate) fn automix(&self) -> automix::Automix {
        self.automix.clone()
    }

    /// the file that plays next: how it opens is heard ahead of its turn
    pub fn prepare_file(self: &Arc<Self>, path: String) {
        if !self.automix.is_wanted() {
            return;
        }
        let automix = self.automix.clone();
        let _ = std::thread::Builder::new()
            .name("swiftify-opening".to_owned())
            .spawn(move || {
                let media = PlaybackMedia::File(PathBuf::from(&path));
                automix.listen(&path, &media, &MediaCancellation::default());
            });
    }

    /// where a song known to its end is last heard, in ms; 0 if it isn't
    pub fn last_sound_ms(&self) -> u64 {
        self.analysis.last_sound_ms().unwrap_or(0)
    }

    /// how long a crossfade of up to `requested` into the next song runs,
    /// if the song playing now is a file or a YouTube Music song that is
    /// still sounding: what is left of it when that is close to `requested`,
    /// so it fades out to its own end
    fn crossfade_length(&self, requested: Duration) -> Option<Duration> {
        if requested.is_zero() {
            return None;
        }
        let clock = self.playback_clock();
        let sink = self.lock_state().ok()?.local_sink.clone()?;
        if !clock.local || clock.drained || clock.duration_ms == 0 || !sink.is_playing() {
            return None;
        }
        let left = Duration::from_millis(u64::from(clock.duration_ms.saturating_sub(clock.position_ms)));
        let length = if left <= requested.saturating_mul(3) / 2 { left } else { requested };
        (length >= CROSSFADE_SHORTEST).then_some(length)
    }

    #[allow(clippy::too_many_arguments)]
    fn install_media(
        &self, name: &str, media: PlaybackMedia, opened: OpenedMedia, duration_ms: u64, replay_gain: f32, ticket: u64,
        fade: Duration,
    ) -> Result<(), String> {
        let duration_ms = if duration_ms == 0 {
            opened.decoder.total_duration().map_or(0, |duration| duration.as_millis() as u64)
        } else { duration_ms };
        let _switching = self.lock_switching();
        if !self.is_latest_request(ticket) || opened.cancellation.is_cancelled() {
            return Err(SUPERSEDED.to_owned());
        }
        let sink = self.resolve_live_sink()?;
        let fade = self.crossfade_length(fade);
        // worked out before the song playing is forgotten
        let entry = fade.and_then(|_| {
            let position = f64::from(self.playback_clock().submitted_ms) / 1000.0;
            self.automix.entry(name, &self.analysis, position, f64::from(self.dsp.get().tempo))
        });
        let meeting = entry.and_then(|entry| entry.beats);
        // a mix lasts whole beats
        let fade = fade.map(|length| match meeting {
            Some(meeting) => {
                let beats = (length.as_secs_f64() / meeting.beat()).floor() - 1.0;
                Duration::from_secs_f64(beats.max(4.0) * meeting.beat()).min(length)
            }
            None => length,
        });
        let start = entry.zip(fade).map(|(entry, hold)| file_playback::Start { from: entry.from, rate: entry.rate, hold });
        let from = start.map_or(Duration::ZERO, |start| start.from);
        let analysed = Arc::new(AtomicBool::new(true));
        // a file is read through on its own; a stream is followed as it plays
        let analysis_generation = self.analysis.begin(duration_ms);
        let tap = (self.analysis.is_enabled() && !media.is_local())
            .then(|| self.analysis.tap(analysis_generation, sink.rate(), from));
        let source = self.prepare_local(
            &sink, opened, from, replay_gain, media.is_local(), Arc::clone(&analysed), tap, start,
        )?;
        if self.analysis.is_enabled()
            && let PlaybackMedia::File(path) = &media
        {
            self.analysis.analyse_file(analysis_generation, path.clone());
        }
        if !self.is_latest_request(ticket) {
            return Err(SUPERSEDED.to_owned());
        }
        self.local_playback_active.store(true, Ordering::Release);
        #[cfg(feature = "spotify")]
        if let Ok((active, standby)) = self.player_slots() {
            active.player.stop();
            if let Some(standby) = standby {
                standby.set_gain(0.0);
                standby.player.stop();
            }
        }

        if fade.is_none() {
            sink.pause();
        }
        self.reset_timeline();
        let previous = {
            let mut state = self.lock_state()?;
            if let Some((_, cancel)) = state.live.take() {
                cancel.store(true, Ordering::Release);
            }
            let outgoing = state.local_playback.replace(file_playback::LocalPlayback {
                media,
                duration_ms,
                queue: Arc::clone(&source.queue),
                base_position_ms: from.as_millis() as u64,
                replay_gain,
                revision: self.next_clock_revision(),
                analysed,
                analysis_generation,
            });
            match (fade, outgoing) {
                (Some(length), Some(outgoing)) => {
                    // the visualizers follow the song coming in
                    outgoing.analysed.store(false, Ordering::Relaxed);
                    sink.crossfade(source, length, meeting)
                }
                _ => sink.install(source),
            }
        };
        drop(previous);

        sink.play();
        Ok(())
    }

    fn next_clock_revision(&self) -> u64 {
        self.clock_revision.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_local(
        &self,
        sink: &output::LocalOutput,
        opened: OpenedMedia,
        offset: Duration,
        replay_gain: f32,
        local: bool,
        analysed: Arc<AtomicBool>,
        analysis_tap: Option<analysis::AnalysisTap>,
        start: Option<file_playback::Start>,
    ) -> Result<output::OutputSource, String> {
        let rate = sink.rate();
        let mut source = file_playback::LocalTrackSource::new(
            opened.decoder, self.spectrum.clone(), rate, offset, self.dsp.clone(), replay_gain,
            Arc::clone(&self.volume_normalization), analysed, Arc::clone(&self.skip_silence), analysis_tap, start,
        );
        sink.prepare_media(
            offset, rate as usize / if local { 16 } else { 2 },
            move |frames| source.read(frames), opened.cancellation, opened.failure,
        )
    }

    pub fn set_volume(&self, volume: f32) -> Result<(), String> {
        if !volume.is_finite() {
            return Err("volume must be a finite number".to_owned());
        }
        let volume = volume.clamp(0.0, 1.0);
        let mut state = self.lock_state()?;
        // remember the desired gain even before either audio output exists.
        state.volume = volume;
        #[cfg(feature = "spotify")]
        if let Some(mixer) = &state.mixer {
            mixer.set_volume((volume * VolumeCtrl::MAX_VOLUME as f32).round() as u16);
        }
        if let Some(sink) = &state.local_sink {
            sink.set_volume(volume);
        }
        Ok(())
    }

    pub fn volume(&self) -> f32 {
        self.lock_state().map(|state| state.volume).unwrap_or(0.75)
    }

    #[cfg(feature = "spotify")]
    pub async fn lyrics_json(&self, spotify_uri: String) -> Result<String, String> {
        let uri = Self::parse_playable_uri(&spotify_uri)?;
        let track_id = SpotifyId::try_from(&uri)
            .map_err(|error| format!("invalid Spotify track for lyrics: {error}"))?;
        let lyrics = Lyrics::get(&self.session()?, &track_id)
            .await
            .map_err(|error| format!("Spotify lyrics are unavailable: {error}"))?;
        let payload = LyricsPayload::from(lyrics);

        serde_json::to_string(&payload)
            .map_err(|error| format!("failed to encode Spotify lyrics: {error}"))
    }

    /// a playlist's songs read through the session, as json shaped like the
    /// web api's items page. works for a playlist someone else made, which the
    /// web api no longer gives the songs of
    #[cfg(feature = "spotify")]
    pub async fn playlist_json(&self, playlist_uri: String) -> Result<String, String> {
        playlist::playlist_json(&self.session()?, &playlist_uri).await
    }

    /// an artist's top songs read through the session, as json shaped like
    /// the web api's top tracks response, which spotify took away
    #[cfg(feature = "spotify")]
    pub async fn artist_top_tracks_json(&self, artist_uri: String) -> Result<String, String> {
        artist::artist_top_tracks_json(&self.session()?, &artist_uri).await
    }

    pub fn spectrum_levels(&self) -> Vec<f32> {
        self.spectrum.levels()
    }

    /// `spectrum_levels` into a caller's buffer, so a per-frame poll allocates nothing.
    pub fn copy_spectrum_levels(&self, out: &mut [f32]) -> usize {
        self.spectrum.copy_levels(out)
    }

    pub fn set_spectrum_enabled(&self, enabled: bool) {
        self.spectrum.set_enabled(enabled);
    }

    /// hands the spectrum audio another program plays to the speakers by
    /// itself: interleaved stereo, at `output_gain` of its full level. only
    /// the visualizers see it; nothing of it is played
    pub fn analyse_live(&self, samples: &[f32], output_gain: f64) {
        let mut analysis = self.live_analysis.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        analysis.feed(&self.spectrum, samples, output_gain);
    }

    /// the switch lock guards no data, so a panic while it was held leaves
    /// nothing inconsistent behind it
    fn lock_switching(&self) -> std::sync::MutexGuard<'_, ()> {
        self.switching
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// a player a request was waiting on that has since been replaced, by a
    /// rebuilt output or a new session, would play on unheard of: stop it
    #[cfg(feature = "spotify")]
    fn release_if_orphaned(&self, player: &Arc<Player>) {
        let retained = self.lock_state().ok().is_some_and(|state| {
            state.player.as_ref().is_some_and(|slot| Arc::ptr_eq(&slot.player, player))
                || state.standby_player.as_ref().is_some_and(|slot| Arc::ptr_eq(&slot.player, player))
        });
        if !retained {
            player.stop();
        }
    }

    fn lock_state(&self) -> Result<std::sync::MutexGuard<'_, SpotifyState>, String> {
        self.state
            .lock()
            .map_err(|_| "spotify player state is unavailable".to_owned())
    }

    #[cfg(feature = "spotify")]
    fn player(&self) -> Result<Arc<Player>, String> {
        Ok(Arc::clone(&self.player_slots()?.0.player))
    }

    #[cfg(feature = "spotify")]
    fn player_slots(&self) -> Result<(PlayerSlot, Option<PlayerSlot>), String> {
        let state = self.lock_state()?;

        if state.session.is_none() {
            return Err("not connected to spotify".to_owned());
        }

        let active = state.player.clone().ok_or_else(|| "spotify player is not initialized".to_owned())?;
        Ok((active, state.standby_player.clone()))
    }

    /// returns the active and standby slots, rebuilding either whose
    /// normalisation setting no longer matches `volume_normalization`.
    #[cfg(feature = "spotify")]
    fn ensure_player_slots(&self) -> Result<(PlayerSlot, Option<PlayerSlot>), String> {
        let (session, mixer, bitrate, normalisation, needs_active, needs_standby) = {
            let state = self.lock_state()?;
            let session = state
                .session
                .clone()
                .ok_or_else(|| "not connected to spotify".to_owned())?;
            let active = state
                .player
                .clone()
                .ok_or_else(|| "spotify player is not initialized".to_owned())?;
            let standby = state.standby_player.clone();
            let normalisation = state.volume_normalization;
            let needs_active = active.normalisation != normalisation;
            let needs_standby = standby
                .as_ref()
                .is_some_and(|slot| slot.normalisation != normalisation);
            if !needs_active && !needs_standby {
                return Ok((active, standby));
            }
            let mixer = state
                .mixer
                .clone()
                .ok_or_else(|| "spotify player is not initialized".to_owned())?;
            (
                session,
                mixer,
                state.stream_bitrate,
                normalisation,
                needs_active,
                needs_standby,
            )
        };
        let config = Self::player_config(bitrate, normalisation);
        let new_active =
            needs_active.then(|| self.make_player_slot(&session, &mixer, config.clone(), true, 1.0));
        let new_standby =
            needs_standby.then(|| self.make_player_slot(&session, &mixer, config, false, 0.0));
        let (old_active, old_standby, active, standby) = {
            let mut state = self.lock_state()?;
            let old_active = new_active.and_then(|slot| state.player.replace(slot));
            let old_standby = new_standby.and_then(|slot| state.standby_player.replace(slot));
            let active = state
                .player
                .clone()
                .ok_or_else(|| "spotify player is not initialized".to_owned())?;
            (old_active, old_standby, active, state.standby_player.clone())
        };
        if let Some(old) = old_active {
            old.active.store(false, Ordering::Release);
            old.player.stop();
        }
        if let Some(old) = old_standby {
            old.active.store(false, Ordering::Release);
            old.player.stop();
        }
        Ok((active, standby))
    }

    #[cfg(feature = "spotify")]
    fn ensure_crossfade_slots(&self) -> Result<(PlayerSlot, PlayerSlot), String> {
        let (session, mixer, bitrate, normalisation, outgoing) = {
            let state = self.lock_state()?;
            let outgoing = state
                .player
                .clone()
                .ok_or_else(|| "Spotify player is not initialized".to_owned())?;
            let incoming = state
                .standby_player
                .clone()
                .ok_or_else(|| "standby Spotify player is not initialized".to_owned())?;
            let normalisation = state.volume_normalization;
            if incoming.normalisation == normalisation {
                return Ok((outgoing, incoming));
            }
            let session = state
                .session
                .clone()
                .ok_or_else(|| "not connected to spotify".to_owned())?;
            let mixer = state
                .mixer
                .clone()
                .ok_or_else(|| "Spotify player is not initialized".to_owned())?;
            (session, mixer, state.stream_bitrate, normalisation, outgoing)
        };
        let config = Self::player_config(bitrate, normalisation);
        let new_standby = self.make_player_slot(&session, &mixer, config, false, 0.0);
        let old_standby = {
            let mut state = self.lock_state()?;
            state.standby_player.replace(new_standby.clone())
        };
        if let Some(old) = old_standby {
            old.active.store(false, Ordering::Release);
            old.player.stop();
        }
        Ok((outgoing, new_standby))
    }

    #[cfg(feature = "spotify")]
    fn session(&self) -> Result<Session, String> {
        self.lock_state()?
            .session
            .clone()
            .ok_or_else(|| "not connected to spotify".to_owned())
    }

    fn local_active(&self) -> Result<bool, String> {
        Ok(self.lock_state()?.local_playback.is_some())
    }

    fn resolve_live_sink(&self) -> Result<Arc<output::LocalOutput>, String> {
        let _opening = self.opening_output.lock()
            .map_err(|_| "the audio output for files is unavailable".to_owned())?;
        if let Some(sink) = &self.lock_state()?.local_sink {
            return Ok(Arc::clone(sink));
        }
        let sink = Arc::new(output::LocalOutput::open().ok_or_else(|| {
            self.output_health.mark_stalled();
            "no audio output device is available".to_owned()
        })?);
        let mut state = self.lock_state()?;
        sink.set_volume(state.volume);
        state.local_sink = Some(Arc::clone(&sink));
        Ok(sink)
    }

    fn clear_local_playback(&self) {
        let sink = match self.lock_state() {
            Ok(mut state) => {
                state.local_playback.take();
                if let Some((_, cancel)) = state.live.take() {
                    cancel.store(true, Ordering::Release);
                }
                state.local_sink.clone()
            }
            Err(_) => return,
        };
        if let Some(sink) = sink {
            sink.stop();
        }
        self.local_playback_active.store(false, Ordering::Release);
    }

    fn local_seek(&self, position_ms: u32, ticket: (u64, u64)) -> Result<(), String> {
        let playback = self.lock_state()?.local_playback.clone()
            .ok_or_else(|| "no local playback is active".to_owned())?;
        let duration = playback.duration_ms;
        let target = if duration == 0 { u64::from(position_ms) } else { u64::from(position_ms).min(duration) };
        let offset = Duration::from_millis(target);
        let input = MediaCancellation::default();
        {
            let mut pending = self.seek_input.lock().map_err(|_| "audio seek is unavailable".to_owned())?;
            if !self.current_seek(ticket) {
                return Err(SUPERSEDED.to_owned());
            }
            if let Some((_, previous)) = pending.replace((ticket.0, input.clone())) {
                previous.cancel();
            }
        }
        let local = playback.media.is_local();
        let opened = (|| {
            let mut opened = playback.media.open(input.clone())?;
            if target == 0 {
                return Ok(opened);
            }
            let seek = opened.decoder.try_seek(offset);
            if seek.is_ok() && opened.seek_failure.kind().is_none() && opened.failure.kind().is_none() {
                return Ok(opened);
            }
            if !local && [&opened.seek_failure, &opened.failure]
                .iter().any(|failure| failure.kind() == Some(std::io::ErrorKind::PermissionDenied))
            {
                return Err("YouTube Music stopped sending this song.".to_owned());
            }
            if !local {
                return Err("Could not seek within the YouTube Music stream.".to_owned());
            }
            // A failed local demuxer seek need not preserve its cursor.
            let mut opened = playback.media.open(input)?;
            let mut remaining = target * u64::from(opened.decoder.sample_rate()) / 1_000
                * u64::from(opened.decoder.channels());
            while remaining > 0 {
                if !self.current_seek(ticket) {
                    return Err(SUPERSEDED.to_owned());
                }
                let count = remaining.min(8_192) as usize;
                if opened.decoder.by_ref().take(count).count() < count {
                    return Err("local seek exceeds the end of the file".to_owned());
                }
                remaining -= count as u64;
            }
            Ok(opened)
        })();
        if let Ok(mut pending) = self.seek_input.lock()
            && pending.as_ref().is_some_and(|(sequence, _)| *sequence == ticket.0)
        {
            pending.take();
        }
        if !self.current_seek(ticket) {
            return Err(SUPERSEDED.to_owned());
        }
        let opened = opened?;

        let _switching = self.lock_switching();
        if !self.current_seek(ticket) {
            return Err(SUPERSEDED.to_owned());
        }
        let sink = self.resolve_live_sink()?;
        let tap = (self.analysis.is_enabled() && !local)
            .then(|| self.analysis.tap(playback.analysis_generation, sink.rate(), offset));
        let source = self.prepare_local(
            &sink, opened, offset, playback.replay_gain, local, Arc::clone(&playback.analysed), tap, None,
        )?;
        let mut state = self.lock_state()?;
        if !self.current_seek(ticket) || state.local_playback.as_ref()
            .is_none_or(|current| current.revision != playback.revision)
        {
            return Err(SUPERSEDED.to_owned());
        }
        state.local_playback = Some(file_playback::LocalPlayback {
            queue: Arc::clone(&source.queue),
            base_position_ms: target,
            revision: self.next_clock_revision(),
            ..playback
        });
        let previous = sink.install(source);
        drop(state);
        drop(previous);
        self.spectrum.clear();
        Ok(())
    }

    fn reset_timeline(&self) {
        if let Ok(mut timeline) = self.timeline.lock() {
            timeline.reset();
        }
    }

    #[cfg(feature = "spotify")]
    fn parse_playable_uri(spotify_uri: &str) -> Result<SpotifyUri, String> {
        let uri = SpotifyUri::from_uri(spotify_uri)
            .map_err(|error| format!("invalid spotify uri: {error}"))?;

        if !uri.is_playable() {
            return Err(format!(
                "spotify uri is not directly playable: {spotify_uri}"
            ));
        }

        Ok(uri)
    }
}

#[cfg(not(feature = "spotify"))]
fn spotify_disabled() -> String {
    "Spotify support is disabled in this build".to_owned()
}

#[cfg(all(feature = "capi", not(feature = "spotify")))]
impl SpotifyCore {
    pub fn session_is_valid(&self) -> bool {
        false
    }

    pub async fn connect_returning_login(&self, _: String, _: String) -> Result<String, String> {
        Err(spotify_disabled())
    }

    pub async fn connect_stored(&self, _: String, _: String) -> Result<String, String> {
        Err(spotify_disabled())
    }

    pub async fn play_track_as(&self, _: String, ticket: u64) -> Result<(), String> {
        Err(if self.is_latest_request(ticket) { spotify_disabled() } else { SUPERSEDED.to_owned() })
    }

    pub async fn crossfade_track_as(&self, _: String, _: u32, _: u64) -> Result<(), String> {
        Err(spotify_disabled())
    }

    pub fn preload_track(&self, _: String, _: bool) -> Result<(), String> {
        Err(spotify_disabled())
    }

    pub fn set_stream_quality(&self, _: u32) -> Result<(), String> {
        Err(spotify_disabled())
    }

    pub fn set_audio_cache(&self, _: String, _: u64) -> Result<(), String> {
        Err(spotify_disabled())
    }

    pub async fn lyrics_json(&self, _: String) -> Result<String, String> {
        Err(spotify_disabled())
    }

    pub async fn playlist_json(&self, _: String) -> Result<String, String> {
        Err(spotify_disabled())
    }

    pub async fn artist_top_tracks_json(&self, _: String) -> Result<String, String> {
        Err(spotify_disabled())
    }
}

#[cfg(feature = "spotify")]
async fn monitor_player_events(
    mut events: PlayerEventChannel,
    timeline: Arc<Mutex<PlaybackTimeline>>,
    local_playback_active: Arc<AtomicBool>,
    slot_active: Arc<AtomicBool>,
) {
    while let Some(event) = events.recv().await {
        // the connected librespot player remains alive while a file of the
        // person's own is playing. ignore its late position/end events so they cannot advance
        // the local playback queue after a seek.
        if local_playback_active.load(Ordering::Acquire) || !slot_active.load(Ordering::Acquire) {
            continue;
        }
        let Ok(mut timeline) = timeline.lock() else {
            continue;
        };
        if local_playback_active.load(Ordering::Acquire) || !slot_active.load(Ordering::Acquire) {
            continue;
        }

        match event {
            PlayerEvent::Loading { position_ms, .. } => {
                timeline.observe_position(position_ms, Some(false));
            }
            PlayerEvent::Playing { position_ms, .. }
            | PlayerEvent::PositionChanged { position_ms, .. }
            | PlayerEvent::PositionCorrection { position_ms, .. } => {
                timeline.observe_position(position_ms, Some(true));
            }
            PlayerEvent::Paused { position_ms, .. } => {
                timeline.observe_position(position_ms, Some(false));
            }
            PlayerEvent::Seeked { position_ms, .. } => {
                timeline.observe_position(position_ms, None);
            }
            PlayerEvent::TrackChanged { audio_item } => {
                timeline.duration_ms = audio_item.duration_ms;
            }
            PlayerEvent::EndOfTrack { .. } => {
                timeline.position_ms = timeline.duration_ms;
                timeline.is_playing = false;
                timeline.end_of_track = true;
                timeline.observed_at = Some(Instant::now());
            }
            PlayerEvent::Stopped { .. } => {
                timeline.is_playing = false;
                timeline.observed_at = Some(Instant::now());
            }
            _ => {}
        }
    }
}

#[cfg(feature = "spotify")]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LyricsPayload {
    language: String,
    provider: String,
    sync_type: String,
    lines: Vec<LyricsLinePayload>,
    colors: LyricsColorsPayload,
}

#[cfg(feature = "spotify")]
impl From<Lyrics> for LyricsPayload {
    fn from(lyrics: Lyrics) -> Self {
        Self {
            language: lyrics.lyrics.language,
            provider: lyrics.lyrics.provider_display_name,
            sync_type: match lyrics.lyrics.sync_type {
                SyncType::Unsynced => "unsynced".to_owned(),
                SyncType::LineSynced => "lineSynced".to_owned(),
            },
            lines: lyrics
                .lyrics
                .lines
                .into_iter()
                .map(|line| LyricsLinePayload {
                    start_time_ms: line.start_time_ms.parse().unwrap_or(0),
                    end_time_ms: line.end_time_ms.parse().unwrap_or(0),
                    words: line.words,
                })
                .collect(),
            colors: LyricsColorsPayload {
                background: lyrics.colors.background,
                text: lyrics.colors.text,
                highlight_text: lyrics.colors.highlight_text,
            },
        }
    }
}

#[cfg(feature = "spotify")]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LyricsLinePayload {
    start_time_ms: u32,
    end_time_ms: u32,
    words: String,
}

#[cfg(feature = "spotify")]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LyricsColorsPayload {
    background: i32,
    text: i32,
    highlight_text: i32,
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    #[cfg(feature = "spotify")]
    use super::SUPERSEDED;
    use super::{PlaybackTimeline, SpotifyCore};

    #[test]
    fn a_quiet_player_stops_inventing_progress_and_reports_the_stall() {
        let mut timeline = PlaybackTimeline {
            duration_ms: 300_000,
            ..PlaybackTimeline::default()
        };
        timeline.observe_position(10_000, Some(true));
        assert!(!timeline.is_stalled());

        // a position update every second keeps it honest.
        timeline.observed_at = Instant::now().checked_sub(Duration::from_secs(1));
        assert!(!timeline.is_stalled());
        assert!(timeline.current_position_ms() >= 11_000);

        // nothing for far longer than librespot's update interval: the player
        // thread has stopped, and the clock must not run on without it.
        timeline.observed_at = Instant::now().checked_sub(Duration::from_secs(45));
        assert!(timeline.is_stalled());
        assert_eq!(
            timeline.current_position_ms(),
            10_000 + PlaybackTimeline::STALL_TIMEOUT.as_millis() as u32
        );
    }

    #[test]
    fn a_paused_player_is_never_reported_as_stalled() {
        let mut timeline = PlaybackTimeline::default();
        timeline.observe_position(10_000, Some(false));
        timeline.observed_at = Instant::now().checked_sub(Duration::from_secs(600));

        assert!(!timeline.is_stalled());
        assert_eq!(timeline.current_position_ms(), 10_000);
    }

    #[test]
    fn a_fresh_core_has_a_healthy_output() {
        let core = SpotifyCore::new();
        assert!(!core.audio_output_stalled());
    }

    #[test]
    fn volume_is_remembered_before_connecting_and_after_disconnect() {
        let core = SpotifyCore::new();
        core.set_volume(0.08).unwrap();
        assert_eq!(core.volume(), 0.08);
        core.disconnect();
        assert_eq!(core.volume(), 0.08);
        core.set_volume(0.0).unwrap();
        assert_eq!(core.volume(), 0.0);
        core.set_volume(2.0).unwrap();
        assert_eq!(core.volume(), 1.0);
        assert!(core.set_volume(f32::NAN).is_err());
        assert!(core.set_volume(f32::INFINITY).is_err());
        assert_eq!(core.volume(), 1.0);
    }

    #[test]
    fn volume_normalization_is_remembered_before_connecting_and_after_disconnect() {
        let core = SpotifyCore::new();
        assert!(!core.volume_normalization());
        core.set_volume_normalization(true).unwrap();
        assert!(core.volume_normalization());
        core.disconnect();
        assert!(core.volume_normalization());
        core.set_volume_normalization(false).unwrap();
        assert!(!core.volume_normalization());
    }

    #[test]
    #[cfg(feature = "spotify")]
    fn player_commands_require_a_connection() {
        let core = SpotifyCore::new();

        assert_eq!(core.play().unwrap_err(), "not connected to spotify");
        // pause reaches for both outputs, and with neither there is nothing
        assert_eq!(
            core.pause().unwrap_err(),
            "there is no Spotify player to pause"
        );
        assert_eq!(core.seek(1_000).unwrap_err(), "not connected to spotify");
    }

    #[test]
    #[cfg(feature = "spotify")]
    fn rejects_invalid_spotify_uris() {
        let core = SpotifyCore::new();

        assert!(core.load_track("not-a-spotify-uri".to_owned()).is_err());
    }

    #[tokio::test]
    #[cfg(feature = "spotify")]
    async fn awaited_playback_requires_a_connection() {
        let core = SpotifyCore::new();

        assert_eq!(
            core.play_track("spotify:track:2WUy2Uywcj5cP0IXQagO3z".to_owned())
                .await
                .unwrap_err(),
            "not connected to spotify"
        );
    }

    #[tokio::test]
    #[cfg(feature = "spotify")]
    async fn a_playlist_is_read_through_the_session() {
        let core = SpotifyCore::new();

        assert_eq!(
            core.playlist_json("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M".to_owned())
                .await
                .unwrap_err(),
            "not connected to spotify"
        );
    }

    #[tokio::test]
    #[cfg(feature = "spotify")]
    async fn an_artists_top_songs_are_read_through_the_session() {
        let core = SpotifyCore::new();

        assert_eq!(
            core.artist_top_tracks_json("spotify:artist:4tZwfgrHOc3mvqYlEYSvVi".to_owned())
                .await
                .unwrap_err(),
            "not connected to spotify"
        );
    }

    #[tokio::test]
    #[cfg(feature = "spotify")]
    async fn a_replaced_request_gives_up_before_touching_the_outputs() {
        // two songs chosen in quick succession: the first one's request is
        // run after the second's was made, as two workers may run them
        let core = SpotifyCore::new();
        let first = core.begin_playback_request();
        let second = core.begin_playback_request();
        assert!(second > first);

        assert_eq!(
            core.play_track_as("spotify:track:2WUy2Uywcj5cP0IXQagO3z".to_owned(), first)
                .await
                .unwrap_err(),
            SUPERSEDED
        );
        assert_eq!(
            core.play_file_as("/nowhere/song.flac".to_owned(), first, Duration::ZERO)
                .await
                .unwrap_err(),
            SUPERSEDED
        );
        // the newer one is still the one that counts
        assert_eq!(
            core.play_track_as("spotify:track:2WUy2Uywcj5cP0IXQagO3z".to_owned(), second)
                .await
                .unwrap_err(),
            "not connected to spotify"
        );
    }

    #[test]
    fn rebuilding_the_output_or_the_session_replaces_any_request() {
        let core = SpotifyCore::new();
        let request = core.begin_playback_request();
        core.disconnect();
        assert!(!core.is_latest_request(request));
    }
}
