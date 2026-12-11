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

/*
 * the c interface to spotify-core, built with `--features capi`. it mirrors
 * the swift-bridge interface the apple apps use (src/swift_ffi.rs).
 *
 * strings are nul-terminated utf-8. a string returned from here is owned by the
 * caller and released with swiftify_string_free. functions returning an error
 * string return null on success.
 *
 * async calls return immediately. their result is queued as a completion and
 * the descriptor from swiftify_core_completion_fd becomes readable: drain it,
 * then call swiftify_core_take_completion until it returns false.
 */
#ifndef SWIFTIFY_CORE_H
#define SWIFTIFY_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SwiftifyCore SwiftifyCore;

SwiftifyCore *swiftify_core_new(void);
void swiftify_core_free(SwiftifyCore *core);
void swiftify_string_free(char *value);

int swiftify_core_completion_fd(const SwiftifyCore *core);
/* where there is no descriptor (windows: it is -1), callback(context) is
 * called from the finishing thread instead each time a completion is queued;
 * null takes it back. context lives until then. */
void swiftify_core_set_completion_callback(const SwiftifyCore *core, void (*callback)(void *),
                                           void *context);
bool swiftify_core_take_completion(const SwiftifyCore *core, uint64_t *request_id, bool *ok,
                                   char **payload);

/* async: each completes with `request_id`. lyrics and playlists complete
 * with json, as do both connects (the login to reconnect with), the rest
 * with an empty payload on success.
 *
 * a play call made while an earlier one is still running replaces it, as do
 * an output restart and a new connection: the earlier one then fails with
 * SWIFTIFY_CORE_SUPERSEDED, having started no sound. */
#define SWIFTIFY_CORE_SUPERSEDED "the request was replaced by a newer one"
/* a play call for a track the service will not give this account, or that is
 * nothing to be played (a live stream), fails with this */
#define SWIFTIFY_CORE_UNAVAILABLE "This song cannot be played."

void swiftify_core_connect(const SwiftifyCore *core, uint64_t request_id, const char *access_token,
                           const char *client_id);
/* a login swiftify_core_connect (or this) completed with: librespot's reusable
 * credentials, which spend no oauth refresh token */
void swiftify_core_connect_stored(const SwiftifyCore *core, uint64_t request_id, const char *login,
                                  const char *client_id);
void swiftify_core_play_track(const SwiftifyCore *core, uint64_t request_id,
                              const char *spotify_uri);
/* prepares the next Spotify track on the standby player without starting it. */
char *swiftify_core_preload_track(const SwiftifyCore *core, const char *spotify_uri,
                                  int preload_standby);
/* starts the preloaded track and overlaps it with the current one for duration_ms. */
void swiftify_core_crossfade_track(const SwiftifyCore *core, uint64_t request_id,
                                   const char *spotify_uri, uint32_t duration_ms);
/* YouTube Music credentials are used in memory. An empty session signs out. */
void swiftify_core_youtube_set_session(const SwiftifyCore *core, uint64_t request_id, const char *json);
void swiftify_core_youtube_request(const SwiftifyCore *core, uint64_t request_id, const char *json);
/* Withdraws a read-only lyrics request. Its completion is still delivered. */
void swiftify_core_youtube_cancel_request(const SwiftifyCore *core, uint64_t request_id);
/* The play completion payload is the audio format's numeric itag. */
void swiftify_core_youtube_play_track(const SwiftifyCore *core, uint64_t request_id,
                                     const char *uri, bool prefer_aac);
/* quality 0 automatic (Opus first), 1 AAC first, 2 smallest stream. The play
 * completion payload is JSON: itag, codec, container, bitrate (bit/s),
 * sampleRate and channels of the format actually streamed. */
void swiftify_core_youtube_play(const SwiftifyCore *core, uint64_t request_id,
                                const char *uri, uint32_t quality);
/* like swiftify_core_youtube_play, overlapping the song with the file or
 * YouTube Music song playing now over up to fade_ms: an equal-power
 * crossfade, or a plain start when nothing such is sounding. */
void swiftify_core_youtube_crossfade(const SwiftifyCore *core, uint64_t request_id,
                                     const char *uri, uint32_t quality, uint32_t fade_ms);
void swiftify_core_youtube_preload(const SwiftifyCore *core, const char *uri);
void swiftify_core_youtube_set_locale(const SwiftifyCore *core, const char *language);
/* a song as a speech model hears it: base64 of 16-bit little-endian samples,
 * one channel at 16 kHz, of at most its first fifteen minutes. song is a
 * YouTube Music song's URI or a file's path. swiftify_core_youtube_cancel_request
 * cancels it. */
void swiftify_core_hear(const SwiftifyCore *core, uint64_t request_id, const char *song);
void swiftify_core_restart_audio_output(const SwiftifyCore *core, uint64_t request_id);
void swiftify_core_lyrics_json(const SwiftifyCore *core, uint64_t request_id,
                               const char *spotify_uri);
/* a playlist's songs read through the session, which still has them for a
 * playlist someone else made. completes with json shaped like the web api's
 * /v1/playlists/{id}/items page. */
void swiftify_core_playlist_json(const SwiftifyCore *core, uint64_t request_id,
                                 const char *playlist_uri);
/* an artist's top songs, read through the session, since the web api no
 * longer has them. completes with json shaped like the web api's
 * /v1/artists/{id}/top-tracks response. */
void swiftify_core_artist_top_tracks_json(const SwiftifyCore *core, uint64_t request_id,
                                          const char *artist_uri);
/* plays a music file of the person's own from anywhere on disk: mp3, flac,
 * ogg vorbis, wav, aiff, or aac or apple lossless in an m4a. */
void swiftify_core_play_file(const SwiftifyCore *core, uint64_t request_id, const char *path);
/* shortens silences over two seconds to half a second at either side, in
 * files and YouTube Music songs. null on success, else an error to free. */
char *swiftify_core_set_skip_silence(const SwiftifyCore *core, bool enabled);
/* whether a song that crossfades into another meets its beat and tempo, with
 * the tempo analysed. null on success, else an error to free. */
char *swiftify_core_set_automix(const SwiftifyCore *core, bool wanted);
/* the music file that plays next, so that how it opens is known by its turn.
 * swiftify_core_youtube_preload does as much for a YouTube Music song. */
void swiftify_core_prepare_file(const SwiftifyCore *core, const char *path);
/* where the song playing is last heard, in ms, once known; 0 before */
uint64_t swiftify_core_last_sound_ms(const SwiftifyCore *core);
/* whether songs are analysed for their waveform, and for their tempo */
char *swiftify_core_set_analysis(const SwiftifyCore *core, bool waveform, bool tempo);
/* the song playing's waveform and tempo as JSON: generation, bucketMs, peaks
 * (base64, a byte per bar: 0 not heard yet, else 1-255), bpm (or null),
 * complete and tempoComplete. a string to free, or null without a core */
char *swiftify_core_analysis(const SwiftifyCore *core);
/* balance -1..1, mono, swapped sides, crossfeed 0 off, 1 default, 2 Chu Moy,
 * 3 Jan Meier (libbs2b levels). null on success, else an error to free. */
char *swiftify_core_set_channel_mix(const SwiftifyCore *core, float balance, bool mono, bool swap,
                                    uint32_t crossfeed);
/* karaoke: how much of the voice to take out of songs, 0 to 1. null on
 * success, else an error to free. */
char *swiftify_core_set_vocal_reduction(const SwiftifyCore *core, float strength);
/* a parametric equalizer: count filters of (kind, Hz, dB, Q); kind 0 peaking,
 * 1 low shelf, 2 high shelf, 3 low pass, 4 high pass. count 0 clears it. */
char *swiftify_core_set_parametric_eq(const SwiftifyCore *core, float preamp_db, const float *bands,
                                      size_t count);
/* plays a music file crossfaded from the file or YouTube Music song
 * playing now, as swiftify_core_youtube_crossfade does. */
void swiftify_core_crossfade_file(const SwiftifyCore *core, uint64_t request_id, const char *path,
                                  uint32_t fade_ms);

/* what a music file's tags say, as json: title, artist, album, albumArtist,
 * trackNumber, discNumber, date, genre (each null when the file does not
 * say), durationMs and artworkPath (an embedded cover written into
 * artwork_dir under a name taken from its contents, or a cover image kept
 * beside the file, or null). null with *error set if it cannot be read.
 * needs no core and may be called from any thread. */
char *swiftify_read_local_tags(const char *path, const char *artwork_dir, char **error);
/* the lyrics kept in a music file, as LRC, TTML or plain text, or null with
 * none. needs no core and may be called from any thread. */
char *swiftify_read_local_lyrics(const char *path);
/* writes edits into a music file's tags: json with any of title, artist,
 * album, albumArtist, genre, date, trackNumber, discNumber (each set, or
 * cleared when empty; one left out is kept) and removeArtwork, with
 * `artwork` (artwork_len bytes of a jpeg or png, or null) as the front
 * cover. returns null, or an error to free; the file is left as it was if
 * anything fails. needs no core and may be called from any thread. */
char *swiftify_write_local_tags(const char *path, const char *edits, const uint8_t *artwork,
                                size_t artwork_len);

void swiftify_core_disconnect(const SwiftifyCore *core);

char *swiftify_core_play(const SwiftifyCore *core);
char *swiftify_core_pause(const SwiftifyCore *core);
char *swiftify_core_seek(const SwiftifyCore *core, uint32_t position_ms);
char *swiftify_core_set_volume(const SwiftifyCore *core, float volume);
char *swiftify_core_set_stream_quality(const SwiftifyCore *core, uint32_t kbps);
char *swiftify_core_set_volume_normalization(const SwiftifyCore *core, bool enabled);
/* which replaygain value music files play at (the album's, else the track's)
 * and the pre-amp and the adjustment for untagged files, each within ±15 dB;
 * applies to the next file loaded */
char *swiftify_core_set_replay_gain(const SwiftifyCore *core, bool prefer_album, float preamp_db, float untagged_db);
/* keeps streamed songs in path (empty: none), up to limit_bytes; applies the
 * next time playback connects */
char *swiftify_core_set_audio_cache(const SwiftifyCore *core, const char *path,
                                    uint64_t limit_bytes);
char *swiftify_core_set_playback_shaping(const SwiftifyCore *core, float tempo,
                                         float pitch_semitones, bool preserves_pitch);
char *swiftify_core_set_preamp_gain(const SwiftifyCore *core, float gain_db);
char *swiftify_core_set_equalizer(const SwiftifyCore *core, const float *gains_db, size_t count);

bool swiftify_core_session_is_valid(const SwiftifyCore *core);
bool swiftify_core_audio_output_stalled(const SwiftifyCore *core);
typedef struct SwiftifyPlaybackClock {
    uint64_t revision;
    uint32_t position_ms;
    uint32_t duration_ms;
    uint32_t submitted_ms;
    uint32_t latency_ms;
    uint32_t flags;
} SwiftifyPlaybackClock;

enum {
    SWIFTIFY_CLOCK_LOCAL = 1u,
    SWIFTIFY_CLOCK_LATENCY_VALID = 2u,
    SWIFTIFY_CLOCK_DRAINED = 4u,
    SWIFTIFY_CLOCK_INPUT_ERROR = 8u,
    /* with an input error: the service refused to send more */
    SWIFTIFY_CLOCK_REFUSED = 16u,
};

bool swiftify_core_playback_clock(const SwiftifyCore *core, SwiftifyPlaybackClock *output);
void swiftify_core_seek_async(const SwiftifyCore *core, uint64_t request_id, uint32_t position_ms);
uint32_t swiftify_core_playback_position_ms(const SwiftifyCore *core);
uint32_t swiftify_core_playback_duration_ms(const SwiftifyCore *core);
bool swiftify_core_take_end_of_track(const SwiftifyCore *core);
float swiftify_core_volume(const SwiftifyCore *core);
/* the rate the output for files and live audio runs at (opening it); 0 if none */
uint32_t swiftify_core_output_rate(const SwiftifyCore *core);

void swiftify_core_set_spectrum_enabled(const SwiftifyCore *core, bool enabled);
/* 48 bands in 0...1. allocates nothing; returns how many were written. */
size_t swiftify_core_spectrum_levels(const SwiftifyCore *core, float *out, size_t capacity);

/* the equalizer's centre frequencies in hz; returns how many were written. */
size_t swiftify_equalizer_frequencies(float *out, size_t capacity);

/* audio another program plays, handed over as it plays: interleaved f32 at
 * the rate and channels it was made for. it outlives any core it plays
 * through. push may be called from any thread. */
typedef struct SwiftifyLiveBuffer SwiftifyLiveBuffer;
SwiftifyLiveBuffer *swiftify_live_buffer_new(uint32_t rate, uint32_t channels);
void swiftify_live_buffer_free(SwiftifyLiveBuffer *buffer);
void swiftify_live_buffer_push(const SwiftifyLiveBuffer *buffer, const float *samples, size_t count);
/* plays the buffer through the equalizer and the spectrum in place of
 * whatever played; one already playing carries on */
char *swiftify_core_play_live(const SwiftifyCore *core, const SwiftifyLiveBuffer *buffer);
void swiftify_core_stop_live(const SwiftifyCore *core);
/* hands interleaved stereo audio, heard at output_gain of its full level, to
 * the spectrum alone, for audio another program plays to the speakers
 * itself. may be called from any thread. */
void swiftify_core_analyse_live(const SwiftifyCore *core, const float *samples, size_t count,
                                float output_gain);

#ifdef __cplusplus
}
#endif

#endif
