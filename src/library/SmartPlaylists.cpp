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

#include "library/SmartPlaylists.h"

#include "core/BoundedRead.h"
#include "library/LocalLibrary.h"
#include "library/SongQuery.h"
#include "playback/SongAnalysis.h"
#include "stats/PlayHistory.h"

#include <QCryptographicHash>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QJSEngine>
#include <QJsonArray>
#include <QJsonDocument>
#include <QLoggingCategory>
#include <QRegularExpression>
#include <QSaveFile>
#include <QUuid>

#include <algorithm>
#include <cmath>

namespace swiftify {

namespace {

Q_LOGGING_CATEGORY(lcSmart, "swiftify.smartplaylists")

SmartPlaylists *s_instance = nullptr;

constexpr int kVersion = 1;
constexpr qint64 kMostBytes = 1024 * 1024;
constexpr qsizetype kMostPlaylists = 200;
constexpr qsizetype kMostRules = 12;
constexpr qsizetype kLongestText = 200;
constexpr int kMostSongs = 1000;
constexpr int kRecentDays = 30;

enum class Kind { Text, Number, Days, Source, Unknown };

Kind kindOf(const QString &field)
{
    static const QHash<QString, Kind> kinds {
        {QStringLiteral("title"), Kind::Text},          {QStringLiteral("artist"), Kind::Text},
        {QStringLiteral("album"), Kind::Text},          {QStringLiteral("genre"), Kind::Text},
        {QStringLiteral("plays"), Kind::Number},        {QStringLiteral("recentPlays"), Kind::Number},
        {QStringLiteral("minutes"), Kind::Number},      {QStringLiteral("tempo"), Kind::Number},
        {QStringLiteral("year"), Kind::Number},         {QStringLiteral("lastPlayed"), Kind::Days},
        {QStringLiteral("firstPlayed"), Kind::Days},    {QStringLiteral("source"), Kind::Source},
    };
    return kinds.value(field, Kind::Unknown);
}

QStringList opsOf(Kind kind)
{
    switch (kind) {
    case Kind::Text: return {QStringLiteral("contains"), QStringLiteral("lacks"), QStringLiteral("is")};
    case Kind::Number: return {QStringLiteral("atLeast"), QStringLiteral("atMost")};
    case Kind::Days: return {QStringLiteral("within"), QStringLiteral("before")};
    case Kind::Source: return {QStringLiteral("is")};
    case Kind::Unknown: break;
    }
    return {};
}

const QStringList kSorts {QStringLiteral("plays"),  QStringLiteral("recentPlays"), QStringLiteral("recent"),
                          QStringLiteral("oldest"), QStringLiteral("added"),       QStringLiteral("title"),
                          QStringLiteral("artist"), QStringLiteral("length"),      QStringLiteral("tempo"),
                          QStringLiteral("random")};

/// a rule, made ready
struct Rule {
    QString field;
    Kind kind = Kind::Unknown;
    QString op;
    QString text;
    double number = 0;
};

bool meets(const Rule &rule, const SmartPlaylists::Candidate &candidate, const QDateTime &now)
{
    switch (rule.kind) {
    case Kind::Text: {
        const auto &song = candidate.song;
        const QString value = textmatch::folded(rule.field == QLatin1StringView("title") ? song.name
                                                : rule.field == QLatin1StringView("artist") ? song.artists
                                                : rule.field == QLatin1StringView("album") ? song.albumName
                                                                                           : candidate.genre);
        if (rule.op == QLatin1StringView("is")) return value == rule.text;
        return value.contains(rule.text) == (rule.op == QLatin1StringView("contains"));
    }
    case Kind::Number: {
        double value = 0;
        if (rule.field == QLatin1StringView("plays")) value = candidate.plays;
        else if (rule.field == QLatin1StringView("recentPlays")) value = candidate.recentPlays;
        else if (rule.field == QLatin1StringView("minutes")) value = candidate.song.durationMs / 60'000.0;
        else if (rule.field == QLatin1StringView("tempo")) value = candidate.tempo;
        else value = candidate.year;
        // a song whose length, tempo or year isn't known is neither
        if (value == 0 && !rule.field.endsWith(QLatin1StringView("lays"))) return false;
        return rule.op == QLatin1StringView("atLeast") ? value >= rule.number : value <= rule.number;
    }
    case Kind::Days: {
        const bool isLast = rule.field == QLatin1StringView("lastPlayed");
        const QDateTime &at = isLast ? candidate.last : candidate.first;
        // one never heard wasn't heard lately either
        if (!at.isValid()) return isLast && rule.op == QLatin1StringView("before");
        const bool within = at >= now.addSecs(qint64(-rule.number * 24 * 60 * 60));
        return within == (rule.op == QLatin1StringView("within"));
    }
    case Kind::Source:
        return rule.text == QLatin1StringView("file") ? candidate.song.isLocalFile()
                                                      : !candidate.song.isLocalFile();
    case Kind::Unknown: break;
    }
    return false;
}

} // namespace

SmartPlaylists::SmartPlaylists(PlayHistory *history, LocalLibrary *files, const QString &path,
                               const QString &tempoDirectory, std::function<bool(const Song &)> canPlay,
                               QObject *parent)
    : QObject(parent)
    , m_history(history)
    , m_files(files)
    , m_path(path)
    , m_tempoDirectory(tempoDirectory)
    , m_canPlay(std::move(canPlay))
    , m_playlists(new PlaylistListModel(this))
{
    if (!s_instance) s_instance = this;
    load();
    publish();
    if (m_files) {
        // what they hold of the music files is known once those are
        connect(m_files, &LocalLibrary::scanned, this, &SmartPlaylists::publish);
    }
}

SmartPlaylists::~SmartPlaylists()
{
    if (s_instance == this) s_instance = nullptr;
}

SmartPlaylists *SmartPlaylists::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

// --- keeping them --------------------------------------------------------------------

void SmartPlaylists::load()
{
    if (m_path.isEmpty() || !QFileInfo::exists(m_path)) return;
    m_readable = false;
    QFile file(m_path);
    if (!file.open(QIODevice::ReadOnly)) {
        qCWarning(lcSmart).noquote() << "could not read" << m_path << ':' << file.errorString();
        return;
    }
    const auto data = readBounded(file, kMostBytes);
    const QJsonObject root = data ? QJsonDocument::fromJson(*data).object() : QJsonObject();
    if (root.value(QStringLiteral("version")).toInt() != kVersion) {
        qCWarning(lcSmart).noquote() << "not smart playlists this app reads:" << m_path;
        return;
    }
    m_readable = true;
    static const QRegularExpression known(QStringLiteral("\\Asmart:[A-Za-z0-9_-]{1,64}\\z"));
    for (const QJsonValue &value : root.value(QStringLiteral("playlists")).toArray()) {
        const QJsonObject object = value.toObject();
        const QString id = object.value(QStringLiteral("id")).toString();
        if (!known.match(id).hasMatch() || find(id) || m_stored.size() >= kMostPlaylists) continue;
        m_stored.append({id, sanitised(object.toVariantMap())});
    }
}

bool SmartPlaylists::keep() const
{
    if (m_path.isEmpty()) return true;
    if (!m_readable) {
        qCWarning(lcSmart).noquote() << "not kept: what is there could not be read:" << m_path;
        return false;
    }
    QJsonArray playlists;
    for (const Stored &stored : m_stored) {
        QJsonObject object = stored.definition;
        object.insert(QStringLiteral("id"), stored.id);
        playlists.append(object);
    }
    QSaveFile file(m_path);
    if (!file.open(QIODevice::WriteOnly)) return false;
    file.write(QJsonDocument(QJsonObject {{QStringLiteral("version"), kVersion},
                                          {QStringLiteral("playlists"), playlists}})
                   .toJson(QJsonDocument::Compact));
    return file.commit();
}

const SmartPlaylists::Stored *SmartPlaylists::find(const QString &id) const
{
    const auto found = std::find_if(m_stored.cbegin(), m_stored.cend(),
                                    [&](const Stored &stored) { return stored.id == id; });
    return found == m_stored.cend() ? nullptr : &*found;
}

QJsonObject SmartPlaylists::sanitised(const QVariantMap &definition)
{
    QJsonArray rules;
    for (const QVariant &value : definition.value(QStringLiteral("rules")).toList()) {
        const QVariantMap rule = value.toMap();
        const QString field = rule.value(QStringLiteral("field")).toString();
        const Kind kind = kindOf(field);
        const QStringList ops = opsOf(kind);
        const QString op = rule.value(QStringLiteral("op")).toString();
        if (ops.isEmpty() || rules.size() >= kMostRules) continue;
        QJsonObject kept {{QStringLiteral("field"), field},
                          {QStringLiteral("op"), ops.contains(op) ? op : ops.first()}};
        const QVariant what = rule.value(QStringLiteral("value"));
        if (kind == Kind::Text) {
            const QString text = what.toString().trimmed().left(kLongestText);
            if (text.isEmpty()) continue;
            kept.insert(QStringLiteral("value"), text);
        } else if (kind == Kind::Source) {
            kept.insert(QStringLiteral("value"), what.toString() == QLatin1StringView("file")
                                                     ? QStringLiteral("file") : QStringLiteral("online"));
        } else {
            bool number = false;
            const double amount = what.toDouble(&number);
            if (!number || !std::isfinite(amount)) continue;
            kept.insert(QStringLiteral("value"), std::clamp(amount, 0.0, 100'000.0));
        }
        rules.append(kept);
    }
    const QString sort = definition.value(QStringLiteral("sort")).toString();
    return {{QStringLiteral("name"), definition.value(QStringLiteral("name")).toString().simplified().left(kLongestText)},
            {QStringLiteral("match"), definition.value(QStringLiteral("match")).toString() == QLatin1StringView("any")
                                          ? QStringLiteral("any") : QStringLiteral("all")},
            {QStringLiteral("rules"), rules},
            {QStringLiteral("sort"), kSorts.contains(sort) ? sort : kSorts.first()},
            {QStringLiteral("limit"), std::clamp(definition.value(QStringLiteral("limit")).toInt(), 0, kMostSongs)}};
}

QVariantMap SmartPlaylists::definition(const QString &id) const
{
    const Stored *stored = find(id);
    return stored ? stored->definition.toVariantMap() : QVariantMap {};
}

QString SmartPlaylists::save(const QString &id, const QVariantMap &definition)
{
    const QJsonObject kept = sanitised(definition);
    if (kept.value(QStringLiteral("name")).toString().isEmpty()) return {};
    const QList<Stored> before = m_stored;
    QString saved = id;
    if (id.isEmpty()) {
        if (m_stored.size() >= kMostPlaylists) return {};
        saved = QStringLiteral("smart:") + QUuid::createUuid().toString(QUuid::WithoutBraces);
        m_stored.prepend({saved, kept});
    } else {
        const auto found = std::find_if(m_stored.begin(), m_stored.end(),
                                        [&](const Stored &stored) { return stored.id == id; });
        if (found == m_stored.end()) return {};
        found->definition = kept;
    }
    if (!keep()) {
        m_stored = before;
        return {};
    }
    publish();
    emit changed();
    return saved;
}

bool SmartPlaylists::remove(const QString &id)
{
    const QList<Stored> before = m_stored;
    if (m_stored.removeIf([&](const Stored &stored) { return stored.id == id; }) == 0) return false;
    if (!keep()) {
        m_stored = before;
        return false;
    }
    publish();
    emit changed();
    return true;
}

// --- what they hold ------------------------------------------------------------------

bool SmartPlaylists::asksForTempo(const QJsonObject &definition)
{
    if (definition.value(QStringLiteral("sort")).toString() == QLatin1StringView("tempo")) return true;
    const QJsonArray rules = definition.value(QStringLiteral("rules")).toArray();
    return std::any_of(rules.cbegin(), rules.cend(), [](const QJsonValue &rule) {
        return rule.toObject().value(QStringLiteral("field")).toString() == QLatin1StringView("tempo");
    });
}

QList<SmartPlaylists::Candidate> SmartPlaylists::candidates(bool withTempi) const
{
    QList<Candidate> found;
    QHash<QString, qsizetype> places;
    if (m_files) {
        const auto songs = m_files->allSongs();
        for (const Song &song : songs) {
            if (places.contains(song.uri)) continue;
            places.insert(song.uri, found.size());
            Candidate candidate;
            candidate.song = song;
            const QVariantMap tags = m_files->tagsOf(song.uri);
            candidate.genre = tags.value(QStringLiteral("genre")).toString();
            candidate.year = tags.value(QStringLiteral("date")).toString().left(4).toInt();
            found.append(std::move(candidate));
        }
    }
    if (m_history) {
        const QDateTime recent = QDateTime::currentDateTime().addDays(-kRecentDays);
        for (const PlayRecord &record : m_history->records()) {
            auto place = places.constFind(record.song.uri);
            if (place == places.cend()) {
                // a file that is in the library no more, and may be gone
                if (record.song.isLocalFile() || (m_canPlay && !m_canPlay(record.song))) continue;
                place = places.insert(record.song.uri, found.size());
                Candidate candidate;
                candidate.song = record.song;
                found.append(std::move(candidate));
            }
            Candidate &candidate = found[*place];
            // as it was called when it was heard last
            if (!candidate.song.isLocalFile()) candidate.song = record.song;
            ++candidate.plays;
            if (record.startedAt >= recent) ++candidate.recentPlays;
            if (!candidate.first.isValid() || record.startedAt < candidate.first) candidate.first = record.startedAt;
            if (!candidate.last.isValid() || record.startedAt > candidate.last) candidate.last = record.startedAt;
        }
    }
    if (withTempi) {
        for (Candidate &candidate : found) {
            candidate.tempo = SongAnalysis::keptTempo(m_tempoDirectory, candidate.song);
        }
    }
    return found;
}

QList<Song> SmartPlaylists::pick(const QJsonObject &definition, const QList<Candidate> &candidates,
                                 const QDateTime &now)
{
    QList<Rule> rules;
    for (const QJsonValue &value : definition.value(QStringLiteral("rules")).toArray()) {
        const QJsonObject object = value.toObject();
        const QString field = object.value(QStringLiteral("field")).toString();
        const QJsonValue what = object.value(QStringLiteral("value"));
        const Kind kind = kindOf(field);
        rules.append({field, kind, object.value(QStringLiteral("op")).toString(),
                      kind == Kind::Text ? textmatch::folded(what.toString()) : what.toString(), what.toDouble()});
    }
    const bool any = definition.value(QStringLiteral("match")).toString() == QLatin1StringView("any");
    const auto isMet = [&](const Candidate &candidate) {
        const auto met = [&](const Rule &rule) { return meets(rule, candidate, now); };
        if (rules.isEmpty()) return true;
        return any ? std::any_of(rules.cbegin(), rules.cend(), met) : std::all_of(rules.cbegin(), rules.cend(), met);
    };
    QList<const Candidate *> picked;
    for (const Candidate &candidate : candidates) {
        if (isMet(candidate)) picked.append(&candidate);
    }

    const QString sort = definition.value(QStringLiteral("sort")).toString();
    const auto by = [&](auto value) {
        std::stable_sort(picked.begin(), picked.end(),
                         [&](const Candidate *a, const Candidate *b) { return value(*a) < value(*b); });
    };
    const auto since = [](const QDateTime &at) { return at.isValid() ? at.toSecsSinceEpoch() : 0; };
    if (sort == QLatin1StringView("plays")) by([](const Candidate &c) { return -c.plays; });
    else if (sort == QLatin1StringView("recentPlays")) by([](const Candidate &c) { return -c.recentPlays; });
    else if (sort == QLatin1StringView("recent")) by([&](const Candidate &c) { return -since(c.last); });
    else if (sort == QLatin1StringView("oldest")) by([&](const Candidate &c) { return since(c.last); });
    else if (sort == QLatin1StringView("added")) by([&](const Candidate &c) { return -since(c.first); });
    else if (sort == QLatin1StringView("title")) by([](const Candidate &c) { return textmatch::folded(c.song.name); });
    else if (sort == QLatin1StringView("artist")) by([](const Candidate &c) { return textmatch::folded(c.song.artists); });
    else if (sort == QLatin1StringView("length")) by([](const Candidate &c) { return c.song.durationMs; });
    else if (sort == QLatin1StringView("tempo")) by([](const Candidate &c) { return c.tempo; });
    else if (sort == QLatin1StringView("random")) {
        // another order each day, and the same one all day long
        const size_t seed = qHash(now.date().toJulianDay());
        by([seed](const Candidate &c) { return qHash(c.song.uri, seed); });
    }

    const int limit = definition.value(QStringLiteral("limit")).toInt();
    if (picked.size() > (limit > 0 ? limit : kMostSongs)) picked.resize(limit > 0 ? limit : kMostSongs);
    QList<Song> songs;
    songs.reserve(picked.size());
    for (const Candidate *candidate : std::as_const(picked)) songs.append(candidate->song.freshInstance());
    return songs;
}

Playlist SmartPlaylists::playlist(const QString &id) const
{
    for (const Playlist &playlist : m_playlists->items()) {
        if (playlist.id == id) return playlist;
    }
    return {};
}

QList<Song> SmartPlaylists::songsOf(const QString &id) const
{
    const Stored *stored = find(id);
    if (!stored) return {};
    return pick(stored->definition, candidates(asksForTempo(stored->definition)), QDateTime::currentDateTime());
}

QVariantMap SmartPlaylists::preview(const QVariantMap &definition) const
{
    const QJsonObject clean = sanitised(definition);
    const QList<Song> songs = pick(clean, candidates(asksForTempo(clean)), QDateTime::currentDateTime());
    QStringList names;
    for (const Song &song : songs.first(std::min<qsizetype>(3, songs.size()))) names.append(song.name);
    return {{QStringLiteral("count"), int(songs.size())}, {QStringLiteral("names"), names}};
}

void SmartPlaylists::refresh()
{
    publish();
}

void SmartPlaylists::publish()
{
    QList<Playlist> playlists;
    if (!m_stored.isEmpty()) {
        const bool tempi = std::any_of(m_stored.cbegin(), m_stored.cend(),
                                       [](const Stored &stored) { return asksForTempo(stored.definition); });
        const QList<Candidate> all = candidates(tempi);
        const QDateTime now = QDateTime::currentDateTime();
        for (const Stored &stored : std::as_const(m_stored)) {
            const QList<Song> songs = pick(stored.definition, all, now);
            Playlist playlist;
            playlist.id = stored.id;
            playlist.name = stored.definition.value(QStringLiteral("name")).toString();
            playlist.songCount = int(songs.size());
            for (const Song &song : songs) {
                if (song.artworkUrl.isEmpty()) continue;
                playlist.artworkUrl = song.artworkUrl;
                break;
            }
            playlists.append(std::move(playlist));
        }
    }
    m_playlists->setItems(playlists);
}

} // namespace swiftify
