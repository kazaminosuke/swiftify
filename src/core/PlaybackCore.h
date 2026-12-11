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

#pragma once

#include "core/Async.h"
#include "audio/ParametricEq.h"

#include <QByteArray>
#include <QJsonObject>
#include <QList>
#include <QObject>
#include <QStringList>
#include <QCoroTask>

#include "spotify/SpotifyTypes.h"

/// audio another program plays, as the rust core takes it (swiftify_core.h)
struct SwiftifyLiveBuffer;

namespace swiftify {

struct PlaybackClock {
    quint32 positionMs;
    quint32 durationMs;
    quint64 revision = 0;
    bool local = false;
    bool inputError = false;
    /// the input error is the service refusing to send more of the song
    bool refused = false;
};

/// what the player asks of the audio core: the rust core in the app, a fake in
/// tests. calls that can fail throw SpotifyError with the core's own message;
/// async calls are cancelled (throw Cancelled) when the core is reset under them.
class PlaybackCore : public QObject {
    Q_OBJECT

public:
    using QObject::QObject;

    /// connects with an oauth access token. returns librespot's own login for
    /// the session, which connectStoredSession reconnects with spending no
    /// token
    virtual QCoro::Task<QString> connectSession(QString accessToken, QString clientId) = 0;
    /// connects with a login a connection returned, and returns the one to
    /// keep from then on
    virtual QCoro::Task<QString> connectStoredSession(QString login, QString clientId) = 0;
    virtual void disconnectSession() = 0;
    /// drops this core for a fresh one, as a logout does. pending calls cancel.
    virtual void reset() = 0;
    /// bumped by reset(), so a call can tell it outlived the core it started on
    virtual quint64 generation() const = 0;

    virtual QCoro::Task<> playTrack(QString spotifyUri) = 0;
    virtual void preloadYoutubeTrack(const QString &) {}
    /// 0 automatic (highest offered, Opus first), 1 AAC first, 2 smallest stream
    virtual void setYoutubeAudioQuality(int) {}
    virtual void setYoutubeLocale(const QString &) {}
    /// the last YouTube Music track's streamed format (itag, codec, container,
    /// bitrate, sampleRate, channels), empty for other sources
    virtual QJsonObject youtubeStreamFormat() const { return {}; }
    virtual void preloadTrack(const QString &spotifyUri, bool preloadStandby) = 0;
    /// starts a Spotify or YouTube Music song over the one playing, fading
    /// one out as the other comes in over up to `durationMs`. a YouTube Music
    /// song overlaps a file or another YouTube Music song
    virtual QCoro::Task<> crossfadeTrack(QString spotifyUri, quint32 durationMs) = 0;
    /// a music file of the person's own, from anywhere on disk
    virtual QCoro::Task<> playFile(QString path) = 0;
    /// a music file crossfaded from the file or YouTube Music song playing
    virtual QCoro::Task<> crossfadeFile(QString path, quint32 durationMs) = 0;
    virtual QCoro::Task<> restartAudioOutput() = 0;
    virtual QCoro::Task<QString> youtubeRequest(QString) { co_return QString{}; }
    virtual QCoro::Task<QString> youtubeRequest(QString json, CancelToken token)
    {
        throwIfCancelled(token);
        const auto result = co_await youtubeRequest(std::move(json));
        throwIfCancelled(token);
        co_return result;
    }
    virtual QCoro::Task<QByteArray> youtubeRequestBytes(QByteArray json, CancelToken token)
    {
        const auto result = co_await youtubeRequest(QString::fromUtf8(json), std::move(token));
        co_return result.toUtf8();
    }
    /// a song as a speech model hears it, to time its lyrics by: 16-bit
    /// samples, one channel at 16 kHz, of at most fifteen minutes. `song` is a
    /// YouTube Music song's URI or a file's path
    virtual QCoro::Task<QByteArray> hear(QString /*song*/, CancelToken token)
    {
        throwIfCancelled(token);
        co_return QByteArray{};
    }
    virtual QCoro::Task<QString> lyricsJson(QString spotifyUri) = 0;
    /// a playlist's songs read through the session, shaped like the web api's
    /// items page. the web api only gives the songs of the person's own and
    /// collaborative playlists
    virtual QCoro::Task<QString> playlistJson(QString playlistUri) = 0;
    /// an artist's top songs read through the session, shaped like the web
    /// api's top tracks response, which spotify took away
    virtual QCoro::Task<QString> artistTopTracksJson(QString artistUri) = 0;

    virtual void play() = 0;
    virtual void pause() = 0;
    virtual void seek(quint32 positionMs) = 0;
    virtual QCoro::Task<> seekAsync(quint32 positionMs) { seek(positionMs); co_return; }
    virtual void setVolume(float volume) = 0;
    virtual float volume() const = 0;
    virtual void setStreamQuality(int kbps) = 0;
    virtual void setVolumeNormalization(bool enabled) = 0;
    /// silences over two seconds in files and YouTube Music songs are cut to
    /// half a second at either side; the position skips what is left out
    virtual void setSkipSilence(bool) {}
    /// whether files and YouTube Music songs are analysed for their waveform,
    /// and for their tempo
    virtual void setAnalysis(bool /*waveform*/, bool /*tempo*/) {}
    /// whether a song that crossfades into another meets its beat and tempo
    virtual void setAutomix(bool) {}
    /// the music file that plays next, so that how it opens is known by its turn
    virtual void prepareFile(const QString & /*path*/) {}
    /// where the song playing is last heard, once that is known; 0 before
    virtual qint64 lastSoundMs() const { return 0; }
    /// the song playing's waveform and tempo as JSON (see swiftify_core.h);
    /// empty where nothing analyses songs
    virtual QString analysisJson() { return {}; }
    /// which replaygain value the next music file plays at (the album's when
    /// it has one), with a pre-amp and an adjustment for untagged files
    virtual void setReplayGain(bool /*preferAlbum*/, float /*preampDb*/, float /*untaggedDb*/) {}
    /// keeps streamed songs in `path`, up to `limitBytes`; both apply the
    /// next time playback connects
    virtual void setAudioCache(const QString &path, qint64 limitBytes) = 0;
    virtual void setPlaybackShaping(float tempo, float pitchSemitones, bool preservesPitch) = 0;
    virtual void setPreampGain(float gainDb) = 0;
    virtual void setEqualizer(const QList<float> &gainsDb) = 0;
    /// balance -1..1, mono, swapped sides, crossfeed 0 off or a libbs2b level 1..3
    virtual void setChannelMix(float, bool, bool, int) {}
    /// karaoke: how much of the voice is taken out of songs, 0 to 1
    virtual void setVocalReduction(float) {}
    /// a parametric profile after the equalizer; no filters clears it
    virtual void setParametricEq(float, const QList<ParametricFilter> &) {}

    virtual bool sessionIsValid() const = 0;
    virtual bool audioOutputStalled() const = 0;
    virtual quint32 playbackPositionMs() const = 0;
    virtual quint32 playbackDurationMs() const = 0;
    virtual PlaybackClock playbackClock() const { return {playbackPositionMs(), playbackDurationMs()}; }
    virtual bool takeEndOfTrack() = 0;

    /// plays what is pushed into `buffer` through the equalizer and the
    /// analyser, in place of whatever played; one already playing carries on.
    /// false if this core can't, or failed to
    virtual bool playLiveBuffer(SwiftifyLiveBuffer *) { return false; }
    virtual void stopLiveBuffer() {}
    /// the rate live audio plays at without being resampled; 0 if unknown
    virtual quint32 liveOutputRate() const { return 0; }
    /// hands the analyser interleaved stereo audio that something else plays
    /// to the speakers, heard at `outputGain` of its full level; nothing of
    /// it is played. may be called from any thread
    virtual void analyseLive(const float * /*samples*/, qsizetype /*count*/, float /*outputGain*/) {}

    /// skips within what something else started on this core (a song picked
    /// in spotify on a phone, playing through a connect device), which goes
    /// on by its own queue. false if nothing else is in charge here
    virtual bool skipRemote(bool /*forward*/) { return false; }

    virtual void setSpectrumEnabled(bool enabled) = 0;
    /// copies up to `capacity` band levels, 0...1; returns how many
    virtual int spectrumLevels(float *out, int capacity) const = 0;

    static constexpr int kSpectrumBands = 48;

signals:
    /// something other than swiftify started `song` here, and what follows
    /// it is up to that, until swiftify plays something again
    void remoteTrackStarted(const swiftify::Song &song);
    /// playback here was paused or resumed from elsewhere
    void remotePlayingChanged(bool playing);
    /// volume was changed from elsewhere (e.g. Spotify Connect or system mixer)
    void remoteVolumeChanged(float volume);
};

} // namespace swiftify
