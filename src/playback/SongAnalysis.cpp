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

#include "playback/SongAnalysis.h"

#include "app/Settings.h"
#include "core/PlaybackCore.h"
#include "playback/PlaybackController.h"

#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QSaveFile>
#include <QtEndian>

#include <algorithm>
#include <cmath>
#include <cstring>

namespace swiftify {

namespace {

SongAnalysis *s_instance = nullptr;

constexpr char kMagic[4] = {'S', 'W', 'P', '1'};
constexpr qsizetype kHeaderBytes = 4 + 2 + 4;
// three hours of 50 ms bars, and a little over
constexpr qsizetype kMostPeaks = 220'000;
// waveforms kept on disk, the oldest let go first
constexpr int kMostKept = 2000;

/// the snapshot's waveform fits a song of `durationMs`
bool fitsSong(qsizetype peaks, int bucketMs, qint64 durationMs)
{
    if (durationMs <= 0 || peaks == 0) return true;
    const qint64 span = qint64(peaks) * bucketMs;
    return std::abs(span - durationMs) <= std::max<qint64>(3000, durationMs * 3 / 100);
}

} // namespace

SongAnalysis::SongAnalysis(PlaybackController *player, PlaybackCore *core, Settings *settings, QString cacheDirectory,
                           QObject *parent)
    : QObject(parent)
    , m_player(player)
    , m_core(core)
    , m_settings(settings)
    , m_cacheDirectory(std::move(cacheDirectory))
{
    m_timer.setInterval(1000);
    connect(&m_timer, &QTimer::timeout, this, &SongAnalysis::poll);
    connect(m_player, &PlaybackController::currentSongChanged, this, &SongAnalysis::songChanged);
    connect(m_settings, &Settings::waveformChanged, this, &SongAnalysis::settingsChanged);
    connect(m_settings, &Settings::tempoAnalysisChanged, this, &SongAnalysis::settingsChanged);
    connect(m_settings, &Settings::automixChanged, this, &SongAnalysis::settingsChanged);
    connect(m_settings, &Settings::crossfadeEnabledChanged, this, &SongAnalysis::settingsChanged);
    askCore();
    songChanged();
    s_instance = this;
}

SongAnalysis::~SongAnalysis()
{
    if (s_instance == this) s_instance = nullptr;
}

SongAnalysis *SongAnalysis::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

QByteArray SongAnalysis::peaks() const
{
    return m_settings->waveform() ? m_peaks : QByteArray();
}

double SongAnalysis::bpm() const
{
    return m_settings->tempoAnalysis() ? m_bpm : 0;
}

bool SongAnalysis::isWanted() const
{
    return m_settings->waveform() || m_settings->tempoAnalysis();
}

bool SongAnalysis::isDone() const
{
    return m_complete && (m_tempoKnown || !m_settings->tempoAnalysis());
}

QJsonObject SongAnalysis::read() const
{
    const QString json = m_core->analysisJson();
    return json.isEmpty() ? QJsonObject() : QJsonDocument::fromJson(json.toUtf8()).object();
}

void SongAnalysis::songChanged()
{
    const bool hasSong = m_player->hasSong();
    const Song song = hasSong ? m_player->currentSong() : Song();
    // the same play of the same song, its details refreshed
    if (hasSong == m_hasSong && song.isSameInstance(m_song) && song.uri == m_song.uri) {
        m_song = song;
        return;
    }
    m_hasSong = hasSong;
    m_song = song;
    // whatever the core holds now is of the song before: this one is
    // started after it is chosen
    const QJsonObject before = read();
    m_staleGeneration = before.isEmpty() ? -1 : qint64(before.value(QStringLiteral("generation")).toDouble());
    show({}, 50, 0, false, false);
    if (m_hasSong && isWanted()) loadCache();
    follow();
}

void SongAnalysis::askCore()
{
    // Automix goes by the beat, whether or not the tempo is shown
    const bool automix = m_settings->automix() && m_player->crossfadeEnabled();
    m_core->setAnalysis(m_settings->waveform(), m_settings->tempoAnalysis() || automix);
}

void SongAnalysis::settingsChanged()
{
    askCore();
    if (m_hasSong && isWanted() && !m_complete) loadCache();
    follow();
    emit changed();
}

void SongAnalysis::follow()
{
    const bool wanted = m_hasSong && isWanted() && !isDone();
    if (wanted && !m_timer.isActive()) {
        m_timer.start();
    } else if (!wanted) {
        m_timer.stop();
    }
}

void SongAnalysis::poll()
{
    const bool wasComplete = m_complete;
    const bool knewTempo = m_tempoKnown;
    if (m_hasSong && isWanted() && !isDone() && accept(read())
        && ((m_complete && !wasComplete) || (m_tempoKnown && !knewTempo))) {
        saveCache();
    }
    follow();
}

bool SongAnalysis::accept(const QJsonObject &snapshot)
{
    if (snapshot.isEmpty()) return false;
    const qint64 generation = qint64(snapshot.value(QStringLiteral("generation")).toDouble());
    if (generation <= m_staleGeneration) return false;
    const int bucketMs = snapshot.value(QStringLiteral("bucketMs")).toInt();
    if (bucketMs < 10 || bucketMs > 1000) return false;
    QByteArray peaks = QByteArray::fromBase64(snapshot.value(QStringLiteral("peaks")).toString().toLatin1());
    if (peaks.size() > kMostPeaks) return false;
    // a song skipped past before it was heard is not this one
    if (!fitsSong(peaks.size(), bucketMs, m_song.durationMs)) return false;
    if (std::all_of(peaks.cbegin(), peaks.cend(), [](char peak) { return peak == 0; })) peaks.clear();
    bool complete = !peaks.isEmpty() && snapshot.value(QStringLiteral("complete")).toBool();
    bool tempoKnown = complete && snapshot.value(QStringLiteral("tempoComplete")).toBool();
    double bpm = snapshot.value(QStringLiteral("bpm")).toDouble();
    if (!std::isfinite(bpm) || bpm <= 0 || bpm >= 400) bpm = 0;
    // what was kept from an earlier play stands until as much is known again
    if (m_tempoKnown) {
        bpm = m_bpm;
        tempoKnown = true;
    }
    if (m_complete) {
        peaks = m_peaks;
        complete = true;
    }
    show(peaks, m_complete ? m_bucketMs : bucketMs, bpm, complete, tempoKnown);
    return true;
}

void SongAnalysis::show(QByteArray peaks, int bucketMs, double bpm, bool complete, bool tempoKnown)
{
    m_tempoKnown = tempoKnown;
    if (peaks == m_peaks && bucketMs == m_bucketMs && bpm == m_bpm && complete == m_complete) return;
    m_peaks = std::move(peaks);
    m_bucketMs = bucketMs;
    m_bpm = bpm;
    m_complete = complete;
    emit changed();
}

QString SongAnalysis::cachePath(const QString &cacheDirectory, const Song &song)
{
    if (cacheDirectory.isEmpty() || !song.isYoutubeMusic() || song.uri.isEmpty()) return {};
    const QByteArray name = QCryptographicHash::hash(song.uri.toUtf8(), QCryptographicHash::Sha256).toHex();
    return cacheDirectory + QLatin1Char('/') + QString::fromLatin1(name) + QStringLiteral(".peaks");
}

double SongAnalysis::keptTempo(const QString &cacheDirectory, const Song &song)
{
    QFile file(cachePath(cacheDirectory, song));
    if (file.fileName().isEmpty() || !file.open(QIODevice::ReadOnly)) return 0;
    const QByteArray header = file.read(kHeaderBytes);
    if (header.size() != kHeaderBytes || std::memcmp(header.constData(), kMagic, 4) != 0) return 0;
    const quint32 bits = qFromLittleEndian<quint32>(header.constData() + 6);
    float bpm = 0;
    std::memcpy(&bpm, &bits, sizeof bpm);
    return std::isfinite(bpm) && bpm > 0 && bpm < 400 ? bpm : 0;
}

bool SongAnalysis::loadCache()
{
    const QString path = cachePath();
    if (path.isEmpty()) return false;
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly) || file.size() > kHeaderBytes + kMostPeaks) return false;
    const QByteArray data = file.readAll();
    if (data.size() <= kHeaderBytes || std::memcmp(data.constData(), kMagic, 4) != 0) return false;
    const int bucketMs = qFromLittleEndian<quint16>(data.constData() + 4);
    const quint32 bits = qFromLittleEndian<quint32>(data.constData() + 6);
    float bpm = 0;
    std::memcpy(&bpm, &bits, sizeof bpm);
    const QByteArray peaks = data.mid(kHeaderBytes);
    // less than none where the tempo was not asked for
    const bool tempoKnown = bpm >= 0;
    if (bucketMs < 10 || bucketMs > 1000 || !std::isfinite(bpm) || bpm >= 400
        || !fitsSong(peaks.size(), bucketMs, m_song.durationMs)
        || std::any_of(peaks.cbegin(), peaks.cend(), [](char peak) { return peak == 0; })) {
        return false;
    }
    show(peaks, bucketMs, std::max(bpm, 0.0f), true, tempoKnown);
    return true;
}

void SongAnalysis::saveCache()
{
    const QString path = cachePath();
    if (path.isEmpty() || !m_complete || !QDir().mkpath(m_cacheDirectory)) return;
    QByteArray data(kHeaderBytes, Qt::Uninitialized);
    std::memcpy(data.data(), kMagic, 4);
    qToLittleEndian<quint16>(quint16(m_bucketMs), data.data() + 4);
    const float bpm = m_tempoKnown ? float(m_bpm) : -1.0f;
    quint32 bits = 0;
    std::memcpy(&bits, &bpm, sizeof bits);
    qToLittleEndian<quint32>(bits, data.data() + 6);
    data += m_peaks;
    QSaveFile file(path);
    if (!file.open(QIODevice::WriteOnly) || file.write(data) != data.size() || !file.commit()) return;
    if (++m_saves % 25 != 1) return;
    // now and then, the oldest go
    const QFileInfoList kept = QDir(m_cacheDirectory)
                                   .entryInfoList({QStringLiteral("*.peaks")}, QDir::Files, QDir::Time);
    for (qsizetype at = kMostKept; at < kept.size(); ++at) QFile::remove(kept.at(at).filePath());
}

} // namespace swiftify
