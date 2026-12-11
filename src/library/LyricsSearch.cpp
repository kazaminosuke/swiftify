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

#include "library/LyricsSearch.h"

#include "library/LocalLibrary.h"
#include "library/SongQuery.h"
#include "playback/LyricsStore.h"
#include "playback/PlaybackController.h"
#include "stats/PlayHistory.h"

#include <QDir>
#include <QFileInfo>
#include <QFutureWatcher>
#include <QJSEngine>
#include <QTextBoundaryFinder>
#include <QtConcurrent>

#include <algorithm>

namespace swiftify {

namespace {

LyricsSearch *s_instance = nullptr;

constexpr int kMostMatches = 20;
constexpr int kDebounceMs = 150;
constexpr int kIdleMs = 3 * 60 * 1000;
/// how long before a line a song played from it begins
constexpr int kLeadMs = 500;

/// whether words of this letter's script are written apart
bool isSpaced(QChar c)
{
    // the second half of a pair is of some script that doesn't matter here
    // but for CJK's rarer characters
    if (c.isSurrogate()) return false;
    switch (c.script()) {
    case QChar::Script_Han:
    case QChar::Script_Hiragana:
    case QChar::Script_Katakana:
    case QChar::Script_Thai:
    case QChar::Script_Lao:
    case QChar::Script_Khmer:
    case QChar::Script_Myanmar:
        return false;
    default:
        // the long vowel mark is of no script
        return c.unicode() != 0x30FC && c.isLetterOrNumber();
    }
}

/// what a song plays from, and a name for its file to be known by
QString sidecar(const QString &base)
{
    const QFileInfo info(base);
    for (const char *suffix : {".swiftify.ttml", ".lrc", ".LRC", ".Lrc", ".ttml", ".TTML"}) {
        const QString path = info.dir().filePath(info.completeBaseName() + QLatin1StringView(suffix));
        if (QFileInfo(path).isFile()) return path;
    }
    return {};
}

} // namespace

struct LyricsSearch::Inputs {
    struct File {
        Song song;
        bool mayHoldLyrics = false;
    };
    QString lyricsDirectory;
    QList<File> files;
    /// the songs that were played, the last one first
    QList<Song> heard;
    QHash<QString, Source> known;
};

LyricsSearch::LyricsSearch(PlaybackController *player, LocalLibrary *files, PlayHistory *history,
                           const QString &lyricsDirectory, QObject *parent)
    : QObject(parent)
    , m_player(player)
    , m_files(files)
    , m_history(history)
    , m_lyricsDirectory(lyricsDirectory)
    , m_songs(new SongListModel(this))
{
    if (!s_instance) s_instance = this;
    m_debounce.setSingleShot(true);
    m_debounce.setInterval(kDebounceMs);
    connect(&m_debounce, &QTimer::timeout, this, &LyricsSearch::ensureIndex);
    m_idle.setSingleShot(true);
    m_idle.setInterval(kIdleMs);
    connect(&m_idle, &QTimer::timeout, this, [this] {
        if (!m_indexing && m_query.isEmpty()) {
            m_index = {};
            m_indexed = false;
        }
    });
}

LyricsSearch::~LyricsSearch()
{
    if (s_instance == this) s_instance = nullptr;
}

LyricsSearch *LyricsSearch::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

QString LyricsSearch::plain(const QString &text, QList<qsizetype> *origins)
{
    QString folded;
    QList<qsizetype> from;
    if (!origins) {
        folded = textmatch::folded(text);
    } else {
        // one character, as it is read, at a time
        QTextBoundaryFinder finder(QTextBoundaryFinder::Grapheme, text);
        for (qsizetype at = 0, next = finder.toNextBoundary(); next > at; at = next, next = finder.toNextBoundary()) {
            const QString character = text.mid(at, next - at);
            const QString fold = character.at(0).isSpace() ? QStringLiteral(" ") : textmatch::folded(character);
            folded += fold;
            from.resize(folded.size(), at);
        }
        origins->clear();
    }
    QString out;
    out.reserve(folded.size());
    bool apart = false;
    for (qsizetype at = 0; at < folded.size(); ++at) {
        const QChar c = folded.at(at);
        if (c == u'\'') continue;
        if (!c.isLetterOrNumber() && !c.isMark() && !c.isSurrogate()) {
            apart = true;
            continue;
        }
        if (std::exchange(apart, false) && !out.isEmpty() && isSpaced(out.back()) && isSpaced(c)) {
            out += u' ';
            if (origins) origins->append(from.at(at));
        }
        out += c;
        if (origins) origins->append(from.at(at));
    }
    return out;
}

LyricsSearch::Document LyricsSearch::document(const Song &song, const Lyrics &lyrics)
{
    Document document {song, {}, {}, lyrics.synchronized};
    const auto add = [&](const QString &words, quint32 startMs) {
        const QString text = plain(words);
        if (text.isEmpty()) return;
        if (!document.text.isEmpty() && isSpaced(document.text.back()) && isSpaced(text.front())) {
            document.text += u' ';
        }
        document.lines.append({document.text.size(), startMs, words.simplified()});
        document.text += text;
    };
    for (const auto &line : lyrics.lines) {
        if (line.rest) continue;
        add(line.words, line.startTimeMs);
        add(line.background, line.startTimeMs);
    }
    return document;
}

std::optional<LyricsSearch::Match> LyricsSearch::match(const Document &document, const QString &query)
{
    if (query.isEmpty()) return std::nullopt;
    for (qsizetype at = document.text.indexOf(query); at >= 0; at = document.text.indexOf(query, at + 1)) {
        // not in the middle of a word
        if (at > 0 && isSpaced(query.front()) && isSpaced(document.text.at(at - 1))) continue;
        const auto after = std::upper_bound(document.lines.cbegin(), document.lines.cend(), at,
                                            [](qsizetype at, const auto &line) { return at < line.at; });
        if (after == document.lines.cbegin()) return std::nullopt;
        const auto line = after - 1;
        Match match {int(line - document.lines.cbegin()), line->words, {}, {}};
        QList<qsizetype> origins;
        const QString text = plain(line->words, &origins);
        const qsizetype start = at - line->at;
        const qsizetype end = std::min(start + query.size(), text.size());
        // it may go on into the next line
        if (start < end && query.startsWith(QStringView(text).mid(start, end - start))) {
            const qsizetype from = origins.at(start);
            qsizetype to = line->words.size();
            for (qsizetype next = end; next < origins.size(); ++next) {
                if (origins.at(next) > origins.at(end - 1)) {
                    to = origins.at(next);
                    break;
                }
            }
            if (end < text.size()) {
                // what stands between the words is not of the one before
                while (to > from && !line->words.at(to - 1).isLetterOrNumber() && !line->words.at(to - 1).isMark()
                       && !line->words.at(to - 1).isSurrogate()) {
                    --to;
                }
            }
            match.before = line->words.left(from);
            match.hit = line->words.mid(from, to - from);
            match.after = line->words.mid(to);
        }
        return match;
    }
    return std::nullopt;
}

bool LyricsSearch::isEnough(const QString &plainQuery)
{
    const bool latin = std::all_of(plainQuery.cbegin(), plainQuery.cend(),
                                   [](QChar c) { return c.unicode() < 0x250; });
    return plainQuery.size() >= (latin ? 4 : 2);
}

bool LyricsSearch::isPhrase() const
{
    const QString query = plain(m_query);
    return query.count(u' ') >= 2 || (query.size() >= 6 && !isSpaced(query.front()));
}

LyricsSearch::Index LyricsSearch::build(Inputs inputs)
{
    Index index;
    QSet<QString> taken;
    const auto add = [&](const QString &path, const Song &song, const auto &read) {
        const qint64 modified = QFileInfo(path).lastModified().toMSecsSinceEpoch();
        auto source = inputs.known.value(path);
        if (source.modified != modified || source.document.song.uri != song.uri) {
            std::optional<Lyrics> lyrics = read();
            source = {modified, lyrics ? document(song, *lyrics) : Document {song, {}, {}, false}};
        }
        index.sources.insert(path, source);
        if (source.document.text.isEmpty() || taken.contains(song.uri)) return false;
        taken.insert(song.uri);
        source.document.song = song;
        index.documents.append(std::move(source.document));
        return true;
    };

    QHash<QString, Song> heard;
    QHash<QString, int> recency;
    for (const auto &song : inputs.heard) {
        if (heard.contains(song.uri)) continue;
        recency.insert(song.uri, int(recency.size()));
        heard.insert(song.uri, song);
    }
    // what someone chose or wrote for a song comes before what was found
    for (const auto &song : std::as_const(heard)) {
        const QString path = song.isYoutubeMusic() ? sidecar(PlaybackController::youtubeLyricsBase(song)) : QString();
        if (!path.isEmpty()) add(path, song, [&] { return Lyrics::besideFile(PlaybackController::youtubeLyricsBase(song)); });
    }
    QHash<QString, Song> files;
    for (const auto &[song, mayHoldLyrics] : std::as_const(inputs.files)) {
        files.insert(song.uri, song);
        bool added = false;
        for (const auto &base : {PlaybackController::ownLyricsBase(song), song.localPath()}) {
            const QString path = base.isEmpty() || added ? QString() : sidecar(base);
            if (!path.isEmpty()) added = add(path, song, [&] { return Lyrics::besideFile(base); });
        }
        if (!added && mayHoldLyrics) {
            add(song.localPath(), song, [&] { return Lyrics::insideFile(song.localPath()); });
        }
    }
    const auto kept = LyricsStore::files(inputs.lyricsDirectory);
    for (const auto &path : kept) {
        const auto known = inputs.known.constFind(path);
        if (known != inputs.known.cend() && add(path, known->document.song, [] { return std::optional<Lyrics>(); })) {
            continue;
        }
        const auto entry = LyricsStore::read(path);
        if (!entry) continue;
        Song song = entry->song;
        if (song.name.isEmpty()) song = heard.value(song.uri, files.value(song.uri));
        // a file that is gone can't be played
        if (song.name.isEmpty() || (song.isLocalFile() && !QFileInfo::exists(song.localPath()))) continue;
        add(path, song, [&] {
            return entry->fromExternal ? Lyrics::fromLrclib(entry->reply, entry->durationMs)
                                       : Lyrics::fromYoutubeMusic(entry->reply);
        });
    }
    std::stable_sort(index.documents.begin(), index.documents.end(), [&](const Document &a, const Document &b) {
        return recency.value(a.song.uri, int(recency.size())) < recency.value(b.song.uri, int(recency.size()));
    });
    return index;
}

void LyricsSearch::setQuery(const QString &query)
{
    const QString trimmed = query.trimmed();
    if (trimmed == m_query) return;
    const bool began = m_query.isEmpty();
    m_query = trimmed;
    // what came by since the last search is to be found too
    if (began) m_indexed = false;
    emit queryChanged();
    m_idle.start();
    if (!isEnough(plain(m_query))) {
        m_debounce.stop();
        clearResults();
        return;
    }
    m_debounce.start();
}

void LyricsSearch::clearResults()
{
    if (m_songs->count() == 0) return;
    m_songs->clear();
    m_lines.clear();
    m_starts.clear();
    emit changed();
}

void LyricsSearch::ensureIndex()
{
    if (m_indexed) {
        search();
        return;
    }
    if (m_indexing) return;
    m_indexing = true;
    Inputs inputs {m_lyricsDirectory, {}, {}, m_index.sources};
    if (m_files) {
        const auto songs = m_files->allSongs();
        for (const auto &song : songs) inputs.files.append({song, m_files->hasLyricsInside(song)});
    }
    if (m_history) {
        const auto &records = m_history->records();
        for (auto record = records.crbegin(); record != records.crend(); ++record) inputs.heard.append(record->song);
    }
    auto *watcher = new QFutureWatcher<Index>(this);
    connect(watcher, &QFutureWatcher<Index>::finished, this, [this, watcher] {
        watcher->deleteLater();
        m_index = watcher->result();
        m_indexing = false;
        m_indexed = true;
        search();
    });
    watcher->setFuture(QtConcurrent::run(&LyricsSearch::build, std::move(inputs)));
}

void LyricsSearch::search()
{
    const QString query = plain(m_query);
    if (!isEnough(query)) {
        clearResults();
        return;
    }
    struct Found {
        const Document *document;
        Match match;
        int rank;
    };
    QList<Found> found;
    for (const auto &document : std::as_const(m_index.documents)) {
        auto match = LyricsSearch::match(document, query);
        if (!match) continue;
        // whole lines first, then those that begin with it
        const int rank = !match->before.isEmpty() ? 2 : !match->after.isEmpty() ? 1 : 0;
        found.append({&document, std::move(*match), rank});
    }
    std::stable_sort(found.begin(), found.end(), [](const Found &a, const Found &b) { return a.rank < b.rank; });
    if (found.size() > kMostMatches) found.resize(kMostMatches);

    QList<Song> songs;
    m_lines.clear();
    m_starts.clear();
    for (const auto &[document, match, rank] : std::as_const(found)) {
        songs.append(document->song);
        m_lines.append(QVariantMap {{QStringLiteral("before"), match.before.toHtmlEscaped()},
                                    {QStringLiteral("hit"), match.hit.toHtmlEscaped()},
                                    {QStringLiteral("after"), match.after.toHtmlEscaped()},
                                    {QStringLiteral("timed"), document->timed}});
        m_starts.append(document->timed ? int(document->lines.at(match.line).startMs) : -1);
    }
    m_songs->setSongs(songs);
    emit changed();
}

void LyricsSearch::playLine(int row)
{
    if (row < 0 || row >= m_songs->count() || row >= m_starts.size()) return;
    m_player->playFrom(m_songs->at(row), std::max(0, m_starts.at(row) - kLeadMs));
}

} // namespace swiftify
