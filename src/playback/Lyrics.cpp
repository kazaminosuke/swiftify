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

#include "playback/Lyrics.h"

#include "core/BoundedRead.h"
#include "swiftify_core.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>
#include <QXmlStreamReader>
#include <QXmlStreamWriter>

#include <algorithm>
#include <cmath>
#include <limits>
#include <utility>

namespace swiftify {

namespace {

constexpr qint64 MaxTime = qint64(std::numeric_limits<quint32>::max()) - 5000;
constexpr qsizetype SidecarLimit = 512 * 1024;

quint32 boundedTime(qint64 ms)
{
    return quint32(std::clamp(ms, qint64(0), MaxTime));
}

void sortAndFinish(QList<LyricLine> &lines)
{
    std::stable_sort(lines.begin(), lines.end(),
                     [](const LyricLine &a, const LyricLine &b) { return a.startTimeMs < b.startTimeMs; });
    for (qsizetype index = 0; index < lines.size(); ++index) {
        auto &line = lines[index];
        if (!line.hasKnownEnd && !line.timings.isEmpty()) {
            const auto &last = line.timings.last();
            if (last.endTimeMs > last.startTimeMs
                && QStringView(line.words).mid(last.offset + last.length).trimmed().isEmpty()) {
                line.endTimeMs = line.endTimeMs > line.startTimeMs
                    ? std::min(line.endTimeMs, last.endTimeMs) : last.endTimeMs;
                line.hasKnownEnd = line.endTimeMs > line.startTimeMs;
            }
        }
        if (line.endTimeMs <= line.startTimeMs) {
            line.hasKnownEnd = false;
            const auto nextStart = index + 1 < lines.size() ? lines.at(index + 1).startTimeMs : line.startTimeMs;
            line.endTimeMs = nextStart > line.startTimeMs ? nextStart : line.startTimeMs + 5000;
            for (const auto &word : line.timings) {
                line.endTimeMs = std::max(line.endTimeMs, word.endTimeMs);
            }
        }
        for (auto &word : line.timings) {
            word.startTimeMs = std::clamp(word.startTimeMs, line.startTimeMs, line.endTimeMs);
            word.endTimeMs = std::min(word.endTimeMs, line.endTimeMs);
        }
        // A backing vocal may run on past the lead's last word.
        quint32 backgroundEnd = line.endTimeMs;
        for (const auto &word : line.backgroundTimings) {
            backgroundEnd = std::max(backgroundEnd, word.endTimeMs);
        }
        for (auto &word : line.backgroundTimings) {
            word.startTimeMs = std::clamp(word.startTimeMs, line.startTimeMs, backgroundEnd);
            word.endTimeMs = std::min(word.endTimeMs, backgroundEnd);
        }
    }
}

bool hasSungWord(const QList<LyricWord> &timings)
{
    return std::any_of(timings.cbegin(), timings.cend(),
                       [](const auto &word) { return word.endTimeMs > word.startTimeMs; });
}

/// Trims text the way a line is shown and keeps its word cues on the same
/// characters. A backing vocal also loses the parentheses around it, which
/// only marked it apart inside the lead's line.
void trimCued(QString &text, QList<LyricWord> &timings, bool dropParentheses)
{
    const QStringView view(text);
    const auto trimmed = view.trimmed();
    qsizetype from = trimmed.data() - view.data();
    qsizetype length = trimmed.size();
    if (dropParentheses && length >= 2 && trimmed.front() == u'(' && trimmed.back() == u')'
        && trimmed.indexOf(u'(', 1) < 0 && trimmed.lastIndexOf(u')', length - 2) < 0) {
        const auto inner = trimmed.sliced(1, length - 2).trimmed();
        from = inner.data() - view.data();
        length = inner.size();
    }
    QList<LyricWord> kept;
    kept.reserve(timings.size());
    for (auto word : timings) {
        const qsizetype start = std::max(word.offset, from);
        const qsizetype end = std::min(word.offset + word.length, from + length);
        if (end <= start) continue;
        word.offset = start - from;
        word.length = end - start;
        kept.append(word);
    }
    text = text.mid(from, length);
    timings = std::move(kept);
}

void finishLyrics(Lyrics &lyrics)
{
    if (lyrics.synchronized) {
        sortAndFinish(lyrics.lines);
        // A response with one stamp for every line cannot follow the recording.
        lyrics.synchronized = lyrics.lines.size() == 1
            || (!lyrics.lines.isEmpty()
                && lyrics.lines.first().startTimeMs != lyrics.lines.last().startTimeMs);
    }
    if (!lyrics.synchronized) {
        for (auto &line : lyrics.lines) {
            line.startTimeMs = line.endTimeMs = 0;
            line.hasKnownEnd = false;
            line.timings.clear();
            line.backgroundTimings.clear();
        }
    }
}

quint32 lrcTime(const QRegularExpressionMatch &match)
{
    const QString fraction = match.captured(3);
    quint32 milliseconds = 0;
    if (!fraction.isEmpty()) {
        const QString three = fraction.left(3);
        milliseconds = quint32(three.toUInt() * (three.size() == 1 ? 100 : three.size() == 2 ? 10 : 1));
    }
    return quint32(match.captured(1).toUInt() * 60'000 + match.captured(2).toUInt() * 1000) + milliseconds;
}

LyricLine enhancedLine(const QString &source, quint32 start)
{
    static const QRegularExpression mark(QStringLiteral(R"(<(\d{1,4}):(\d{1,2})(?:[.:](\d{1,6}))?>)"));
    LyricLine result{start, 0, {}, {}};
    qsizetype cursor = 0;
    std::optional<quint32> previous;
    const auto append = [&](QStringView part, std::optional<quint32> end) {
        const auto trimmed = part.trimmed();
        if (previous && !trimmed.isEmpty()) {
            result.timings.append({*previous, end.value_or(0),
                                   result.words.size() + (trimmed.data() - part.data()), trimmed.size()});
        }
        result.words += part;
    };
    auto markers = mark.globalMatch(source);
    while (markers.hasNext()) {
        const auto match = markers.next();
        quint32 time = std::max(start, lrcTime(match));
        if (previous && time < *previous) {
            time = *previous;
        }
        append(QStringView(source).sliced(cursor, match.capturedStart() - cursor), time);
        previous = time;
        cursor = match.capturedEnd();
    }
    const auto tail = QStringView(source).sliced(cursor);
    append(tail, std::nullopt);
    if (previous && tail.trimmed().isEmpty()) {
        result.endTimeMs = *previous;
        result.hasKnownEnd = result.endTimeMs > result.startTimeMs;
    }
    return result;
}

struct TtmlRates {
    double frames = 30;
    double nominalFrames = 30;
    double subFrames = 1;
    double ticks = 1;
};

std::optional<TtmlRates> ttmlRates(const QXmlStreamAttributes &attrs)
{
    constexpr auto ns = u"http://www.w3.org/ns/ttml#parameter";
    const auto timeBase = attrs.value(ns, u"timeBase");
    if (!timeBase.isEmpty() && timeBase != u"media") {
        return std::nullopt;
    }
    const auto positiveRate = [](QStringView value, double fallback) {
        if (value.isEmpty()) return fallback;
        bool ok = false;
        const uint parsed = value.toUInt(&ok);
        return ok ? double(parsed) : 0.0;
    };
    const auto frameRate = attrs.value(ns, u"frameRate");
    TtmlRates rates;
    rates.nominalFrames = positiveRate(frameRate, rates.nominalFrames);
    rates.frames = rates.nominalFrames;
    rates.subFrames = positiveRate(attrs.value(ns, u"subFrameRate"), rates.subFrames);
    const auto multiplier = attrs.value(ns, u"frameRateMultiplier").trimmed();
    if (!multiplier.isEmpty()) {
        static const QRegularExpression ratio(QStringLiteral(R"(^(\d+)\s+(\d+)$)"));
        const auto parts = ratio.matchView(multiplier);
        const uint numerator = parts.captured(1).toUInt();
        const uint denominator = parts.captured(2).toUInt();
        if (!numerator || !denominator) return std::nullopt;
        rates.frames *= double(numerator) / denominator;
    }
    rates.ticks = positiveRate(attrs.value(ns, u"tickRate"),
                               frameRate.isEmpty() ? rates.ticks : rates.frames * rates.subFrames);
    if (rates.frames <= 0 || rates.subFrames <= 0 || rates.ticks <= 0) return std::nullopt;
    return rates;
}

std::optional<qint64> ttmlTime(QStringView text, const TtmlRates &rates)
{
    const auto trimmed = text.trimmed();
    static const QRegularExpression clock(QStringLiteral(R"(^(?:(\d{1,4}):)?(\d{1,2}):(\d{1,2})(\.\d+)?$)"));
    static const QRegularExpression frameClock(QStringLiteral(R"(^(\d{1,4}):(\d{2}):(\d{2}):(\d+)(?:\.(\d+))?$)"));
    static const QRegularExpression offset(QStringLiteral(R"(^(\d+(?:\.\d+)?)(ms|s|m|h|f|t)?$)"));
    double ms = 0;
    if (const auto stamp = clock.matchView(trimmed); stamp.hasMatch()) {
        if ((!stamp.capturedView(1).isEmpty() && stamp.captured(2).toUInt() >= 60)
            || stamp.captured(3).toUInt() >= 60) return std::nullopt;
        ms = stamp.captured(1).toUInt() * 3'600'000.0 + stamp.captured(2).toUInt() * 60'000.0
             + (stamp.captured(3).toUInt() + stamp.captured(4).toDouble()) * 1000;
    } else if (const auto stamp = frameClock.matchView(trimmed); stamp.hasMatch()) {
        const double frames = stamp.captured(4).toDouble();
        const double subFrames = stamp.captured(5).toDouble();
        if (stamp.captured(2).toUInt() >= 60 || stamp.captured(3).toUInt() >= 60
            || frames >= rates.nominalFrames || subFrames >= rates.subFrames) return std::nullopt;
        ms = stamp.captured(1).toUInt() * 3'600'000.0 + stamp.captured(2).toUInt() * 60'000.0
             + (stamp.captured(3).toUInt() + (frames + subFrames / rates.subFrames) / rates.frames) * 1000;
    } else {
        const auto duration = offset.matchView(trimmed);
        if (!duration.hasMatch()) {
            return std::nullopt;
        }
        const auto unit = duration.capturedView(2);
        double scale = 1000.0;
        if (unit == u"ms") scale = 1.0;
        else if (unit == u"m") scale = 60'000.0;
        else if (unit == u"h") scale = 3'600'000.0;
        else if (unit == u"f") scale = 1000.0 / rates.frames;
        else if (unit == u"t") scale = 1000.0 / rates.ticks;
        ms = duration.captured(1).toDouble() * scale;
    }
    if (!std::isfinite(ms) || ms > MaxTime) {
        return std::nullopt;
    }
    return qint64(std::llround(ms));
}

struct TtmlFrame {
    QString name;
    qint64 start = 0;
    std::optional<qint64> end;
    qsizetype offset = 0;
    qsizetype childTimings = 0;
    bool hasBegin = false;
    bool hasOwnTiming = false;
    bool hasOwnEnd = false;
    bool hasInheritedTiming = false;
    bool preserveSpace = false;
    /// inside a backing-vocal span
    bool background = false;
    /// a translation or spelling of the line, which isn't sung
    bool aside = false;
    /// the duet singer this element and its children belong to
    QString agent;
};

constexpr auto TtmlMetadataNs = u"http://www.w3.org/ns/ttml#metadata";
constexpr auto XmlNs = u"http://www.w3.org/XML/1998/namespace";
/// where lyrics this app wrote say whose they are
constexpr auto SwiftifyNs = u"urn:swiftify:lyrics";
const auto TtmlFile = QStringLiteral("TTML file");
const auto LrcFile = QStringLiteral("LRC file");
const auto MusicFile = QStringLiteral("Music file");

QString sidecarPath(const QString &musicPath, QLatin1StringView suffix)
{
    const QFileInfo music(musicPath);
    return music.dir().filePath(music.completeBaseName() + suffix);
}

} // namespace

std::optional<Lyrics> Lyrics::fromLrc(const QString &text)
{
    static const QRegularExpression stamp(QStringLiteral(R"(^\[(\d{1,4}):(\d{1,2})(?:[.:](\d{1,6}))?\])"));
    static const QRegularExpression tag(QStringLiteral(R"(^\[[a-zA-Z#]+:.*\]\s*$)"));
    static const QRegularExpression offsetTag(QStringLiteral(R"(^\[offset:\s*([+-]?\d+)\s*\]$)"),
                                               QRegularExpression::CaseInsensitiveOption);

    Lyrics lyrics;
    lyrics.provider = LrcFile;
    qint64 fileOffsetMs = 0;
    QList<LyricLine> plain;
    for (QString line : text.split(u'\n')) {
        if (line.startsWith(QChar::ByteOrderMark)) {
            line.remove(0, 1);
        }
        line = line.trimmed();
        if (const auto offset = offsetTag.match(line); offset.hasMatch()) {
            bool valid = false;
            const int value = offset.captured(1).toInt(&valid);
            if (valid) {
                fileOffsetMs = value;
            }
            continue;
        }
        QList<quint32> starts;
        for (auto match = stamp.match(line); match.hasMatch(); match = stamp.match(line)) {
            starts.append(lrcTime(match));
            line = line.mid(match.capturedLength()).trimmed();
        }
        if (starts.isEmpty()) {
            // a gap between verses is one blank line
            if (line.isEmpty() ? !plain.isEmpty() && !plain.last().words.isEmpty() : !tag.match(line).hasMatch()) {
                plain.append({0, 0, line, {}});
            }
            continue;
        }
        const auto parsed = enhancedLine(line, starts.first());
        for (const auto start : starts) {
            auto cue = parsed;
            const qint64 shift = qint64(start) - parsed.startTimeMs;
            cue.startTimeMs = start;
            if (cue.endTimeMs) {
                cue.endTimeMs = boundedTime(qint64(cue.endTimeMs) + shift);
            }
            for (auto &word : cue.timings) {
                word.startTimeMs = boundedTime(qint64(word.startTimeMs) + shift);
                if (word.endTimeMs) {
                    word.endTimeMs = boundedTime(qint64(word.endTimeMs) + shift);
                }
            }
            lyrics.lines.append(std::move(cue));
        }
    }
    lyrics.synchronized = !lyrics.lines.isEmpty();
    if (!lyrics.synchronized) {
        if (!plain.isEmpty() && plain.last().words.isEmpty()) plain.removeLast();
        lyrics.lines = std::move(plain);
    } else {
        for (auto &cue : lyrics.lines) {
            cue.startTimeMs = boundedTime(qint64(cue.startTimeMs) - fileOffsetMs);
            if (cue.endTimeMs) {
                cue.endTimeMs = boundedTime(qint64(cue.endTimeMs) - fileOffsetMs);
            }
            for (auto &word : cue.timings) {
                word.startTimeMs = boundedTime(qint64(word.startTimeMs) - fileOffsetMs);
                if (word.endTimeMs) {
                    word.endTimeMs = boundedTime(qint64(word.endTimeMs) - fileOffsetMs);
                }
            }
        }
        finishLyrics(lyrics);
    }
    return lyrics.lines.isEmpty() ? std::nullopt : std::optional<Lyrics>(std::move(lyrics));
}

std::optional<Lyrics> Lyrics::fromTtml(const QString &text)
{
    QXmlStreamReader xml(text);
    QList<TtmlFrame> stack;
    Lyrics lyrics;
    lyrics.provider = TtmlFile;
    LyricLine line;
    TtmlRates rates;
    bool root = false;
    bool inLine = false;
    bool apple = false;
    bool declaredUntimed = false;
    bool anyTimedLine = false;
    // Duet singers: the first person declared, or else the first named on a
    // line, leads; a group singing together is never set apart.
    QString leadAgent;
    QStringList groupAgents;
    QString lineAgent;
    while (!xml.atEnd()) {
        const auto token = xml.readNext();
        if (token == QXmlStreamReader::DTD || token == QXmlStreamReader::EntityReference) {
            return std::nullopt;
        }
        if (xml.isStartElement()) {
            const auto name = xml.name();
            const auto attrs = xml.attributes();
            if (!root) {
                if (name != u"tt" || (!xml.namespaceUri().isEmpty() && xml.namespaceUri() != u"http://www.w3.org/ns/ttml")) {
                    return std::nullopt;
                }
                root = true;
                if (const auto from = attrs.value(SwiftifyNs, u"provider").trimmed(); !from.isEmpty()) {
                    lyrics.provider = from.left(80).toString();
                }
                for (const auto &decl : xml.namespaceDeclarations()) {
                    const auto ns = decl.namespaceUri();
                    apple |= ns.startsWith(u"http://music.apple.com/lyric-ttml-internal")
                        || ns.startsWith(u"http://lrc.red");
                }
                for (const auto &attr : attrs) {
                    if (attr.name() == u"timing" && attr.value().compare(u"none", Qt::CaseInsensitive) == 0) {
                        declaredUntimed = true;
                    }
                }
                const auto parsedRates = ttmlRates(attrs);
                if (!parsedRates && !declaredUntimed) return std::nullopt;
                if (parsedRates) rates = *parsedRates;
            }
            const bool timed = !declaredUntimed
                && (name == u"body" || name == u"div" || name == u"p" || name == u"span");
            if (stack.size() >= 64 || (timed && attrs.value(u"timeContainer").compare(u"seq") == 0)) {
                return std::nullopt;
            }
            const auto begin = timed ? attrs.value(u"begin") : QStringView{};
            const auto end = timed ? attrs.value(u"end") : QStringView{};
            const auto dur = timed ? attrs.value(u"dur") : QStringView{};
            const qint64 parentStart = stack.isEmpty() ? 0 : stack.last().start;
            const auto parentEnd = stack.isEmpty() ? std::optional<qint64>{} : stack.last().end;
            const auto beginMs = begin.isEmpty() ? std::optional<qint64>(0) : ttmlTime(begin, rates);
            const auto endMs = end.isEmpty() ? std::optional<qint64>{} : ttmlTime(end, rates);
            const auto durationMs = dur.isEmpty() ? std::optional<qint64>{} : ttmlTime(dur, rates);
            if (!beginMs || (!end.isEmpty() && !endMs) || (!dur.isEmpty() && !durationMs)) {
                return std::nullopt;
            }
            const qint64 base = apple ? 0 : parentStart;
            TtmlFrame frame;
            frame.name = name.toString();
            frame.start = begin.isEmpty() ? parentStart : base + *beginMs;
            frame.end = parentEnd;
            frame.hasBegin = !begin.isEmpty();
            frame.hasOwnEnd = endMs.has_value() || durationMs.has_value();
            frame.hasOwnTiming = frame.hasBegin || frame.hasOwnEnd;
            frame.hasInheritedTiming = !stack.isEmpty()
                && (stack.last().hasOwnTiming || stack.last().hasInheritedTiming);
            const auto space = attrs.value(XmlNs, u"space");
            frame.preserveSpace = space == u"preserve"
                || (space.isEmpty() && !stack.isEmpty() && stack.last().preserveSpace);
            const auto role = name == u"span" ? attrs.value(TtmlMetadataNs, u"role") : QStringView{};
            frame.background = (!stack.isEmpty() && stack.last().background) || role == u"x-bg";
            frame.aside = (!stack.isEmpty() && stack.last().aside) || role == u"x-translation" || role == u"x-roman";
            const auto agent = attrs.value(TtmlMetadataNs, u"agent").trimmed();
            frame.agent = !agent.isEmpty() ? agent.toString() : stack.isEmpty() ? QString() : stack.last().agent;
            if (name == u"agent" && xml.namespaceUri() == TtmlMetadataNs) {
                const auto id = attrs.value(XmlNs, u"id").trimmed();
                if (!id.isEmpty()) {
                    if (attrs.value(u"type") == u"group") groupAgents.append(id.toString());
                    else if (leadAgent.isEmpty()) leadAgent = id.toString();
                }
            }
            if (endMs) {
                frame.end = frame.end ? std::min(*frame.end, base + *endMs) : base + *endMs;
            }
            if (durationMs) {
                const qint64 candidate = frame.start + *durationMs;
                frame.end = frame.end ? std::min(*frame.end, candidate) : candidate;
            }
            if (frame.start > MaxTime || (frame.end && *frame.end > MaxTime)) return std::nullopt;
            if (name == u"p") {
                if (inLine) {
                    return std::nullopt;
                }
                inLine = true;
                line = {quint32(frame.start), frame.end ? quint32(*frame.end) : 0, {}, {}, frame.hasOwnEnd};
                lineAgent = frame.agent;
                if (leadAgent.isEmpty() && !lineAgent.isEmpty() && !groupAgents.contains(lineAgent)) {
                    leadAgent = lineAgent;
                }
            } else if (inLine && name == u"span") {
                frame.offset = frame.background ? line.background.size() : line.words.size();
                frame.childTimings = frame.background ? line.backgroundTimings.size() : line.timings.size();
            } else if (inLine && name == u"br") {
                auto &text = frame.background ? line.background : line.words;
                if (text.endsWith(u' ')) text.chop(1);
                text += u'\n';
            }
            stack.append(std::move(frame));
        } else if (xml.isCharacters() && inLine && !stack.last().aside) {
            auto &text = stack.last().background ? line.background : line.words;
            if (stack.last().preserveSpace) {
                text += xml.text();
            } else {
                // XML formatting whitespace does not participate in lyric timing or wrapping.
                for (const QChar character : xml.text()) {
                    if (character == u' ' || character == u'\n' || character == u'\r' || character == u'\t') {
                        if (!text.isEmpty() && !text.endsWith(u' ') && !text.endsWith(u'\n')) {
                            text += u' ';
                        }
                    } else {
                        text += character;
                    }
                }
            }
        } else if (xml.isEndElement() && !stack.isEmpty()) {
            const auto frame = stack.takeLast();
            auto &cues = frame.background ? line.backgroundTimings : line.timings;
            if (inLine && frame.name == u"span" && frame.hasOwnTiming && frame.childTimings == cues.size()) {
                const auto raw = QStringView(frame.background ? line.background : line.words).sliced(frame.offset);
                const auto word = raw.trimmed();
                if (!word.isEmpty() && frame.start >= line.startTimeMs
                    && (!frame.end || *frame.end >= frame.start)
                    && (cues.isEmpty() || frame.start >= cues.last().startTimeMs)) {
                    const auto end = frame.hasOwnEnd && frame.end ? quint32(*frame.end) : 0;
                    cues.append({quint32(frame.start), end, frame.offset + (word.data() - raw.data()), word.size()});
                }
            } else if (frame.name == u"p") {
                inLine = false;
                const bool timedLine = frame.hasOwnTiming || frame.hasInheritedTiming || !line.timings.isEmpty()
                    || !line.backgroundTimings.isEmpty();
                if (frame.end && *frame.end < frame.start) continue;
                trimCued(line.words, line.timings, false);
                trimCued(line.background, line.backgroundTimings, true);
                if (line.words.isEmpty()) {
                    // only a backing vocal is sung: it is the line
                    line.words = std::exchange(line.background, {});
                    line.timings = std::exchange(line.backgroundTimings, {});
                }
                if (line.words.isEmpty() && !timedLine) continue;
                if (!frame.hasBegin && !line.timings.isEmpty()) {
                    line.startTimeMs = line.timings.first().startTimeMs;
                }
                line.alternate = !lineAgent.isEmpty() && lineAgent != leadAgent && !groupAgents.contains(lineAgent);
                anyTimedLine |= timedLine;
                lyrics.lines.append(std::move(line));
            }
        }
    }
    if (xml.hasError() || std::none_of(lyrics.lines.cbegin(), lyrics.lines.cend(),
                                     [](const auto &entry) { return !entry.words.isEmpty(); })) {
        return std::nullopt;
    }
    lyrics.synchronized = anyTimedLine;
    finishLyrics(lyrics);
    return lyrics;
}

QString Lyrics::editedPath(const QString &musicPath)
{
    return sidecarPath(musicPath, QLatin1StringView(".swiftify.ttml"));
}

std::optional<Lyrics> Lyrics::besideFile(const QString &musicPath)
{
    if (musicPath.isEmpty()) return std::nullopt;
    for (const char *suffix : {".swiftify.ttml", ".lrc", ".LRC", ".Lrc", ".ttml", ".TTML"}) {
        const QString path = sidecarPath(musicPath, QLatin1StringView(suffix));
        QFile file(path);
        if (!QFileInfo(path).isFile() || !file.open(QIODevice::ReadOnly)) {
            continue;
        }
        const auto data = readBounded(file, SidecarLimit);
        if (!data) {
            continue;
        }
        const auto text = QString::fromUtf8(*data);
        auto parsed = path.endsWith(QLatin1StringView(".ttml"), Qt::CaseInsensitive) ? fromTtml(text) : fromLrc(text);
        if (parsed) {
            return parsed;
        }
    }
    return std::nullopt;
}

std::optional<Lyrics> Lyrics::insideFile(const QString &musicPath)
{
    if (musicPath.isEmpty()) return std::nullopt;
    char *kept = swiftify_read_local_lyrics(musicPath.toUtf8().constData());
    if (!kept) return std::nullopt;
    const QString text = QString::fromUtf8(kept);
    swiftify_string_free(kept);
    auto lyrics = text.trimmed().startsWith(u'<') ? fromTtml(text) : fromLrc(text);
    if (lyrics) lyrics->provider = MusicFile;
    return lyrics;
}

QByteArray Lyrics::toTtml() const
{
    const auto time = [](quint32 ms) { return QString::number(ms) + QLatin1StringView("ms"); };
    QByteArray data;
    QXmlStreamWriter xml(&data);
    xml.writeStartDocument();
    const bool duet = std::any_of(lines.cbegin(), lines.cend(), [](const auto &line) { return line.alternate; });
    const bool backing = std::any_of(lines.cbegin(), lines.cend(),
                                     [](const auto &line) { return !line.background.isEmpty(); });
    const QString metadata = QString(TtmlMetadataNs);
    xml.writeStartElement(QStringLiteral("tt"));
    xml.writeDefaultNamespace(QStringLiteral("http://www.w3.org/ns/ttml"));
    if (duet || backing) xml.writeNamespace(metadata, QStringLiteral("ttm"));
    xml.writeAttribute(QStringLiteral("xml:space"), QStringLiteral("preserve"));
    if (!provider.isEmpty() && provider != TtmlFile && provider != LrcFile && provider != MusicFile) {
        xml.writeNamespace(QString(SwiftifyNs), QStringLiteral("sw"));
        xml.writeAttribute(QString(SwiftifyNs), QStringLiteral("provider"), provider);
    }
    if (duet) {
        xml.writeStartElement(QStringLiteral("head"));
        xml.writeStartElement(QStringLiteral("metadata"));
        for (const auto id : {QStringLiteral("v1"), QStringLiteral("v2")}) {
            xml.writeEmptyElement(metadata, QStringLiteral("agent"));
            xml.writeAttribute(QStringLiteral("type"), QStringLiteral("person"));
            xml.writeAttribute(QStringLiteral("xml:id"), id);
        }
        xml.writeEndElement();
        xml.writeEndElement();
    }
    xml.writeStartElement(QStringLiteral("body"));
    xml.writeStartElement(QStringLiteral("div"));
    const auto writeCued = [&](const QString &text, const QList<LyricWord> &timings, quint32 lineStart) {
        qsizetype position = 0;
        for (const auto &word : timings) {
            xml.writeCharacters(text.mid(position, word.offset - position));
            xml.writeStartElement(QStringLiteral("span"));
            xml.writeAttribute(QStringLiteral("begin"), time(word.startTimeMs - lineStart));
            if (word.endTimeMs > word.startTimeMs) {
                xml.writeAttribute(QStringLiteral("end"), time(word.endTimeMs - lineStart));
            }
            xml.writeCharacters(text.mid(word.offset, word.length));
            xml.writeEndElement();
            position = word.offset + word.length;
        }
        xml.writeCharacters(text.mid(position));
    };
    for (const auto &line : lines) {
        if (line.rest) continue;
        xml.writeStartElement(QStringLiteral("p"));
        if (synchronized) {
            xml.writeAttribute(QStringLiteral("begin"), time(line.startTimeMs));
            if (line.hasKnownEnd) xml.writeAttribute(QStringLiteral("end"), time(line.endTimeMs));
        }
        if (duet) xml.writeAttribute(metadata, QStringLiteral("agent"), line.alternate ? QStringLiteral("v2") : QStringLiteral("v1"));
        writeCued(line.words, synchronized ? line.timings : QList<LyricWord>{}, line.startTimeMs);
        if (!line.background.isEmpty()) {
            xml.writeCharacters(QStringLiteral(" "));
            xml.writeStartElement(QStringLiteral("span"));
            xml.writeAttribute(metadata, QStringLiteral("role"), QStringLiteral("x-bg"));
            writeCued(line.background, synchronized ? line.backgroundTimings : QList<LyricWord>{}, line.startTimeMs);
            xml.writeEndElement();
        }
        xml.writeEndElement();
    }
    xml.writeEndElement();
    xml.writeEndElement();
    xml.writeEndElement();
    xml.writeEndDocument();
    return data.size() <= SidecarLimit && !xml.hasError() ? data : QByteArray{};
}

namespace {

/// about how many syllables a line is sung in
double syllables(QStringView text)
{
    double count = 0;
    bool inWord = false, vowel = false;
    for (const QChar ch : text) {
        bool letter = false;
        switch (ch.script()) {
        case QChar::Script_Han: count += 1.8; break;
        case QChar::Script_Hiragana:
        case QChar::Script_Katakana:
        case QChar::Script_Hangul: count += 1; break;
        default: letter = ch.isLetterOrNumber(); break;
        }
        // a syllable to every run of vowels, and one at least to a word
        const bool sung = letter && (ch.isDigit() || QStringView(u"aeiouyàáâãäåæèéêëìíîïòóôõöøùúûüаеёиоуыэюя").contains(ch.toLower()));
        if (sung && !vowel) count += 1;
        if (letter && !inWord && !sung) count += 0.2;
        inWord = letter;
        vowel = sung;
    }
    return std::max(count, 1.0);
}

} // namespace

namespace {

/// letters and digits alone, all small and of one width
QString bare(const QString &text)
{
    QString out;
    for (const QChar ch : text.normalized(QString::NormalizationForm_KC)) {
        if (ch.isLetterOrNumber()) out += ch.toLower();
    }
    return out;
}

/// "Lyrics by: someone", "作曲：誰か" and their like
bool isCredit(const QString &line)
{
    static const QRegularExpression wrapped(QStringLiteral(R"(^[\s(（\[【「『]+|[\s)）\]】」』]+$)"));
    static const QRegularExpression by(QStringLiteral(
        R"(^(?:(?:lyrics?|words|music|written|composed|produced|arranged|mixed|mastered|recorded|performed|engineered|published|all rights)(?:,|\s|&|and)*)+ by\b)"),
        QRegularExpression::CaseInsensitiveOption);
    static const QRegularExpression latin(QStringLiteral(
        R"(\b(?:lyrics?|lyricists?|words|music|compos(?:ers?|ed|ition)|writ(?:ers?|ten)|songwriters?|arrang(?:ers?|ed|ements?)|produc(?:ers?|ed|tion)|mix(?:ed|er|ing)?|master(?:ed|ing)?|engineer(?:s|ed)?|record(?:ed|ing)|vocals?|guitars?|bass|drums?|piano|keyboards?|strings|synth(?:esizers?)?|violins?|viola|cello|percussion|chorus|programming|publish(?:ers?|ed)|copyright|isrc|o\.?p|s\.?p|illust(?:rator|ration)?|movie|tuning|label)\b)"),
        QRegularExpression::CaseInsensitiveOption);
    static const QRegularExpression han(QStringLiteral(
        "作[词詞曲]|[词詞]曲|[编編]曲|填[词詞]|制作|製作|[监監][制製]|混音|母[带帶]|[录錄録]音|和[声聲音]|吉他|[贝貝]斯|[键鍵][盘盤]|"
        "弦[乐樂]|提琴|[钢鋼]琴|ピアノ|ギター|ベース|ドラム|キーボード|ボーカル|コーラス|ミックス|マスタリング|演唱|原唱|翻唱|歌唱|"
        "[调調][教声]|曲[绘繪]|イラスト|[动動][画畫]|映像|出品|[发發]行|版[权權]|策[划劃]|[统統][筹籌]|企[划劃]|宣[发發]|翻[译譯]|歌[词詞]"));
    static const QRegularExpression rights(QStringLiteral("未[经經]|[许許]可|授[权權]|不得|[请請]勿|使用|版[权權]|享有"));

    QString text = line;
    text.remove(wrapped);
    if (text.isEmpty() || text.size() > 200) return false;
    if (by.match(text).hasMatch()) return true;
    qsizetype claims = 0;
    for (auto match = rights.globalMatch(text); match.hasNext(); match.next()) ++claims;
    if (claims >= 3) return true;
    const qsizetype colon = std::min<size_t>(text.indexOf(u':'), text.indexOf(u'：'));
    if (colon <= 0 || colon > 40) return false;
    const QString role = text.left(colon).simplified();
    if (role.size() == 1) return QStringView(u"词詞曲歌唄絵鼓").contains(role.at(0));
    return han.match(role).hasMatch() || latin.match(role).hasMatch();
}

} // namespace

void Lyrics::dropCredits(const QString &title, const QString &artists)
{
    static const QRegularExpression aside(QStringLiteral(R"([(（\[【].*$|\bfeat\b.*$)"), QRegularExpression::CaseInsensitiveOption);
    static const QRegularExpression several(QStringLiteral(R"([,、，/／&＆;；]|\bfeat\b\.?|\bft\b\.?|\bx\b)"),
                                            QRegularExpression::CaseInsensitiveOption);
    const auto words = [this](qsizetype index) { return lines.at(index).words.trimmed(); };
    const auto credit = [&](qsizetype index) { return words(index).isEmpty() || isCredit(words(index)); };
    // and what reads like one with more of them on its far side
    const auto between = [&](qsizetype index, qsizetype step) {
        static const QRegularExpression colon(QStringLiteral("[:：]"));
        if (!words(index).contains(colon)) return false;
        for (qsizetype next = index + step, left = 3; left > 0 && next >= 0 && next < lines.size(); next += step, --left) {
            if (isCredit(words(next))) return true;
        }
        return false;
    };

    qsizetype first = 0;
    // "Song - Singer", or the other way round
    if (!lines.isEmpty() && words(0).contains(QStringLiteral(" - "))) {
        const QString heading = bare(words(0));
        QStringList names = artists.split(several, Qt::SkipEmptyParts);
        names.append(QString(title).remove(aside));
        const bool named = std::any_of(names.cbegin(), names.cend(), [&](const QString &name) {
            const QString plain = bare(QString(name).remove(aside));
            return !plain.isEmpty() && heading.contains(plain);
        });
        if (named || (lines.size() > 1 && isCredit(words(1)))) first = 1;
    }
    while (first < lines.size() && (credit(first) || (first > 0 && between(first, 1)))) ++first;
    qsizetype last = lines.size();
    while (last > first && (credit(last - 1) || (last < lines.size() && between(last - 1, -1)))) --last;
    // of lines that are nothing else, these may be all there is to show
    if (first >= last) return;
    lines = lines.sliced(first, last - first);
}

void Lyrics::markRests(quint32 durationMs)
{
    if (!synchronized) return;
    /// shorter than this, the singer is only drawing breath
    constexpr qint64 shortest = 5000;
    /// longer than this, the words are more likely to be missing
    constexpr qint64 longest = 150'000;
    /// a line that ends just as the next starts was given the end it had to have
    constexpr qint64 adjoining = 60;

    // what the lyrics came with: a note, or no words, also ends the line before
    QList<LyricLine> sung;
    sung.reserve(lines.size() + 4);
    for (auto &line : lines) {
        const bool silent = line.rest || (line.background.isEmpty()
            && std::none_of(line.words.cbegin(), line.words.cend(), [](QChar ch) { return ch.isLetterOrNumber(); }));
        if (!silent) {
            sung.append(std::move(line));
        } else if (!sung.isEmpty() && !sung.last().hasKnownEnd && line.startTimeMs > sung.last().startTimeMs) {
            sung.last().endTimeMs = line.startTimeMs;
            sung.last().hasKnownEnd = true;
        }
    }
    lines = std::move(sung);
    if (lines.isEmpty()) return;

    // how long a syllable of this song takes, for lines that don't say when
    // they end: as in most of those followed by another
    QList<double> paces;
    for (qsizetype index = 0; index + 1 < lines.size(); ++index) {
        const qint64 taken = qint64(lines.at(index + 1).startTimeMs) - lines.at(index).startTimeMs;
        if (taken > 400 && taken < 12'000) paces.append(double(taken) / syllables(lines.at(index).words));
    }
    double pace = 350;
    if (paces.size() >= 4) {
        const auto middle = paces.begin() + paces.size() * 3 / 5;
        std::nth_element(paces.begin(), middle, paces.end());
        pace = std::clamp(*middle, 120.0, 1200.0);
    }

    QList<LyricLine> marked;
    marked.reserve(lines.size() + 4);
    const auto rest = [&marked](qint64 from, qint64 until) {
        if (until - from < shortest || until - from > longest) return;
        LyricLine line;
        line.startTimeMs = quint32(from);
        line.endTimeMs = quint32(until);
        line.hasKnownEnd = true;
        line.rest = true;
        marked.append(line);
    };
    rest(0, lines.first().startTimeMs);
    qint64 sungUntil = 0;
    for (qsizetype index = 0; index < lines.size(); ++index) {
        auto &line = lines[index];
        // the next to begin after this one, and not with it
        qsizetype next = index + 1;
        while (next < lines.size() && lines.at(next).startTimeMs <= line.startTimeMs) ++next;
        const bool last = next >= lines.size();
        const qint64 until = last ? qint64(durationMs) : qint64(lines.at(next).startTimeMs);

        // when its last word begins, and how much of it is sung from there
        const LyricWord *word = hasSungWord(line.timings) ? &line.timings.last() : nullptr;
        const qint64 from = word ? word->startTimeMs : line.startTimeMs;
        const QStringView words = word ? QStringView(line.words).mid(word->offset) : QStringView(line.words);
        const qint64 guess = from + std::clamp(qint64(syllables(words) * pace * 1.25) + 600, qint64(1500), qint64(12'000));
        const bool told = line.hasKnownEnd && line.endTimeMs > line.startTimeMs
            && !(until > 0 && line.endTimeMs + adjoining >= until && guess < until);
        qint64 end = told ? qint64(line.endTimeMs) : until > 0 ? std::min(guess, std::max<qint64>(until, line.startTimeMs)) : guess;
        if (until - end >= shortest && !told) {
            line.endTimeMs = boundedTime(end);
            line.hasKnownEnd = false;
        } else if (!told) {
            end = std::max<qint64>(end, until > 0 && !last ? until : end);
        }
        for (const auto &part : line.backgroundTimings) end = std::max<qint64>(end, part.endTimeMs);
        sungUntil = std::max(sungUntil, end);
        marked.append(line);
        if (next == index + 1) rest(sungUntil, until);
    }
    lines = std::move(marked);
}

bool Lyrics::editLine(int index, quint32 start, const QString &text)
{
    if (!synchronized || index < 0 || index >= lines.size() || text.trimmed().isEmpty()) {
        return false;
    }
    auto &line = lines[index];
    line.rest = false;
    const qint64 delta = qint64(boundedTime(start)) - line.startTimeMs;
    line.startTimeMs = boundedTime(qint64(line.startTimeMs) + delta);
    line.endTimeMs = boundedTime(qint64(line.endTimeMs) + delta);
    for (auto &word : line.backgroundTimings) {
        word.startTimeMs = boundedTime(qint64(word.startTimeMs) + delta);
        if (word.endTimeMs) word.endTimeMs = boundedTime(qint64(word.endTimeMs) + delta);
    }
    if (line.words == text) {
        for (auto &word : line.timings) {
            word.startTimeMs = boundedTime(qint64(word.startTimeMs) + delta);
            if (word.endTimeMs) word.endTimeMs = boundedTime(qint64(word.endTimeMs) + delta);
        }
    } else {
        line.words = text.trimmed();
        line.timings.clear();
    }
    sortAndFinish(lines);
    return true;
}

std::optional<Lyrics> Lyrics::fromJson(const QByteArray &json)
{
    QJsonParseError error;
    const QJsonObject object = QJsonDocument::fromJson(json, &error).object();
    if (error.error != QJsonParseError::NoError || !object.contains(QStringLiteral("lines"))) {
        return std::nullopt;
    }
    Lyrics lyrics;
    lyrics.language = object.value(QStringLiteral("language")).toString();
    lyrics.provider = object.value(QStringLiteral("provider")).toString();
    lyrics.synchronized = object.value(QStringLiteral("syncType")).toString() == QLatin1StringView("lineSynced");
    for (const QJsonValue &value : object.value(QStringLiteral("lines")).toArray()) {
        const QJsonObject line = value.toObject();
        const auto end = boundedTime(line.value(QStringLiteral("endTimeMs")).toInteger());
        lyrics.lines.append({
            boundedTime(line.value(QStringLiteral("startTimeMs")).toInteger()),
            end,
            line.value(QStringLiteral("words")).toString(),
            {},
            end > 0,
        });
    }
    finishLyrics(lyrics);
    return lyrics;
}

std::optional<Lyrics> Lyrics::fromYoutubeMusic(const QByteArray &json)
{
    const QJsonObject data = QJsonDocument::fromJson(json).object();
    const auto lines = data.value(QStringLiteral("lines")).toArray();
    if (lines.isEmpty()) {
        return std::nullopt;
    }
    Lyrics lyrics;
    lyrics.provider = data.value(QStringLiteral("source")).toString();
    lyrics.synchronized = data.value(QStringLiteral("timed")).toBool();
    for (const auto &value : lines) {
        const QJsonObject line = value.toObject();
        const auto end = boundedTime(line.value(QStringLiteral("endMs")).toInteger());
        lyrics.lines.append({
            boundedTime(line.value(QStringLiteral("startMs")).toInteger()),
            end,
            line.value(QStringLiteral("text")).toString(),
            {},
            end > 0,
        });
    }
    if (std::none_of(lyrics.lines.cbegin(), lyrics.lines.cend(), [](const LyricLine &line) { return !line.words.trimmed().isEmpty(); })) {
        return std::nullopt;
    }
    finishLyrics(lyrics);
    return lyrics;
}

std::optional<Lyrics> Lyrics::fromLrclib(const QByteArray &json, int durationMs)
{
    const QJsonObject data = QJsonDocument::fromJson(json).object();
    const QString provider = data.value(QStringLiteral("captionKind")).toString() == QLatin1StringView("automatic")
        ? QStringLiteral("YouTube Automatic Captions") : data.value(QStringLiteral("provider")).toString();
    const bool original = data.value(QStringLiteral("originalVersion")).toBool();
    const QString syncedText = data.value(QStringLiteral("syncedLyrics")).toString();
    const bool ttml = syncedText.trimmed().startsWith(QLatin1Char('<'));
    auto timed = ttml ? fromTtml(syncedText) : fromLrc(syncedText);
    const bool withinDuration = durationMs <= 0
        || (timed && !timed->lines.isEmpty() && timed->lines.last().startTimeMs <= qint64(durationMs) + 15'000);
    if (timed && !original && timed->synchronized
        && std::any_of(timed->lines.cbegin(), timed->lines.cend(), [](const LyricLine &line) { return !line.words.isEmpty(); })
        && withinDuration) {
        timed->provider = provider.isEmpty() ? QStringLiteral("LRCLIB") : provider;
        return timed;
    }

    const QString plain = data.value(QStringLiteral("plainLyrics")).toString().trimmed();
    if (plain.isEmpty()) {
        if (timed && !timed->synchronized) {
            timed->provider = provider.isEmpty() ? QStringLiteral("LRCLIB") : provider;
            timed->originalVersion = original;
            return timed;
        }
        return std::nullopt;
    }
    Lyrics lyrics;
    lyrics.provider = provider.isEmpty() ? QStringLiteral("LRCLIB") : provider;
    lyrics.originalVersion = original;
    for (const QString &line : plain.split(u'\n')) {
        lyrics.lines.append({0, 0, line.trimmed(), {}});
    }
    return lyrics;
}

int Lyrics::lineIndex(qint64 positionMs) const
{
    if (!synchronized || lines.isEmpty()) {
        return -1;
    }
    qsizetype lower = 0;
    qsizetype upper = lines.size();
    while (lower < upper) {
        const qsizetype middle = lower + (upper - lower) / 2;
        if (lines.at(middle).startTimeMs <= positionMs) {
            lower = middle + 1;
        } else {
            upper = middle;
        }
    }
    if (lower == 0) return -1;
    // Simultaneous entries keep the first (usually the main vocal) as the scroll target.
    const auto coincident = std::lower_bound(lines.cbegin(), lines.cbegin() + lower,
        lines.at(lower - 1).startTimeMs,
        [](const LyricLine &line, quint32 start) { return line.startTimeMs < start; });
    return int(coincident - lines.cbegin());
}

std::pair<int, int> Lyrics::sungLines(int index, qint64 positionMs) const
{
    if (index < 0 || index >= lines.size()) return {-1, -1};
    const quint32 start = lines.at(index).startTimeMs;
    int last = index;
    while (last + 1 < lines.size() && lines.at(last + 1).startTimeMs == start && start <= positionMs) ++last;
    // a line that runs on a little past the next one's start was only timed loosely
    constexpr qint64 overlap = 700;
    int first = index;
    for (int row = index - 1; row >= std::max(0, index - 2); --row) {
        const auto &line = lines.at(row);
        if (line.rest || !line.hasKnownEnd) break;
        if (line.endTimeMs > positionMs && line.endTimeMs >= start + overlap) first = row;
    }
    return {first, last};
}

int Lyrics::wordIndex(int row, qint64 positionMs) const
{
    if (row < 0 || row >= lines.size()) {
        return -1;
    }
    const auto &words = lines.at(row).timings;
    const auto next = std::upper_bound(words.cbegin(), words.cend(), positionMs,
                                       [](qint64 ms, const LyricWord &word) { return ms < word.startTimeMs; });
    return next != words.cbegin() && positionMs < (next - 1)->endTimeMs ? int(next - words.cbegin()) - 1 : -1;
}

LyricsModel::LyricsModel(QObject *parent)
    : QAbstractListModel(parent)
{
}

int LyricsModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_lines.size());
}

QVariant LyricsModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_lines.size()) {
        return {};
    }
    const LyricLine &line = m_lines.at(index.row());
    switch (role) {
    case WordsRole: return line.words;
    case StartTimeMsRole: return line.startTimeMs;
    case EndTimeMsRole: return line.endTimeMs;
    case HasWordTimingsRole: return hasSungWord(line.timings);
    case BackgroundRole: return line.background;
    case HasBackgroundTimingsRole: return hasSungWord(line.backgroundTimings);
    case AlternateRole: return line.alternate;
    case TranslationRole: return m_translations.value(index.row());
    case RomajiRole: return m_readings.value(index.row()).romaji;
    case RubyRole: return m_readings.value(index.row()).ruby;
    case RestRole: return line.rest;
    default: return {};
    }
}

QHash<int, QByteArray> LyricsModel::roleNames() const
{
    return {{WordsRole, "words"}, {StartTimeMsRole, "startTimeMs"}, {EndTimeMsRole, "endTimeMs"},
            {HasWordTimingsRole, "hasWordTimings"}, {BackgroundRole, "background"},
            {HasBackgroundTimingsRole, "hasBackgroundTimings"}, {AlternateRole, "alternate"},
            {TranslationRole, "translation"}, {RomajiRole, "romaji"}, {RubyRole, "ruby"},
            {RestRole, "rest"}};
}

void LyricsModel::setLines(const QList<LyricLine> &lines)
{
    beginResetModel();
    m_lines = lines;
    m_translations.clear();
    m_readings.clear();
    endResetModel();
    emit countChanged();
}

void LyricsModel::refresh(const QList<int> &roles)
{
    if (!m_lines.isEmpty()) emit dataChanged(index(0), index(rowCount() - 1), roles);
}

void LyricsModel::setTranslations(const QStringList &translations)
{
    if (m_translations == translations) return;
    m_translations = translations;
    refresh({TranslationRole});
}

void LyricsModel::setTranslation(int row, const QString &translation)
{
    if (row < 0 || row >= m_lines.size() || m_translations.value(row) == translation) return;
    m_translations.resize(m_lines.size());
    m_translations[row] = translation;
    emit dataChanged(index(row), index(row), {TranslationRole});
}

void LyricsModel::setReadings(const QList<Reading> &readings)
{
    if (m_readings.isEmpty() && readings.isEmpty()) return;
    m_readings = readings;
    refresh({RomajiRole, RubyRole});
}

} // namespace swiftify
