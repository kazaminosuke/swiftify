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

#include "spotify/SpotifyTypes.h"

#include <QByteArray>
#include <QJsonObject>
#include <QObject>
#include <QQmlEngine>
#include <QTimer>

namespace swiftify {

class PlaybackController;
class PlaybackCore;
class Settings;

/// the waveform and tempo of the song playing, as the audio core works them
/// out: a file at once, a YouTube Music song as it is heard. A YouTube Music
/// song heard to its end is kept on disk, so it shows whole the next time
class SongAnalysis : public QObject {
    Q_OBJECT
    QML_NAMED_ELEMENT(Analysis)
    QML_SINGLETON

    /// a byte a bar of `bucketMs`: 0 not heard yet, else 1–255 for -48 dBFS
    /// to full scale
    Q_PROPERTY(QByteArray peaks READ peaks NOTIFY changed FINAL)
    Q_PROPERTY(int bucketMs READ bucketMs NOTIFY changed FINAL)
    /// beats a minute of the recording, 0 while unknown
    Q_PROPERTY(double bpm READ bpm NOTIFY changed FINAL)
    /// some of the waveform is known
    Q_PROPERTY(bool available READ isAvailable NOTIFY changed FINAL)
    Q_PROPERTY(bool complete READ isComplete NOTIFY changed FINAL)

public:
    SongAnalysis(PlaybackController *player, PlaybackCore *core, Settings *settings, QString cacheDirectory,
                 QObject *parent = nullptr);
    ~SongAnalysis() override;
    static SongAnalysis *create(QQmlEngine *, QJSEngine *);

    QByteArray peaks() const;
    int bucketMs() const { return m_bucketMs; }
    double bpm() const;
    bool isAvailable() const { return !peaks().isEmpty(); }
    bool isComplete() const { return m_complete; }

    /// the tempo of a song that was heard to its end, as it is kept in
    /// `cacheDirectory`; 0 when it isn't known
    static double keptTempo(const QString &cacheDirectory, const Song &song);

    /// reads what the core knows now; the timer does this every second
    void poll();

signals:
    void changed();

private:
    QJsonObject read() const;
    void songChanged();
    void settingsChanged();
    void askCore();
    bool isWanted() const;
    /// nothing more is to be learnt of this song
    bool isDone() const;
    void follow();
    bool accept(const QJsonObject &snapshot);
    void show(QByteArray peaks, int bucketMs, double bpm, bool complete, bool tempoKnown);
    QString cachePath() const { return cachePath(m_cacheDirectory, m_song); }
    static QString cachePath(const QString &cacheDirectory, const Song &song);
    bool loadCache();
    void saveCache();

    PlaybackController *m_player;
    PlaybackCore *m_core;
    Settings *m_settings;
    QString m_cacheDirectory;
    QTimer m_timer;
    Song m_song;
    bool m_hasSong = false;
    /// snapshots of this generation and before are of songs gone by
    qint64 m_staleGeneration = -1;
    /// as known, whether it is wanted now or not
    QByteArray m_peaks;
    int m_bucketMs = 50;
    double m_bpm = 0;
    bool m_complete = false;
    /// `m_bpm` is of the whole song, 0 if it has none to speak of
    bool m_tempoKnown = false;
    int m_saves = 0;
};

} // namespace swiftify
