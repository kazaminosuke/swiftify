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

#include "library/SongQuery.h"

#include <QRegularExpression>

#include <algorithm>

namespace swiftify {

namespace textmatch {

namespace {

bool isAscii(const QString &text)
{
    return std::all_of(text.cbegin(), text.cend(), [](QChar c) { return c.unicode() < 0x80; });
}

} // namespace

QString folded(const QString &text)
{
    if (isAscii(text)) return text.toLower().simplified();
    // compatibility forms apart, so the accents come off as marks of their own
    QString out = text.normalized(QString::NormalizationForm_KD).toCaseFolded();
    qsizetype kept = 0;
    for (qsizetype at = 0; at < out.size(); ++at) {
        char16_t c = out.at(at).unicode();
        // the combining accents of Latin, Greek and Cyrillic letters; the
        // kana voicing marks (U+3099, U+309A) are not among them
        if (c >= 0x0300 && c <= 0x036F) continue;
        if (c >= 0x30A1 && c <= 0x30F6) c -= 0x60; // katakana as hiragana
        else if (c == 0x30FD || c == 0x30FE) c -= 0x60; // ヽヾ as ゝゞ
        else if (c == 0x2018 || c == 0x2019 || c == 0x02BC) c = u'\'';
        else if (c == 0x201C || c == 0x201D) c = u'"';
        else if ((c >= 0x2010 && c <= 0x2015) || c == 0x2212) c = u'-';
        else if (c == 0x301C) c = u'~';
        out[kept++] = QChar(c);
    }
    out.truncate(kept);
    // the voicing marks join their kana again
    return out.normalized(QString::NormalizationForm_C).simplified();
}

QString FoldCache::get(const QString &text)
{
    auto found = m_folded.constFind(text);
    if (found != m_folded.constEnd()) return *found;
    // a library's worth of titles, artists and albums; past that it starts over
    if (m_folded.size() > 100'000) m_folded.clear();
    QString fold = folded(text);
    m_folded.insert(text, fold);
    return fold;
}

} // namespace textmatch

namespace {

/// the words of a query, a quoted run kept as one word
QStringList words(const QString &text)
{
    QStringList out;
    QString word;
    bool quoted = false;
    for (QChar c : text) {
        const char16_t u = c.unicode();
        if (u == u'"' || u == 0x201C || u == 0x201D || u == 0xFF02) {
            quoted = !quoted;
            continue;
        }
        if (!quoted && c.isSpace()) {
            if (!word.isEmpty()) out.append(word);
            word.clear();
            continue;
        }
        word.append(c);
    }
    if (!word.isEmpty()) out.append(word);
    return out;
}

/// "3:05", "1:02:03" or "185" seconds, in ms; -1 when it is none of those
qint64 duration(const QString &text)
{
    static const QRegularExpression pattern(QStringLiteral(R"(^(?:(\d{1,2}):)?(?:(\d{1,3}):)?(\d{1,5})$)"));
    const QRegularExpressionMatch match = pattern.match(text);
    if (!match.hasMatch()) return -1;
    qint64 seconds = 0;
    for (int group = 1; group <= 3; ++group) {
        if (match.capturedLength(group) > 0) seconds = seconds * 60 + match.captured(group).toLongLong();
    }
    return seconds * 1000;
}

} // namespace

SongQuery::SongQuery(const QString &text)
{
    for (QString word : words(text.normalized(QString::NormalizationForm_KC))) {
        Term term;
        if (word.size() > 1 && word.startsWith(u'-')) {
            term.negated = true;
            word.remove(0, 1);
        }
        const qsizetype colon = word.indexOf(u':');
        static const QRegularExpression timeKey(QStringLiteral(R"(^(?:time|length|duration)(:?)(<=|>=|<|>|=)?(.+)$)"),
                                                QRegularExpression::CaseInsensitiveOption);
        const QRegularExpressionMatch time = timeKey.match(word);
        if (time.hasMatch() && (time.capturedLength(1) > 0 || time.capturedLength(2) > 0)) {
            const qint64 ms = duration(time.captured(3));
            if (ms >= 0) {
                const QString op = time.captured(2);
                term.field = Term::Time;
                term.ms = ms;
                term.compare = op.startsWith(u'<') ? -1 : op.startsWith(u'>') ? 1 : 0;
                term.inclusive = op.endsWith(u'=');
                m_terms.append(term);
                continue;
            }
        }
        if (colon > 0 && colon + 1 < word.size()) {
            const QString key = word.left(colon).toLower();
            const Term::Field field = key == QLatin1StringView("title") || key == QLatin1StringView("t") ? Term::Title
                : key == QLatin1StringView("artist") || key == QLatin1StringView("a")                    ? Term::Artist
                : key == QLatin1StringView("album") || key == QLatin1StringView("al")                    ? Term::Album
                                                                                                          : Term::Any;
            if (field != Term::Any) {
                term.field = field;
                word = word.mid(colon + 1);
            }
        }
        term.text = textmatch::folded(word);
        if (!term.text.isEmpty()) m_terms.append(term);
    }
}

bool SongQuery::termMatches(const Term &term, const Song &song, textmatch::FoldCache &cache)
{
    switch (term.field) {
    case Term::Title:
        return cache.get(song.name).contains(term.text);
    case Term::Artist:
        return cache.get(song.artists).contains(term.text);
    case Term::Album:
        return cache.get(song.albumName).contains(term.text);
    case Term::Time: {
        if (song.durationMs <= 0) return false;
        // to the second, as the list shows it
        const qint64 seconds = song.durationMs / 1000;
        const qint64 wanted = term.ms / 1000;
        if (term.compare == 0) return seconds == wanted;
        if (seconds == wanted) return term.inclusive;
        return term.compare < 0 ? seconds < wanted : seconds > wanted;
    }
    case Term::Any:
        break;
    }
    return cache.get(song.name).contains(term.text) || cache.get(song.artists).contains(term.text)
        || cache.get(song.albumName).contains(term.text);
}

bool SongQuery::matches(const Song &song, textmatch::FoldCache &cache) const
{
    return std::all_of(m_terms.cbegin(), m_terms.cend(),
                       [&](const Term &term) { return termMatches(term, song, cache) != term.negated; });
}

bool SongQuery::matchesAny(std::initializer_list<QString> fields, textmatch::FoldCache &cache) const
{
    return std::all_of(m_terms.cbegin(), m_terms.cend(), [&](const Term &term) {
        if (term.field != Term::Any) return term.negated;
        const bool found = std::any_of(fields.begin(), fields.end(),
                                       [&](const QString &field) { return cache.get(field).contains(term.text); });
        return found != term.negated;
    });
}

} // namespace swiftify
