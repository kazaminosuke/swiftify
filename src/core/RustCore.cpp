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

#include "core/RustCore.h"


#include "spotify/SpotifyError.h"

#include <QJsonDocument>
#include <QScopedValueRollback>
#include <swiftify_core.h>

#include <QCoroSignal>
#include <QDebug>

#ifndef Q_OS_WIN
#include <unistd.h>
#endif

#include <algorithm>
#include <cstdint>
#include <iterator>
#include <utility>

namespace swiftify {

/// one async call in flight
class CoreRequest : public QObject {
    Q_OBJECT

public:
    using QObject::QObject;

signals:
    void finished(bool ok, bool cancelled, const QByteArray &payload);
};

namespace {

/// takes ownership of a string from the core
QString takeString(char *value)
{
    if (!value) {
        return {};
    }
    QString result = QString::fromUtf8(value);
    swiftify_string_free(value);
    return result;
}

void throwIfError(char *error)
{
    if (error) {
        throw SpotifyError(SpotifyError::Kind::Core, takeString(error));
    }
}

} // namespace

RustCore::RustCore(QObject *parent)
    : PlaybackCore(parent)
{
    open();
}

RustCore::~RustCore()
{
    close();
}

QList<float> RustCore::equalizerFrequencies()
{
    float frequencies[16];
    const size_t count = swiftify_equalizer_frequencies(frequencies, std::size(frequencies));
    return QList<float>(frequencies, frequencies + count);
}

void RustCore::open()
{
    m_core = swiftify_core_new();
    if (!m_core) {
        qFatal("spotify-core could not start");
    }
#ifdef Q_OS_WIN
    // no descriptor to watch on windows: the core calls back from whichever
    // thread finished, and the drain is queued onto this one
    swiftify_core_set_completion_callback(m_core, [](void *context) {
        QMetaObject::invokeMethod(static_cast<RustCore *>(context), &RustCore::drainCompletions, Qt::QueuedConnection);
    }, this);
#else
    m_notifier = std::make_unique<QSocketNotifier>(swiftify_core_completion_fd(m_core), QSocketNotifier::Read);
    connect(m_notifier.get(), &QSocketNotifier::activated, this, &RustCore::drainCompletions);
#endif
    // a fresh core after a reset gets what the last one was told; both were
    // taken once already, so a refusal now has nothing new to say
    if (m_streamKbps > 0) {
        swiftify_string_free(swiftify_core_set_stream_quality(m_core, uint32_t(m_streamKbps)));
    }
    if (m_normalizeVolume) {
        swiftify_string_free(swiftify_core_set_volume_normalization(m_core, true));
    }
    if (m_skipSilence) {
        swiftify_string_free(swiftify_core_set_skip_silence(m_core, true));
    }
    if (m_automix) {
        swiftify_string_free(swiftify_core_set_automix(m_core, true));
    }
    if (m_analysesWaveform || m_analysesTempo) {
        swiftify_string_free(swiftify_core_set_analysis(m_core, m_analysesWaveform, m_analysesTempo));
    }
    swiftify_string_free(swiftify_core_set_replay_gain(m_core, m_replayGainPreferAlbum, m_replayGainPreampDb,
                                                       m_replayGainUntaggedDb));
    if (!m_cachePath.isEmpty()) {
        swiftify_string_free(swiftify_core_set_audio_cache(m_core, m_cachePath.toUtf8().constData(),
                                                           quint64(std::max<qint64>(0, m_cacheBytes))));
    }
    if (!m_youtubeLocale.isEmpty()) {
        swiftify_core_youtube_set_locale(m_core, m_youtubeLocale.toUtf8().constData());
    }
}

void RustCore::setYoutubeLocale(const QString &language)
{
    const QString next = language.trimmed().isEmpty() ? QStringLiteral("en") : language.trimmed();
    m_youtubeLocale = next;
    if (m_core) {
        swiftify_core_youtube_set_locale(m_core, m_youtubeLocale.toUtf8().constData());
    }
}

void RustCore::close()
{
    QScopedValueRollback closing(m_closing, true);
    auto *closed = std::exchange(m_core, nullptr);
    ++m_generation;
#ifdef Q_OS_WIN
    // waits for a callback under way, so none reaches this after
    swiftify_core_set_completion_callback(closed, nullptr, nullptr);
#endif
    m_notifier.reset();
    // nothing will complete these now. waking them as cancelled is what lets
    // their callers unwind, as swift's task cancellation would.
    const auto pending = std::exchange(m_pending, {});
    swiftify_core_free(closed);
    for (const auto &request : pending) {
        emit request->finished(false, true, {});
    }
}

void RustCore::reset()
{
    if (m_closing) return;
    close();
    open();
}

void RustCore::drainCompletions()
{
    if (!m_core) return;
    const auto generation = m_generation;
#ifndef Q_OS_WIN
    char buffer[64];
    while (::read(swiftify_core_completion_fd(m_core), buffer, sizeof buffer) > 0) {
    }
#endif

    uint64_t id = 0;
    bool ok = false;
    char *payload = nullptr;
    while (m_core && m_generation == generation && swiftify_core_take_completion(m_core, &id, &ok, &payload)) {
        std::unique_ptr<char, decltype(&swiftify_string_free)> owned(payload, swiftify_string_free);
        if (const auto request = m_pending.take(id)) {
            const QByteArray bytes(owned.get());
            owned.reset();
            emit request->finished(ok, false, bytes);
        }
    }
}

template <typename Start>
QCoro::Task<QString> RustCore::request(Start start, CancelToken token)
{
    const auto payload = co_await requestBytes(std::move(start), std::move(token));
    co_return QString::fromUtf8(payload);
}

template <typename Start>
QCoro::Task<QByteArray> RustCore::requestBytes(Start start, CancelToken token)
{
    if (!m_core) throw Cancelled();
    throwIfCancelled(token);
    const quint64 id = ++m_nextRequestId;
    const auto pending = std::make_shared<CoreRequest>();
    std::shared_ptr<std::function<void()>> cancel;
    if (token) {
        cancel = std::make_shared<std::function<void()>>([core = QPointer(this), id] {
            if (core && core->m_core && core->m_pending.contains(id)) {
                swiftify_core_youtube_cancel_request(core->m_core, id);
            }
        });
        token->watch(cancel);
    }
    m_pending.insert(id, pending);
    start(id);
    const auto [ok, cancelled, payload] = co_await qCoro(pending.get(), &CoreRequest::finished);
    if (cancelled || isCancelled(token)) {
        throw Cancelled();
    }
    if (!ok) {
        throw SpotifyError(payload == SWIFTIFY_CORE_SUPERSEDED     ? SpotifyError::Kind::Superseded
                           : payload == SWIFTIFY_CORE_UNAVAILABLE ? SpotifyError::Kind::Unavailable
                                                                  : SpotifyError::Kind::Core,
                           QString::fromUtf8(payload));
    }
    co_return payload;
}

QCoro::Task<QString> RustCore::connectSession(QString accessToken, QString clientId)
{
    const QByteArray token = accessToken.toUtf8();
    const QByteArray client = clientId.toUtf8();
    co_return co_await request(
        [&](quint64 id) { swiftify_core_connect(m_core, id, token.constData(), client.constData()); });
}

QCoro::Task<QString> RustCore::connectStoredSession(QString login, QString clientId)
{
    const QByteArray stored = login.toUtf8();
    const QByteArray client = clientId.toUtf8();
    co_return co_await request(
        [&](quint64 id) { swiftify_core_connect_stored(m_core, id, stored.constData(), client.constData()); });
}

void RustCore::disconnectSession()
{
    swiftify_core_disconnect(m_core);
}

QCoro::Task<> RustCore::playTrack(QString spotifyUri)
{
    const QByteArray uri = spotifyUri.toUtf8();
    m_streamFormat = {};
    if (spotifyUri.startsWith(QLatin1StringView("youtube:track:"))) {
        const quint32 quality = quint32(std::clamp(m_youtubeQuality, 0, 2));
        const QString format = co_await request([&](quint64 id) {
            swiftify_core_youtube_play(m_core, id, uri.constData(), quality);
        });
        m_streamFormat = QJsonDocument::fromJson(format.toUtf8()).object();
        co_return;
    }
    co_await request([&](quint64 id) { swiftify_core_play_track(m_core, id, uri.constData()); });
}

void RustCore::preloadYoutubeTrack(const QString &uri)
{
    const QByteArray encoded = uri.toUtf8();
    swiftify_core_youtube_preload(m_core, encoded.isEmpty() ? nullptr : encoded.constData());
}

void RustCore::preloadTrack(const QString &spotifyUri, bool preloadStandby)
{
    const QByteArray uri = spotifyUri.toUtf8();
    throwIfError(swiftify_core_preload_track(m_core, uri.constData(), preloadStandby ? 1 : 0));
}

QCoro::Task<> RustCore::crossfadeTrack(QString spotifyUri, quint32 durationMs)
{
    const QByteArray uri = spotifyUri.toUtf8();
    if (spotifyUri.startsWith(QLatin1StringView("youtube:track:"))) {
        m_streamFormat = {};
        const quint32 quality = quint32(std::clamp(m_youtubeQuality, 0, 2));
        const QString format = co_await request([&](quint64 id) {
            swiftify_core_youtube_crossfade(m_core, id, uri.constData(), quality, uint32_t(durationMs));
        });
        m_streamFormat = QJsonDocument::fromJson(format.toUtf8()).object();
        co_return;
    }
    co_await request([&](quint64 id) {
        swiftify_core_crossfade_track(m_core, id, uri.constData(), uint32_t(durationMs));
    });
}

QCoro::Task<> RustCore::playFile(QString path)
{
    const QByteArray file = path.toUtf8();
    co_await request([&](quint64 id) { swiftify_core_play_file(m_core, id, file.constData()); });
}

QCoro::Task<> RustCore::crossfadeFile(QString path, quint32 durationMs)
{
    const QByteArray file = path.toUtf8();
    co_await request([&](quint64 id) {
        swiftify_core_crossfade_file(m_core, id, file.constData(), uint32_t(durationMs));
    });
}

QCoro::Task<> RustCore::restartAudioOutput()
{
    co_await request([&](quint64 id) { swiftify_core_restart_audio_output(m_core, id); });
}

QCoro::Task<QString> RustCore::youtubeRequest(QString json)
{
    co_return co_await youtubeRequest(std::move(json), {});
}

QCoro::Task<QString> RustCore::youtubeRequest(QString json, CancelToken token)
{
    const auto result = co_await youtubeRequestBytes(json.toUtf8(), std::move(token));
    co_return QString::fromUtf8(result);
}

QCoro::Task<QByteArray> RustCore::youtubeRequestBytes(QByteArray json, CancelToken token)
{
    co_return co_await requestBytes(
        [&](quint64 id) { swiftify_core_youtube_request(m_core, id, json.constData()); }, std::move(token));
}

QCoro::Task<QByteArray> RustCore::hear(QString song, CancelToken token)
{
    const QByteArray encoded = song.toUtf8();
    const QByteArray heard = co_await requestBytes(
        [&](quint64 id) { swiftify_core_hear(m_core, id, encoded.constData()); }, std::move(token));
    co_return QByteArray::fromBase64(heard);
}

QCoro::Task<> RustCore::setYoutubeSession(QByteArray payload)
{
    co_await request([&](quint64 id) {
        swiftify_core_youtube_set_session(m_core, id, payload.constData());
        payload.fill('\0');
    });
}

QCoro::Task<QString> RustCore::lyricsJson(QString spotifyUri)
{
    const QByteArray uri = spotifyUri.toUtf8();
    co_return co_await request([&](quint64 id) { swiftify_core_lyrics_json(m_core, id, uri.constData()); });
}

QCoro::Task<QString> RustCore::playlistJson(QString playlistUri)
{
    const QByteArray uri = playlistUri.toUtf8();
    co_return co_await request([&](quint64 id) { swiftify_core_playlist_json(m_core, id, uri.constData()); });
}

QCoro::Task<QString> RustCore::artistTopTracksJson(QString artistUri)
{
    const QByteArray uri = artistUri.toUtf8();
    co_return co_await request([&](quint64 id) { swiftify_core_artist_top_tracks_json(m_core, id, uri.constData()); });
}

void RustCore::play() { throwIfError(swiftify_core_play(m_core)); }
void RustCore::pause() { throwIfError(swiftify_core_pause(m_core)); }
void RustCore::seek(quint32 positionMs) { throwIfError(swiftify_core_seek(m_core, positionMs)); }

QCoro::Task<> RustCore::seekAsync(quint32 positionMs)
{
    co_await request([&](quint64 id) { swiftify_core_seek_async(m_core, id, positionMs); });
}

void RustCore::setVolume(float volume) { throwIfError(swiftify_core_set_volume(m_core, volume)); }
float RustCore::volume() const { return swiftify_core_volume(m_core); }
void RustCore::setStreamQuality(int kbps)
{
    m_streamKbps = kbps;
    throwIfError(swiftify_core_set_stream_quality(m_core, uint32_t(kbps)));
}

void RustCore::setVolumeNormalization(bool enabled)
{
    m_normalizeVolume = enabled;
    throwIfError(swiftify_core_set_volume_normalization(m_core, enabled));
}

void RustCore::setSkipSilence(bool enabled)
{
    m_skipSilence = enabled;
    throwIfError(swiftify_core_set_skip_silence(m_core, enabled));
}

void RustCore::setAutomix(bool wanted)
{
    m_automix = wanted;
    throwIfError(swiftify_core_set_automix(m_core, wanted));
}

void RustCore::prepareFile(const QString &path)
{
    swiftify_core_prepare_file(m_core, path.toUtf8().constData());
}

qint64 RustCore::lastSoundMs() const
{
    return qint64(swiftify_core_last_sound_ms(m_core));
}

void RustCore::setAnalysis(bool waveform, bool tempo)
{
    m_analysesWaveform = waveform;
    m_analysesTempo = tempo;
    throwIfError(swiftify_core_set_analysis(m_core, waveform, tempo));
}

QString RustCore::analysisJson()
{
    char *json = swiftify_core_analysis(m_core);
    if (!json) return {};
    const QString out = QString::fromUtf8(json);
    swiftify_string_free(json);
    return out;
}

void RustCore::setReplayGain(bool preferAlbum, float preampDb, float untaggedDb)
{
    m_replayGainPreferAlbum = preferAlbum;
    m_replayGainPreampDb = preampDb;
    m_replayGainUntaggedDb = untaggedDb;
    throwIfError(swiftify_core_set_replay_gain(m_core, preferAlbum, preampDb, untaggedDb));
}

void RustCore::setAudioCache(const QString &path, qint64 limitBytes)
{
    m_cachePath = path;
    m_cacheBytes = limitBytes;
    throwIfError(swiftify_core_set_audio_cache(m_core, path.toUtf8().constData(), quint64(std::max<qint64>(0, limitBytes))));
}

void RustCore::setPlaybackShaping(float tempo, float pitchSemitones, bool preservesPitch)
{
    throwIfError(swiftify_core_set_playback_shaping(m_core, tempo, pitchSemitones, preservesPitch));
}

void RustCore::setPreampGain(float gainDb)
{
    throwIfError(swiftify_core_set_preamp_gain(m_core, gainDb));
}

void RustCore::setEqualizer(const QList<float> &gainsDb)
{
    throwIfError(swiftify_core_set_equalizer(m_core, gainsDb.constData(), size_t(gainsDb.size())));
}

void RustCore::setVocalReduction(float strength)
{
    throwIfError(swiftify_core_set_vocal_reduction(m_core, strength));
}

void RustCore::setChannelMix(float balance, bool mono, bool swap, int crossfeed)
{
    throwIfError(swiftify_core_set_channel_mix(m_core, balance, mono, swap, uint32_t(std::clamp(crossfeed, 0, 3))));
}

void RustCore::setParametricEq(float preampDb, const QList<ParametricFilter> &filters)
{
    std::vector<float> bands;
    bands.reserve(size_t(filters.size()) * 4);
    for (const ParametricFilter &filter : filters) {
        bands.insert(bands.end(), {float(filter.kind), float(filter.frequency), float(filter.gainDb), float(filter.q)});
    }
    throwIfError(swiftify_core_set_parametric_eq(m_core, preampDb, bands.empty() ? nullptr : bands.data(),
                                                 size_t(filters.size())));
}

bool RustCore::sessionIsValid() const { return swiftify_core_session_is_valid(m_core); }
bool RustCore::audioOutputStalled() const { return swiftify_core_audio_output_stalled(m_core); }
quint32 RustCore::playbackPositionMs() const { return swiftify_core_playback_position_ms(m_core); }
quint32 RustCore::playbackDurationMs() const { return swiftify_core_playback_duration_ms(m_core); }

PlaybackClock RustCore::playbackClock() const
{
    SwiftifyPlaybackClock clock{};
    swiftify_core_playback_clock(m_core, &clock);
    return {clock.position_ms, clock.duration_ms, clock.revision,
            bool(clock.flags & SWIFTIFY_CLOCK_LOCAL), bool(clock.flags & SWIFTIFY_CLOCK_INPUT_ERROR),
            bool(clock.flags & SWIFTIFY_CLOCK_REFUSED)};
}

bool RustCore::takeEndOfTrack() { return swiftify_core_take_end_of_track(m_core); }

bool RustCore::playLiveBuffer(SwiftifyLiveBuffer *buffer)
{
    if (char *error = swiftify_core_play_live(m_core, buffer)) {
        qWarning().noquote() << "Live audio could not play:" << takeString(error);
        return false;
    }
    return true;
}

quint32 RustCore::liveOutputRate() const
{
    return swiftify_core_output_rate(m_core);
}

void RustCore::stopLiveBuffer()
{
    swiftify_core_stop_live(m_core);
}

void RustCore::analyseLive(const float *samples, qsizetype count, float outputGain)
{
    swiftify_core_analyse_live(m_core, samples, size_t(std::max<qsizetype>(count, 0)), outputGain);
}

void RustCore::setSpectrumEnabled(bool enabled)
{
    swiftify_core_set_spectrum_enabled(m_core, enabled);
}

int RustCore::spectrumLevels(float *out, int capacity) const
{
    return int(swiftify_core_spectrum_levels(m_core, out, size_t(std::max(capacity, 0))));
}

} // namespace swiftify

#include "RustCore.moc"
