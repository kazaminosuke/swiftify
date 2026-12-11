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
#include "playback/Lyrics.h"
#include "spotify/SpotifyTypes.h"

#include <QCache>
#include <QJsonObject>
#include <QObject>
#include <QQmlEngine>
#include <QSet>
#include <QVariantList>

#include <functional>
#include <optional>

namespace swiftify {

class AiHelper;
class AiModel;
class AiModels;
class PlaybackController;
class PlaybackCore;
class Settings;

/// what can be done to the lyrics of the song playing by the models on this
/// computer: timing them to the song, translating them, showing how they are
/// read, and putting their spelling right. Nothing is kept until the person
/// says so, and what was kept can be taken back.
class LyricsTools : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    /// the helper that runs the models was built with the app
    Q_PROPERTY(bool available READ isAvailable CONSTANT FINAL)
    /// there are lyrics to work on
    Q_PROPERTY(bool hasLyrics READ hasLyrics NOTIFY lyricsChanged FINAL)
    /// which are in Japanese
    Q_PROPERTY(bool japanese READ isJapanese NOTIFY lyricsChanged FINAL)
    /// which are in the language they would be translated into
    Q_PROPERTY(bool alreadyTranslated READ isAlreadyTranslated NOTIFY lyricsChanged FINAL)

    Q_PROPERTY(Job job READ job NOTIFY jobChanged FINAL)
    Q_PROPERTY(qreal progress READ progress NOTIFY jobChanged FINAL)
    /// why the last job came to nothing, to be shown
    Q_PROPERTY(QString error READ error NOTIFY jobChanged FINAL)
    /// what the last job made, to be shown
    Q_PROPERTY(QString outcome READ outcome NOTIFY jobChanged FINAL)

    /// the model this song's lyrics are timed with, here or not
    Q_PROPERTY(swiftify::AiModel *ear READ ear NOTIFY lyricsChanged FINAL)
    Q_PROPERTY(bool canTime READ canTime NOTIFY lyricsChanged FINAL)
    /// a new timing is being tried out
    Q_PROPERTY(bool previewing READ isPreviewing NOTIFY lyricsChanged FINAL)
    Q_PROPERTY(bool canUndo READ canUndo NOTIFY lyricsChanged FINAL)
    /// lines spelled with Chinese forms of kanji, as {before, after}, each
    /// once however often it is sung, and how many lines that is in all
    Q_PROPERTY(QVariantList corrections READ corrections NOTIFY lyricsChanged FINAL)
    Q_PROPERTY(int correctionCount READ correctionCount NOTIFY lyricsChanged FINAL)

    Q_PROPERTY(bool translation READ showsTranslation WRITE setShowsTranslation NOTIFY displayChanged FINAL)
    Q_PROPERTY(QString translationLanguage READ translationLanguage WRITE setTranslationLanguage NOTIFY displayChanged FINAL)
    Q_PROPERTY(Reading reading READ reading WRITE setReading NOTIFY displayChanged FINAL)
    /// {code, name} of the languages lyrics can be translated into
    Q_PROPERTY(QVariantList languages READ languages CONSTANT FINAL)

public:
    enum Job { None, Timing, Translating };
    Q_ENUM(Job)
    enum Reading { NoReading, Furigana, Romaji };
    Q_ENUM(Reading)

    LyricsTools(PlaybackController *player, PlaybackCore *core, Settings *settings, AiModels *models, AiHelper *helper,
                QString cacheDirectory, QObject *parent = nullptr);
    ~LyricsTools() override;
    static LyricsTools *create(QQmlEngine *, QJSEngine *);

    bool isAvailable() const;
    bool hasLyrics() const;
    bool isJapanese() const { return m_language == QLatin1StringView("ja"); }
    bool isAlreadyTranslated() const { return m_language == translationLanguage(); }
    Job job() const { return m_job; }
    qreal progress() const { return m_progress; }
    QString error() const { return m_error; }
    QString outcome() const { return m_outcome; }
    AiModel *ear() const;
    bool canTime() const;
    bool isPreviewing() const;
    bool canUndo() const;
    QVariantList corrections() const { return m_corrections; }
    int correctionCount() const { return int(m_corrected.size()); }

    bool showsTranslation() const;
    void setShowsTranslation(bool shows);
    QString translationLanguage() const;
    void setTranslationLanguage(const QString &language);
    /// the app's own language, which lyrics go into unless another is chosen
    void setAppLanguage(const QString &language);
    Reading reading() const;
    void setReading(Reading reading);
    QVariantList languages() const;

    /// hears the song and puts the lyrics' times right by it, or times them
    /// to it when they have none, to be tried out
    Q_INVOKABLE void timeLyrics();
    /// times them to the song whatever times they have
    Q_INVOKABLE void timeAnew();
    Q_INVOKABLE void cancel();
    Q_INVOKABLE void keep();
    Q_INVOKABLE void discard();
    Q_INVOKABLE void undo();
    /// keeps lyrics of a song edited by hand
    bool keepEdited(const Song &song, const Lyrics &lyrics);
    /// looks for misspelled lines, into `corrections`
    Q_INVOKABLE void checkSpelling();
    Q_INVOKABLE void applyCorrections();
    Q_INVOKABLE void dismiss();
    /// whether `view` is showing lyrics: what is shown with them is only
    /// worked out while something is
    Q_INVOKABLE void setViewed(QObject *view, bool viewed);

    /// the language lyrics are in, as far as their letters tell: "ja", "en"
    /// and so on, or empty
    static QString languageOf(const QStringList &lines);
    struct Timed {
        Lyrics lyrics;
        /// how far they were moved together
        int byMs = 0;
        /// lines that were moved by themselves
        int moved = 0;
        /// lines whose words weren't timed
        int worded = 0;

        bool isAnyBetter() const;
    };
    /// `lyrics` as the helper timed the lines `rows`. When `correcting`, it
    /// was told the times they have, and words that are timed stay as they
    /// are in their lines.
    static std::optional<Timed> timed(const Lyrics &lyrics, const QList<int> &rows, const QJsonObject &result,
                                      quint32 durationMs, bool correcting);

signals:
    void lyricsChanged();
    void jobChanged();
    void displayChanged();

private:
    struct Undo {
        Song song;
        std::optional<QByteArray> kept;
        int delayMs = 0;
    };

    void look();
    void refresh();
    void showReadings();
    void showTranslations();
    void hear(bool anew);
    QCoro::Task<> runHear(bool anew, CancelToken token);
    QCoro::Task<> runReadings(QString key, QStringList lines, CancelToken token);
    QCoro::Task<> runTranslate(QString key, QStringList lines, CancelToken token);
    QCoro::Task<> runSpelling(QStringList lines, CancelToken token);
    void begin(Job job);
    void advance(qreal progress);
    void end(const QString &error = {}, const QString &outcome = {});
    bool keepShown(const Lyrics &lyrics);
    QStringList lines() const;
    QString translationKey(const QStringList &lines) const;
    QString cachePath(const QString &key) const;
    std::optional<QStringList> cached(const QString &key, qsizetype lines) const;
    void cache(const QString &key, const QStringList &translations) const;

    PlaybackController *m_player;
    PlaybackCore *m_core;
    Settings *m_settings;
    AiModels *m_models;
    AiHelper *m_helper;
    QString m_cacheDirectory;
    QString m_appLanguage;
    QSet<QObject *> m_views;

    QStringList m_lines;
    QString m_language;
    Song m_song;
    Job m_job = None;
    qreal m_progress = 0;
    QString m_error;
    QString m_outcome;
    std::optional<Undo> m_undo;
    int m_delayBehindPreview = 0;
    QVariantList m_corrections;
    QList<QPair<int, QString>> m_corrected;

    TaskSlot m_hearing;
    TaskSlot m_readingTask;
    TaskSlot m_translating;
    TaskSlot m_spelling;
    QString m_readingsFor;
    QString m_translationFor;
    /// not to be tried again: it was stopped, or failed
    QString m_translationRefused;
    QCache<QString, QList<LyricsModel::Reading>> m_readings{16};
};

} // namespace swiftify
