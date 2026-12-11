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

#include "ai/LyricsTools.h"

#include "ai/AiHelper.h"
#include "ai/AiModels.h"
#include "app/Settings.h"
#include "core/PlaybackCore.h"
#include "playback/PlaybackController.h"

#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QSaveFile>

#include <algorithm>
#include <array>
#include <cmath>
#include <utility>

using namespace Qt::StringLiterals;

namespace swiftify {

namespace {

LyricsTools *s_instance = nullptr;

constexpr auto kTranslationKey = "lyricsTranslation"_L1;
constexpr auto kLanguageKey = "lyricsTranslationLanguage"_L1;
constexpr auto kReadingKey = "lyricsReading"_L1;
/// what the helper hears of a song at most
constexpr int kLongestMs = 15 * 60 * 1000;
/// translations kept on disk, the oldest let go first
constexpr int kMostKept = 1000;
/// a timing the model is less sure of than this is said to be doubtful
constexpr double kSure = 0.5;
/// nobody would notice lyrics being this far off
constexpr int kUnnoticed = 60;
constexpr int kNoticed = 120;

struct Language {
    QLatin1StringView code;
    const char16_t *name;
};

constexpr std::array kLanguages{
    Language{"ja"_L1, u"日本語"},   Language{"en"_L1, u"English"},  Language{"de"_L1, u"Deutsch"},
    Language{"ru"_L1, u"Русский"},  Language{"ko"_L1, u"한국어"},   Language{"zh"_L1, u"中文"},
    Language{"es"_L1, u"Español"},  Language{"fr"_L1, u"Français"}, Language{"it"_L1, u"Italiano"},
    Language{"pt"_L1, u"Português"}, Language{"id"_L1, u"Bahasa Indonesia"},
};

bool isLanguage(const QString &code)
{
    return std::any_of(kLanguages.cbegin(), kLanguages.cend(), [&](const auto &each) { return each.code == code; });
}

/// nothing is sung on it: an instrumental break
bool isRest(const QString &words)
{
    return std::none_of(words.cbegin(), words.cend(), [](QChar ch) { return ch.isLetterOrNumber(); });
}

quint32 later(quint32 time, qint64 by)
{
    return quint32(std::max<qint64>(0, qint64(time) + by));
}

void shift(QList<LyricWord> &words, qint64 by)
{
    for (auto &word : words) {
        word.startTimeMs = later(word.startTimeMs, by);
        // 0 is an end nobody knows
        if (word.endTimeMs) word.endTimeMs = later(word.endTimeMs, by);
    }
}

} // namespace

LyricsTools::LyricsTools(PlaybackController *player, PlaybackCore *core, Settings *settings, AiModels *models,
                         AiHelper *helper, QString cacheDirectory, QObject *parent)
    : QObject(parent)
    , m_player(player)
    , m_core(core)
    , m_settings(settings)
    , m_models(models)
    , m_helper(helper)
    , m_cacheDirectory(std::move(cacheDirectory))
{
    connect(m_player, &PlaybackController::lyricsChanged, this, &LyricsTools::look);
    connect(m_models, &AiModels::translatorChanged, this, [this] {
        m_translationRefused.clear();
        refresh();
        emit lyricsChanged();
    });
    look();
    s_instance = this;
}

LyricsTools::~LyricsTools()
{
    for (auto *slot : {&m_hearing, &m_readingTask, &m_translating, &m_spelling}) slot->cancel();
    if (s_instance == this) s_instance = nullptr;
}

LyricsTools *LyricsTools::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

// --- the lyrics --------------------------------------------------------------------

QStringList LyricsTools::lines() const
{
    QStringList lines;
    if (const auto &lyrics = m_player->shownLyrics()) {
        lines.reserve(lyrics->lines.size());
        for (const auto &line : lyrics->lines) lines.append(line.words);
    }
    return lines;
}

void LyricsTools::look()
{
    const Song song = m_player->hasSong() ? m_player->currentSong() : Song();
    if (song.uri != m_song.uri) {
        m_hearing.cancel();
        m_undo.reset();
        if (!m_error.isEmpty() || !m_outcome.isEmpty()) dismiss();
    }
    m_song = song;
    const QStringList now = lines();
    if (now != m_lines) {
        m_lines = now;
        m_language = languageOf(m_lines);
        m_spelling.cancel();
        m_corrections.clear();
        m_corrected.clear();
    }
    refresh();
    emit lyricsChanged();
}

void LyricsTools::setViewed(QObject *view, bool viewed)
{
    if (viewed) {
        if (m_views.contains(view)) return;
        m_views.insert(view);
        connect(view, &QObject::destroyed, this, [this, view] { m_views.remove(view); });
        refresh();
    } else if (m_views.remove(view)) {
        disconnect(view, &QObject::destroyed, this, nullptr);
    }
}

void LyricsTools::refresh()
{
    showReadings();
    showTranslations();
}

bool LyricsTools::isAvailable() const
{
    return m_helper->isAvailable();
}

bool LyricsTools::hasLyrics() const
{
    return m_player->hasLyrics();
}

AiModel *LyricsTools::ear() const
{
    return m_models->ear();
}

bool LyricsTools::canTime() const
{
    return isAvailable() && m_player->hasLyrics() && (m_song.isLocalFile() || m_song.isYoutubeMusic())
        && m_song.durationMs <= kLongestMs
        && std::any_of(m_lines.cbegin(), m_lines.cend(), [](const auto &line) { return !isRest(line); });
}

bool LyricsTools::isPreviewing() const
{
    return m_player->isPreviewingLyrics();
}

bool LyricsTools::canUndo() const
{
    return m_undo && m_undo->song.uri == m_song.uri && !isPreviewing();
}

QString LyricsTools::languageOf(const QStringList &lines)
{
    int kana = 0, hangul = 0, han = 0, cyrillic = 0, latin = 0;
    for (const QString &line : lines) {
        for (const QChar ch : line) {
            switch (ch.script()) {
            case QChar::Script_Hiragana:
            case QChar::Script_Katakana: ++kana; break;
            case QChar::Script_Hangul: ++hangul; break;
            case QChar::Script_Han: ++han; break;
            case QChar::Script_Cyrillic: ++cyrillic; break;
            case QChar::Script_Latin: ++latin; break;
            default: break;
            }
        }
    }
    const int most = std::max({kana + han, hangul, cyrillic, latin});
    if (most == 0) return {};
    // a Japanese or Korean song often has much English in it
    if (kana > 0 && (kana + han) * 6 >= latin) return u"ja"_s;
    if (hangul > 0 && hangul * 6 >= latin) return u"ko"_s;
    if (cyrillic == most) return u"ru"_s;
    if (han == most) return u"zh"_s;

    // the small words every language is full of
    static const QList<std::pair<QString, QSet<QString>>> small{
        {u"en"_s, {u"the"_s, u"you"_s, u"and"_s, u"i"_s, u"my"_s, u"is"_s, u"it"_s, u"i'm"_s, u"that"_s, u"of"_s}},
        {u"de"_s, {u"ich"_s, u"und"_s, u"nicht"_s, u"du"_s, u"der"_s, u"das"_s, u"ist"_s, u"mir"_s, u"wir"_s, u"ein"_s}},
        {u"es"_s, {u"que"_s, u"el"_s, u"yo"_s, u"y"_s, u"en"_s, u"mi"_s, u"los"_s, u"por"_s, u"con"_s, u"tu"_s}},
        {u"fr"_s, {u"je"_s, u"et"_s, u"les"_s, u"pas"_s, u"le"_s, u"dans"_s, u"tu"_s, u"est"_s, u"mon"_s, u"des"_s}},
        {u"it"_s, {u"che"_s, u"non"_s, u"di"_s, u"il"_s, u"mi"_s, u"per"_s, u"sono"_s, u"un"_s, u"è"_s, u"io"_s}},
        {u"pt"_s, {u"que"_s, u"eu"_s, u"não"_s, u"você"_s, u"o"_s, u"de"_s, u"meu"_s, u"um"_s, u"pra"_s, u"com"_s}},
        {u"id"_s, {u"aku"_s, u"yang"_s, u"kau"_s, u"dan"_s, u"di"_s, u"tak"_s, u"ini"_s, u"ku"_s, u"cinta"_s, u"untuk"_s}},
    };
    QString best;
    int hits = 0, words = 0;
    QList<int> found(small.size(), 0);
    for (const QString &line : lines) {
        for (const auto &word : QString(line.toLower()).replace(u'’', u'\'').split(u' ', Qt::SkipEmptyParts)) {
            ++words;
            for (qsizetype index = 0; index < small.size(); ++index) found[index] += small[index].second.contains(word);
        }
    }
    for (qsizetype index = 0; index < small.size(); ++index) {
        if (found[index] > hits) {
            hits = found[index];
            best = small[index].first;
        }
    }
    return hits * 12 >= words ? best : QString();
}

// --- what is shown with them -------------------------------------------------------

bool LyricsTools::showsTranslation() const
{
    return m_settings->value(kTranslationKey, false).toBool();
}

void LyricsTools::setShowsTranslation(bool shows)
{
    if (shows == showsTranslation()) return;
    m_settings->setValue(kTranslationKey, shows);
    m_translationRefused.clear();
    refresh();
    emit displayChanged();
}

QString LyricsTools::translationLanguage() const
{
    const QString chosen = m_settings->value(kLanguageKey).toString();
    if (isLanguage(chosen)) return chosen;
    return isLanguage(m_appLanguage) ? m_appLanguage : u"en"_s;
}

void LyricsTools::setTranslationLanguage(const QString &language)
{
    if (language == translationLanguage()) return;
    m_settings->setValue(kLanguageKey, language);
    m_translationRefused.clear();
    refresh();
    emit displayChanged();
    emit lyricsChanged();
}

void LyricsTools::setAppLanguage(const QString &language)
{
    // "pt-BR" or "pt_BR" as "pt"
    const QString code = language.left(std::max<qsizetype>(2, language.indexOf(QChar(u'-')))).left(2);
    if (m_appLanguage == code) return;
    m_appLanguage = code;
    refresh();
    emit displayChanged();
    emit lyricsChanged();
}

LyricsTools::Reading LyricsTools::reading() const
{
    const QString kept = m_settings->value(kReadingKey).toString();
    return kept == "furigana"_L1 ? Furigana : kept == "romaji"_L1 ? Romaji : NoReading;
}

void LyricsTools::setReading(Reading reading)
{
    if (reading == this->reading()) return;
    m_settings->setValue(kReadingKey, reading == Furigana ? u"furigana"_s : reading == Romaji ? u"romaji"_s : QString());
    refresh();
    emit displayChanged();
}

QVariantList LyricsTools::languages() const
{
    QVariantList list;
    for (const auto &each : kLanguages) {
        list.append(QVariantMap{{u"code"_s, QString(each.code)}, {u"name"_s, QString::fromUtf16(each.name)}});
    }
    return list;
}

void LyricsTools::showReadings()
{
    if (reading() == NoReading || !isJapanese() || m_lines.isEmpty() || !isAvailable()) {
        m_readingTask.cancel();
        m_readingsFor.clear();
        m_player->lyrics()->setReadings({});
        return;
    }
    const QString key = m_lines.join(u'\n');
    if (const auto *known = m_readings.object(key)) {
        m_readingTask.cancel();
        m_readingsFor.clear();
        m_player->lyrics()->setReadings(*known);
        return;
    }
    if (m_views.isEmpty() || (m_readingTask.isRunning() && m_readingsFor == key)) return;
    m_readingsFor = key;
    detach(runReadings(key, m_lines, m_readingTask.renew()));
}

QCoro::Task<> LyricsTools::runReadings(QString key, QStringList lines, CancelToken token)
{
    try {
        const QJsonObject job{{u"job"_s, u"readings"_s}, {u"lines"_s, QJsonArray::fromStringList(lines)}};
        const QJsonObject result = co_await m_helper->run(job, {}, token);
        QList<LyricsModel::Reading> readings;
        const auto read = result.value("lines"_L1).toArray();
        for (qsizetype index = 0; index < lines.size(); ++index) {
            const QJsonObject line = read.at(index).toObject();
            LyricsModel::Reading reading;
            // a line of another language needs none
            if (languageOf({lines.at(index)}) == "ja"_L1) reading.romaji = line.value("romaji"_L1).toString();
            for (const auto &ruby : line.value("ruby"_L1).toArray()) {
                const QJsonObject part = ruby.toObject();
                reading.ruby << part.value("at"_L1).toInt() << part.value("length"_L1).toInt()
                             << part.value("kana"_L1).toString();
            }
            readings.append(reading);
        }
        m_readings.insert(key, new QList<LyricsModel::Reading>(readings));
        if (key == m_lines.join(u'\n') && reading() != NoReading) m_player->lyrics()->setReadings(readings);
    } catch (const Cancelled &) {
        co_return;
    } catch (const AiError &) {
        // the lyrics are there all the same
    }
    m_readingTask.finish(token);
}

QString LyricsTools::translationKey(const QStringList &lines) const
{
    const auto *model = m_models->translator();
    QCryptographicHash hash(QCryptographicHash::Sha256);
    hash.addData((model ? model->modelId() : QString()).toUtf8());
    hash.addData("\n");
    hash.addData(translationLanguage().toUtf8());
    hash.addData("\n");
    hash.addData(lines.join(u'\n').toUtf8());
    return QString::fromLatin1(hash.result().toHex());
}

QString LyricsTools::cachePath(const QString &key) const
{
    return m_cacheDirectory + u'/' + key + u".json"_s;
}

std::optional<QStringList> LyricsTools::cached(const QString &key, qsizetype lines) const
{
    QFile file(cachePath(key));
    if (!file.open(QIODevice::ReadOnly) || file.size() > 512 * 1024) return std::nullopt;
    QStringList translations;
    for (const auto &line : QJsonDocument::fromJson(file.readAll()).array()) translations.append(line.toString());
    return translations.size() == lines ? std::optional(translations) : std::nullopt;
}

void LyricsTools::cache(const QString &key, const QStringList &translations) const
{
    const QDir directory(m_cacheDirectory);
    if (!directory.mkpath(u"."_s)) return;
    QSaveFile file(cachePath(key));
    if (!file.open(QIODevice::WriteOnly)) return;
    file.write(QJsonDocument(QJsonArray::fromStringList(translations)).toJson(QJsonDocument::Compact));
    file.commit();
    const auto kept = directory.entryInfoList({u"*.json"_s}, QDir::Files, QDir::Time);
    for (qsizetype index = kMostKept; index < kept.size(); ++index) QFile::remove(kept.at(index).filePath());
}

void LyricsTools::showTranslations()
{
    const auto *model = m_models->translator();
    if (!showsTranslation() || isAlreadyTranslated() || m_lines.isEmpty() || !model || !isAvailable()) {
        m_translating.cancel();
        m_translationFor.clear();
        m_player->lyrics()->setTranslations({});
        if (m_job == Translating) end();
        return;
    }
    const QString key = translationKey(m_lines);
    // being done, and only shown anew
    if (m_translating.isRunning() && m_translationFor == key) return;
    if (const auto known = cached(key, m_lines.size())) {
        m_translating.cancel();
        m_translationFor.clear();
        m_player->lyrics()->setTranslations(*known);
        if (m_job == Translating) end();
        return;
    }
    if (m_views.isEmpty() || m_translationRefused == key) return;
    m_translationFor = key;
    detach(runTranslate(key, m_lines, m_translating.renew()));
}

QCoro::Task<> LyricsTools::runTranslate(QString key, QStringList lines, CancelToken token)
{
    if (m_job == None) begin(Translating);
    QStringList translations(lines.size());
    QString error;
    try {
        const QJsonObject job{{u"job"_s, u"translate"_s},
                              {u"model"_s, m_models->translator()->path()},
                              {u"device"_s, m_models->device()},
                              {u"lines"_s, QJsonArray::fromStringList(lines)},
                              {u"to"_s, translationLanguage()}};
        co_await m_helper->run(job, {}, token, [this, &translations, token](const QJsonObject &said) {
            if (isCancelled(token)) return;
            if (m_job == Translating) advance(said.value("progress"_L1).toDouble());
            const int line = said.value("line"_L1).toInt(-1);
            if (line < 0 || line >= translations.size()) return;
            translations[line] = said.value("text"_L1).toString();
            m_player->lyrics()->setTranslation(line, translations.at(line));
        });
        cache(key, translations);
        m_player->lyrics()->setTranslations(translations);
    } catch (const Cancelled &) {
        co_return;
    } catch (const AiError &failure) {
        error = failure.reason();
    }
    // tried once for these lyrics
    if (!error.isEmpty()) m_translationRefused = key;
    m_translating.finish(token);
    if (m_job == Translating) end(error);
}

// --- timing ------------------------------------------------------------------------

void LyricsTools::begin(Job job)
{
    m_job = job;
    m_progress = 0;
    m_error.clear();
    m_outcome.clear();
    emit jobChanged();
}

void LyricsTools::advance(qreal progress)
{
    if (qFuzzyCompare(1 + m_progress, 1 + progress)) return;
    m_progress = progress;
    emit jobChanged();
}

void LyricsTools::end(const QString &error, const QString &outcome)
{
    m_job = None;
    m_progress = 0;
    m_outcome = outcome;
    if (error.isEmpty()) {
        m_error.clear();
    } else if (error == "song"_L1 || error == "too-short"_L1) {
        m_error = tr("The song could not be read.");
    } else if (error == "too-long"_L1) {
        m_error = tr("The song is too long for this.");
    } else if (error == "no-words"_L1 || error == "too-many-words"_L1 || error == "no-path"_L1) {
        m_error = tr("The lyrics do not fit this song.");
    } else if (error == "other-times"_L1) {
        m_error = tr("The times of these lyrics do not fit this song. Try timing them from scratch.");
    } else if (error == "no-gpu"_L1) {
        m_error = tr("No graphics card that can run the model was found.");
    } else if (error.startsWith("model"_L1)) {
        m_error = tr("The model could not be run. Deleting and downloading it again may help.");
    } else {
        m_error = tr("The AI helper stopped unexpectedly.");
    }
    emit jobChanged();
}

void LyricsTools::dismiss()
{
    m_error.clear();
    m_outcome.clear();
    emit jobChanged();
}

void LyricsTools::timeLyrics()
{
    hear(false);
}

void LyricsTools::timeAnew()
{
    hear(true);
}

void LyricsTools::hear(bool anew)
{
    if (!canTime() || !ear()->isReady()) return;
    discard();
    begin(Timing);
    detach(runHear(anew, m_hearing.renew()));
}

QCoro::Task<> LyricsTools::runHear(bool anew, CancelToken token)
{
    const Song song = m_song;
    Lyrics lyrics = *m_player->shownLyrics();
    const bool correcting = lyrics.synchronized && !anew;
    if (correcting) {
        // put right from where the listener has them
        const int delay = m_player->lyricsDelayMs();
        for (auto &line : lyrics.lines) {
            line.startTimeMs = later(line.startTimeMs, delay);
            line.endTimeMs = later(line.endTimeMs, delay);
            shift(line.timings, delay);
            shift(line.backgroundTimings, delay);
        }
    }
    QString error, outcome;
    try {
        QByteArray heard = co_await m_core->hear(song.isLocalFile() ? song.localPath() : song.uri, token);
        advance(0.15);
        QList<int> rows;
        QJsonArray words, known;
        for (qsizetype row = 0; row < lyrics.lines.size(); ++row) {
            const auto &line = lyrics.lines.at(row);
            if (line.rest || isRest(line.words)) continue;
            rows.append(int(row));
            words.append(line.words);
            known.append(qint64(line.startTimeMs));
        }
        QJsonObject request{{u"job"_s, u"timing"_s},
                            {u"model"_s, ear()->path()},
                            {u"device"_s, m_models->device()},
                            {u"lines"_s, words},
                            {u"samples"_s, heard.size() / 2}};
        if (correcting) request.insert(u"known"_s, known);
        const QJsonObject result =
            co_await m_helper->run(request, std::move(heard), token, [this, token](const QJsonObject &said) {
                if (!isCancelled(token)) advance(0.15 + 0.85 * said.value("progress"_L1).toDouble());
            });
        if (correcting && !result.value("anchored"_L1).toBool()) {
            error = u"other-times"_s;
        } else if (auto better = timed(lyrics, rows, result, quint32(std::max(0, song.durationMs)), correcting)) {
            if (correcting && !better->isAnyBetter()) {
                outcome = tr("The lyrics were right already.");
            } else {
                QStringList said;
                if (correcting && std::abs(better->byMs) >= kUnnoticed) {
                    const QString seconds = QLocale().toString(std::abs(better->byMs) / 1000.0, 'f', 1);
                    said << (better->byMs > 0 ? tr("%1 s later").arg(seconds) : tr("%1 s earlier").arg(seconds));
                }
                if (correcting && better->moved > 0) {
                    said << (better->moved == 1 ? tr("%n line moved", nullptr, 1)
                                                : tr("%n lines moved", nullptr, better->moved));
                }
                if (correcting && better->worded > 0) said << tr("timed by the word");
                if (!said.isEmpty()) outcome = tr("%1. Keep it?").arg(QLocale().createSeparatedList(said));
                if (!correcting && result.value("confidence"_L1).toDouble() < kSure) {
                    outcome = tr("The words were hard to make out, so this may not be right.");
                }
                // the new times are the song's own, with nothing to make up for
                m_delayBehindPreview = m_player->lyricsDelayMs();
                m_player->previewLyrics(std::move(better->lyrics));
            }
        } else {
            error = u"no-path"_s;
        }
    } catch (const Cancelled &) {
        if (m_job == Timing && !m_hearing.isRunning()) end();
        co_return;
    } catch (const AiError &failure) {
        error = failure.reason();
    } catch (const SpotifyError &) {
        error = u"song"_s;
    }
    m_hearing.finish(token);
    end(error, outcome);
    emit lyricsChanged();
}

bool LyricsTools::Timed::isAnyBetter() const
{
    return std::abs(byMs) >= kUnnoticed || moved > 0 || worded > 0;
}

std::optional<LyricsTools::Timed> LyricsTools::timed(const Lyrics &lyrics, const QList<int> &rows,
                                                     const QJsonObject &result, quint32 durationMs, bool correcting)
{
    const QJsonArray lines = result.value("lines"_L1).toArray();
    if (lines.isEmpty() || lines.size() != rows.size()) return std::nullopt;
    Timed better;
    better.lyrics = lyrics;
    better.lyrics.synchronized = true;
    better.lyrics.lines.clear();
    if (correcting) better.byMs = result.value("offset"_L1).toInt();
    const auto milliseconds = [](const QJsonValue &value) { return quint32(std::max(0.0, value.toDouble())); };
    quint32 last = 0;
    for (qsizetype index = 0; index < rows.size(); ++index) {
        if (rows.at(index) < 0 || rows.at(index) >= lyrics.lines.size()) return std::nullopt;
        LyricLine line = lyrics.lines.at(rows.at(index));
        const QJsonObject times = lines.at(index).toObject();
        QList<LyricWord> words;
        for (const auto &value : times.value("words"_L1).toArray()) {
            const QJsonObject word = value.toObject();
            const LyricWord timing{milliseconds(word.value("start"_L1)), milliseconds(word.value("end"_L1)),
                                   word.value("at"_L1).toInt(-1), word.value("length"_L1).toInt()};
            if (timing.offset < 0 || timing.length <= 0 || timing.offset + timing.length > line.words.size()) {
                return std::nullopt;
            }
            words.append(timing);
        }
        // lines sung over one another keep their order; in lyrics without
        // times, what order they are in is all there is to go by
        quint32 start = milliseconds(times.value("start"_L1));
        if (!correcting) start = std::max(last, start);
        last = start;
        const qint64 by = qint64(start) - qint64(line.startTimeMs);
        if (correcting && std::abs(by - better.byMs) >= kNoticed) ++better.moved;
        shift(line.backgroundTimings, by);
        line.startTimeMs = start;
        if (correcting && !line.timings.isEmpty()) {
            shift(line.timings, by);
            line.endTimeMs = std::max(start, later(line.endTimeMs, by));
        } else if (!words.isEmpty()) {
            if (correcting) ++better.worded;
            line.timings = words;
            line.endTimeMs = std::max(start, milliseconds(times.value("end"_L1)));
            line.hasKnownEnd = true;
        } else {
            line.timings.clear();
            line.endTimeMs = std::max(start, later(line.endTimeMs, by));
            line.hasKnownEnd = line.hasKnownEnd && correcting;
        }
        better.lyrics.lines.append(line);
    }
    std::stable_sort(better.lyrics.lines.begin(), better.lyrics.lines.end(),
                     [](const LyricLine &a, const LyricLine &b) { return a.startTimeMs < b.startTimeMs; });
    better.lyrics.markRests(durationMs);
    return better;
}

void LyricsTools::cancel()
{
    if (m_job == Translating) {
        m_translationRefused = m_translationFor;
        m_translating.cancel();
        end();
        return;
    }
    m_hearing.cancel();
    if (m_job != None) end();
}

bool LyricsTools::keepShown(const Lyrics &lyrics)
{
    Undo before{m_song, m_player->keptLyrics(m_song), isPreviewing() ? m_delayBehindPreview : m_player->lyricsDelayMs()};
    const QByteArray ttml = lyrics.toTtml();
    if (ttml.isEmpty() || !m_player->keepLyrics(m_song, ttml)) {
        m_error = tr("The lyrics file could not be saved.");
        emit jobChanged();
        return false;
    }
    m_undo = std::move(before);
    return true;
}

void LyricsTools::keep()
{
    if (!isPreviewing() || !m_player->shownLyrics()) return;
    const Lyrics lyrics = *m_player->shownLyrics();
    const int delay = m_player->lyricsDelayMs();
    if (!keepShown(lyrics)) return;
    m_player->setLyricsDelayMs(delay);
    m_error.clear();
    m_outcome = tr("The new timing was saved.");
    emit jobChanged();
    emit lyricsChanged();
}

bool LyricsTools::keepEdited(const Song &song, const Lyrics &lyrics)
{
    // another song may be playing by now
    if (song.uri != m_song.uri) return m_player->keepLyrics(song, lyrics.toTtml());
    const int delay = m_player->lyricsDelayMs();
    if (!keepShown(lyrics)) return false;
    m_player->setLyricsDelayMs(delay);
    m_error.clear();
    m_outcome = tr("The lyrics were saved.");
    emit jobChanged();
    emit lyricsChanged();
    return true;
}

void LyricsTools::discard()
{
    if (!isPreviewing()) return;
    m_player->endLyricsPreview();
    dismiss();
}

void LyricsTools::undo()
{
    if (!canUndo()) return;
    const Undo before = *std::exchange(m_undo, std::nullopt);
    m_player->setLyricsDelayMs(before.delayMs);
    m_player->keepLyrics(before.song, before.kept);
    dismiss();
    emit lyricsChanged();
}

// --- spelling ----------------------------------------------------------------------

void LyricsTools::checkSpelling()
{
    if (!isJapanese() || !isAvailable() || isPreviewing() || m_spelling.isRunning()) return;
    detach(runSpelling(m_lines, m_spelling.renew()));
}

QCoro::Task<> LyricsTools::runSpelling(QStringList lines, CancelToken token)
{
    try {
        const QJsonObject job{{u"job"_s, u"spelling"_s}, {u"lines"_s, QJsonArray::fromStringList(lines)}};
        const QJsonObject result = co_await m_helper->run(job, {}, token);
        m_corrections.clear();
        m_corrected.clear();
        for (const auto &value : result.value("changes"_L1).toArray()) {
            const QJsonObject change = value.toObject();
            const int row = change.value("line"_L1).toInt(-1);
            const QString text = change.value("text"_L1).toString();
            // the words' times go by their places in the line
            if (row < 0 || row >= lines.size() || text.size() != lines.at(row).size()) continue;
            m_corrected.append({row, text});
            const QVariant shown = QVariantMap{{u"before"_s, lines.at(row)}, {u"after"_s, text}};
            if (!m_corrections.contains(shown)) m_corrections.append(shown);
        }
    } catch (const Cancelled &) {
        co_return;
    } catch (const AiError &) {
    }
    m_spelling.finish(token);
    emit lyricsChanged();
}

void LyricsTools::applyCorrections()
{
    if (m_corrected.isEmpty() || isPreviewing() || !m_player->shownLyrics()) return;
    Lyrics lyrics = *m_player->shownLyrics();
    for (const auto &[row, text] : std::as_const(m_corrected)) {
        if (row >= lyrics.lines.size() || lyrics.lines.at(row).words.size() != text.size()) return;
        lyrics.lines[row].words = text;
    }
    if (!keepShown(lyrics)) return;
    m_outcome = tr("The spelling was corrected.");
    emit jobChanged();
    emit lyricsChanged();
}

} // namespace swiftify
