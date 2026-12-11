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

#include "playback/LyricsEditor.h"

#include "ai/LyricsTools.h"
#include "playback/PlaybackController.h"

#include <QJSEngine>

#include <algorithm>

namespace swiftify {

namespace {

LyricsEditor *s_instance = nullptr;

/// more lines than any song has; comparing two texts takes the square of it
constexpr qsizetype kMostLines = 1500;
constexpr qsizetype kLongestLine = 500;
/// how long a line is thought to take, when there is nothing to tell
constexpr quint32 kUsualLineMs = 3000;

quint32 moved(quint32 ms, qint64 by)
{
    return quint32(std::clamp<qint64>(qint64(ms) + by, 0, 24LL * 60 * 60 * 1000));
}

} // namespace

LyricsEditor::LyricsEditor(PlaybackController *player, LyricsTools *tools, QObject *parent)
    : QAbstractListModel(parent)
    , m_player(player)
    , m_tools(tools)
{
    if (!s_instance) s_instance = this;
    connect(player, &PlaybackController::currentSongChanged, this, &LyricsEditor::playingChanged);
}

LyricsEditor::~LyricsEditor()
{
    if (s_instance == this) s_instance = nullptr;
}

LyricsEditor *LyricsEditor::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

int LyricsEditor::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : count();
}

QHash<int, QByteArray> LyricsEditor::roleNames() const
{
    return {{WordsRole, "words"}, {TimeRole, "timeMs"}, {EarlyRole, "early"}, {HasWordTimingsRole, "hasWordTimings"}};
}

QVariant LyricsEditor::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid)) return {};
    const Row &row = m_rows.at(index.row());
    switch (role) {
    case Qt::DisplayRole:
    case WordsRole: return row.line.words;
    case TimeRole: return row.timed ? int(row.line.startTimeMs) : -1;
    case EarlyRole: return isEarly(index.row());
    case HasWordTimingsRole: return !row.line.timings.isEmpty();
    }
    return {};
}

int LyricsEditor::untimed() const
{
    return int(std::count_if(m_rows.cbegin(), m_rows.cend(), [](const Row &row) { return !row.timed; }));
}

bool LyricsEditor::isPlaying() const
{
    return !m_song.uri.isEmpty() && m_player->currentSong().uri == m_song.uri;
}

bool LyricsEditor::isEarly(int row) const
{
    if (!m_rows.at(row).timed) return false;
    for (int above = row - 1; above >= 0; --above) {
        if (m_rows.at(above).timed) return m_rows.at(row).line.startTimeMs < m_rows.at(above).line.startTimeMs;
    }
    return false;
}

// --- editing ------------------------------------------------------------------------

void LyricsEditor::reset(QList<Row> rows, bool changed)
{
    beginResetModel();
    m_rows = std::move(rows);
    m_changed = changed;
    endResetModel();
    emit edited();
}

int LyricsEditor::begin(int line)
{
    int found = -1;
    m_song = m_player->hasSong() ? m_player->currentSong() : Song {};
    m_provider.clear();
    m_language.clear();
    QList<Row> rows;
    if (const auto &lyrics = m_player->shownLyrics()) {
        m_provider = lyrics->provider;
        m_language = lyrics->language;
        for (int index = 0; index < lyrics->lines.size(); ++index) {
            const LyricLine &shown = lyrics->lines.at(index);
            if (shown.rest || (shown.words.trimmed().isEmpty() && shown.background.isEmpty())) continue;
            if (index == line) found = int(rows.size());
            rows.append({shown, lyrics->synchronized});
        }
    }
    reset(std::move(rows), false);
    emit playingChanged();
    return found;
}

void LyricsEditor::change(int row, const Row &changed)
{
    m_rows[row] = changed;
    m_changed = true;
    // the line under it may be early because of it, or no longer
    emit dataChanged(index(row), index(std::min(row + 1, count() - 1)));
    emit edited();
}

LyricLine LyricsEditor::begunAt(LyricLine line, quint32 ms)
{
    const qint64 by = qint64(ms) - qint64(line.startTimeMs);
    line.startTimeMs = ms;
    if (line.timings.isEmpty() && line.backgroundTimings.isEmpty()) {
        // where it ends isn't known by where it begins
        line.endTimeMs = 0;
        line.hasKnownEnd = false;
    } else {
        line.endTimeMs = moved(line.endTimeMs, by);
    }
    for (auto *timings : {&line.timings, &line.backgroundTimings}) {
        for (LyricWord &word : *timings) {
            word.startTimeMs = moved(word.startTimeMs, by);
            if (word.endTimeMs) word.endTimeMs = moved(word.endTimeMs, by);
        }
    }
    return line;
}

LyricsEditor::Row LyricsEditor::timedAt(const Row &row, quint32 ms)
{
    return {begunAt(row.line, ms), true};
}

void LyricsEditor::setWords(int row, const QString &words)
{
    if (row < 0 || row >= count()) return;
    const QString clean = words.simplified().left(kLongestLine);
    Row changed = m_rows.at(row);
    if (changed.line.words == clean) return;
    changed.line.words = clean;
    changed.line.timings.clear();
    change(row, changed);
}

void LyricsEditor::setTime(int row, int ms)
{
    if (row < 0 || row >= count()) return;
    const quint32 at = moved(0, ms);
    if (m_rows.at(row).timed && m_rows.at(row).line.startTimeMs == at) return;
    change(row, timedAt(m_rows.at(row), at));
}

void LyricsEditor::nudge(int row, int byMs)
{
    if (row < 0 || row >= count() || !m_rows.at(row).timed) return;
    setTime(row, int(moved(m_rows.at(row).line.startTimeMs, byMs)));
}

void LyricsEditor::mark(int row)
{
    if (!isPlaying()) return;
    setTime(row, int(m_player->lyricPlayheadMs()));
}

void LyricsEditor::clearTimes()
{
    QList<Row> rows = m_rows;
    for (Row &row : rows) {
        row.timed = false;
        row.line.startTimeMs = row.line.endTimeMs = 0;
        row.line.hasKnownEnd = false;
        row.line.timings.clear();
        row.line.backgroundTimings.clear();
    }
    reset(std::move(rows), true);
}

void LyricsEditor::insertAfter(int row)
{
    if (row < -1 || row >= count() || count() >= kMostLines) return;
    beginInsertRows({}, row + 1, row + 1);
    m_rows.insert(row + 1, Row {});
    m_changed = true;
    endInsertRows();
    emit edited();
}

void LyricsEditor::remove(int row)
{
    if (row < 0 || row >= count()) return;
    beginRemoveRows({}, row, row);
    m_rows.removeAt(row);
    m_changed = true;
    endRemoveRows();
    if (row < count()) emit dataChanged(index(row), index(row), {EarlyRole});
    emit edited();
}

void LyricsEditor::playFrom(int row)
{
    if (!isPlaying() || row < 0 || row >= count() || !m_rows.at(row).timed) return;
    m_player->seek(int(m_rows.at(row).line.startTimeMs) + m_player->lyricsOffsetMs());
    if (!m_player->isPlaying()) m_player->togglePlayback();
}

int LyricsEditor::rowAt(qreal ms) const
{
    int found = -1;
    for (int row = 0; row < count(); ++row) {
        const Row &candidate = m_rows.at(row);
        if (!candidate.timed || candidate.line.startTimeMs > ms) continue;
        if (found < 0 || candidate.line.startTimeMs >= m_rows.at(found).line.startTimeMs) found = row;
    }
    return found;
}

// --- as text --------------------------------------------------------------------------

QString LyricsEditor::text() const
{
    QStringList lines;
    for (const Row &row : m_rows) lines.append(row.line.words);
    return lines.join(u'\n');
}

void LyricsEditor::setText(const QString &text)
{
    QList<Row> next;
    if (const auto timed = Lyrics::fromLrc(text); timed && timed->synchronized) {
        for (const LyricLine &line : timed->lines) {
            if (!line.words.trimmed().isEmpty() && next.size() < kMostLines) next.append({line, true});
        }
        reset(std::move(next), true);
        return;
    }
    for (const auto &words : QStringView(text).split(u'\n')) {
        Row row;
        row.line.words = words.toString().simplified().left(kLongestLine);
        if (!row.line.words.isEmpty() && next.size() < kMostLines) next.append(row);
    }
    const auto same = [&](qsizetype before, qsizetype after) {
        return m_rows.at(before).line.words.simplified() == next.at(after).line.words;
    };
    if (next.size() == m_rows.size()) {
        bool unchanged = true;
        for (qsizetype row = 0; unchanged && row < next.size(); ++row) unchanged = same(row, row);
        if (unchanged) return;
    }

    // the longest run of lines common to both, in order
    const qsizetype before = std::min(m_rows.size(), kMostLines), after = next.size();
    QList<quint16> common((before + 1) * (after + 1), 0);
    const auto at = [&](qsizetype b, qsizetype a) -> quint16 & { return common[b * (after + 1) + a]; };
    for (qsizetype b = before - 1; b >= 0; --b) {
        for (qsizetype a = after - 1; a >= 0; --a) {
            at(b, a) = same(b, a) ? at(b + 1, a + 1) + 1 : std::max(at(b + 1, a), at(b, a + 1));
        }
    }
    qsizetype b = 0, a = 0, lastB = 0, lastA = 0;
    // between lines that stayed, as many others as there were are those, reworded
    const auto reword = [&](qsizetype toB, qsizetype toA) {
        if (toB - lastB != toA - lastA) return;
        for (qsizetype step = 0; lastB + step < toB; ++step) {
            Row row = m_rows.at(lastB + step);
            row.line.words = next.at(lastA + step).line.words;
            row.line.timings.clear();
            next[lastA + step] = row;
        }
    };
    while (b < before && a < after) {
        if (same(b, a)) {
            reword(b, a);
            next[a] = m_rows.at(b);
            lastB = ++b;
            lastA = ++a;
        } else if (at(b + 1, a) >= at(b, a + 1)) {
            ++b;
        } else {
            ++a;
        }
    }
    reword(before, after);
    reset(std::move(next), true);
}

// --- keeping them ----------------------------------------------------------------------

Lyrics LyricsEditor::result() const
{
    Lyrics lyrics;
    lyrics.provider = m_provider;
    lyrics.language = m_language;
    QList<Row> rows;
    for (const Row &row : m_rows) {
        if (!row.line.words.isEmpty() || !row.line.background.isEmpty()) rows.append(row);
    }
    lyrics.synchronized = std::any_of(rows.cbegin(), rows.cend(), [](const Row &row) { return row.timed; });
    if (lyrics.synchronized) {
        // lines without a time are spread between those that have one
        for (qsizetype from = 0; from < rows.size(); ++from) {
            if (rows.at(from).timed) continue;
            qsizetype to = from;
            while (to < rows.size() && !rows.at(to).timed) ++to;
            const qsizetype steps = to - from + 1;
            const quint32 start = from > 0 ? rows.at(from - 1).line.startTimeMs : 0;
            const quint32 end = to < rows.size() ? std::max(start, rows.at(to).line.startTimeMs)
                                                 : start + quint32(steps) * kUsualLineMs;
            for (qsizetype row = from; row < to; ++row) {
                rows[row] = timedAt(rows.at(row), start + quint32(quint64(end - start) * quint64(row - from + 1) / quint64(steps)));
            }
        }
        std::stable_sort(rows.begin(), rows.end(), [](const Row &one, const Row &other) {
            return one.line.startTimeMs < other.line.startTimeMs;
        });
    }
    for (const Row &row : std::as_const(rows)) lyrics.lines.append(row.line);
    return lyrics;
}

bool LyricsEditor::save()
{
    const Lyrics lyrics = result();
    if (m_song.uri.isEmpty() || lyrics.lines.isEmpty() || !m_tools->keepEdited(m_song, lyrics)) return false;
    m_changed = false;
    emit edited();
    return true;
}

} // namespace swiftify
