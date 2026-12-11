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

#include "playback/LyricsFinder.h"

#include "app/Settings.h"
#include "core/PlaybackCore.h"
#include "playback/PlaybackController.h"

#include <QJSEngine>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>

namespace swiftify {

namespace {

LyricsFinder *s_instance = nullptr;

/// how the lyrics begin
QString preview(const Lyrics &lyrics)
{
    QStringList lines;
    for (const auto &line : lyrics.lines) {
        const QString words = line.words.simplified();
        if (words.isEmpty() || line.rest) continue;
        lines.append(words);
        if (lines.size() == 3) break;
    }
    return lines.join(u'\n');
}

QString timing(const Lyrics &lyrics)
{
    if (!lyrics.synchronized) return QStringLiteral("none");
    const bool byWord = std::any_of(lyrics.lines.cbegin(), lyrics.lines.cend(),
                                    [](const LyricLine &line) { return line.timings.size() > 1; });
    return byWord ? QStringLiteral("word") : QStringLiteral("line");
}

/// lyrics as the core takes those that are known already
QJsonObject known(const Lyrics &lyrics)
{
    QJsonArray lines;
    for (const auto &line : lyrics.lines) {
        if (line.rest) continue;
        lines.append(QJsonObject {{QStringLiteral("text"), line.words},
                                  {QStringLiteral("startMs"), qint64(line.startTimeMs)}});
    }
    return {{QStringLiteral("lines"), lines}, {QStringLiteral("timed"), lyrics.synchronized}};
}

} // namespace

LyricsFinder::LyricsFinder(PlaybackController *player, PlaybackCore *core, Settings *settings, QObject *parent)
    : QObject(parent)
    , m_player(player)
    , m_core(core)
    , m_settings(settings)
{
    connect(m_player, &PlaybackController::currentSongChanged, this, [this] {
        if (!m_player->hasSong() || m_player->currentSong().uri != m_song.uri) clear();
    });
    s_instance = this;
}

LyricsFinder::~LyricsFinder()
{
    m_request.cancel();
    if (s_instance == this) s_instance = nullptr;
}

LyricsFinder *LyricsFinder::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

QVariantList LyricsFinder::results() const
{
    QVariantList results;
    for (const auto &[lyrics, different] : m_results) {
        results.append(QVariantMap {{QStringLiteral("provider"), lyrics.provider},
                                    {QStringLiteral("sync"), timing(lyrics)},
                                    {QStringLiteral("original"), lyrics.originalVersion},
                                    {QStringLiteral("different"), different},
                                    {QStringLiteral("preview"), preview(lyrics)}});
    }
    return results;
}

void LyricsFinder::clear()
{
    m_request.cancel();
    m_song = {};
    m_results.clear();
    m_unreachable.clear();
    m_searching = m_searched = false;
    emit changed();
}

void LyricsFinder::find(const QString &title, const QString &artist)
{
    clear();
    const auto providers = m_settings->externalLyricsEnabled() ? m_settings->activeExternalLyricsProviders()
                                                               : QStringList {};
    if (providers.isEmpty() || !m_player->canAttachLyrics() || title.trimmed().isEmpty()
        || artist.trimmed().isEmpty()) {
        return;
    }
    m_song = m_player->currentSong();
    const int durationMs = m_song.durationMs > 0 ? m_song.durationMs : int(m_player->durationMs());
    QJsonObject query {{QStringLiteral("operation"), QStringLiteral("lyrics_candidates")},
                       {QStringLiteral("title"), title.trimmed()},
                       {QStringLiteral("artist"), artist.trimmed()},
                       {QStringLiteral("durationMs"), durationMs},
                       {QStringLiteral("providers"), QJsonArray::fromStringList(providers)}};
    // an album belongs to the song it was listed with
    if (title.trimmed() == m_song.name.trimmed()) query.insert(QStringLiteral("album"), m_song.albumName);
    if (m_song.isYoutubeMusic()) query.insert(QStringLiteral("videoId"), m_song.spotifyId());
    if (const auto &shown = m_player->shownLyrics()) query.insert(QStringLiteral("known"), known(*shown));
    m_searching = true;
    emit changed();
    detach(run(QString::fromUtf8(QJsonDocument(query).toJson(QJsonDocument::Compact)), durationMs,
               m_request.renew()));
}

QCoro::Task<> LyricsFinder::run(QString query, int durationMs, CancelToken token)
{
    QJsonObject reply;
    try {
        const QString response = co_await m_core->youtubeRequest(query, token);
        throwIfCancelled(token);
        reply = QJsonDocument::fromJson(response.toUtf8()).object();
    } catch (const Cancelled &) {
        co_return;
    } catch (const SpotifyError &) {
        if (isCancelled(token)) co_return;
        m_unreachable = m_settings->activeExternalLyricsProviders();
    }
    m_request.finish(token);
    for (const auto &item : reply.value(QStringLiteral("items")).toArray()) {
        const QJsonObject object = item.toObject();
        auto lyrics = Lyrics::fromLrclib(QJsonDocument(object).toJson(QJsonDocument::Compact), durationMs);
        if (!lyrics || lyrics->lines.isEmpty()) continue;
        lyrics->dropCredits(m_song.name, m_song.artists);
        m_results.append({std::move(*lyrics), object.value(QStringLiteral("different")).toBool()});
    }
    for (const auto &name : reply.value(QStringLiteral("unreachable")).toArray()) {
        m_unreachable.append(name.toString());
    }
    m_searching = false;
    m_searched = true;
    emit changed();
}

bool LyricsFinder::use(int index)
{
    if (index < 0 || index >= m_results.size() || !m_player->hasSong()
        || m_player->currentSong().uri != m_song.uri) {
        return false;
    }
    return m_player->useLyrics(m_results.at(index).lyrics);
}

} // namespace swiftify
