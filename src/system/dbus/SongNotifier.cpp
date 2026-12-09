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

#include "system/dbus/SongNotifier.h"

#include "app/Settings.h"
#include "artwork/ArtworkCache.h"
#include "playback/PlaybackController.h"

#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QGuiApplication>
#include <QPointer>
#include <QTimer>

#include <memory>

namespace swiftify {

namespace {
const QString kService = QStringLiteral("org.freedesktop.Notifications");
const QString kPath = QStringLiteral("/org/freedesktop/Notifications");
constexpr int kCoverPixels = 128;
/// how long a cover may take before the notification goes without it
constexpr int kCoverWaitMs = 600;
constexpr int kExpireMs = 5000;
} // namespace

SongNotifier::SongNotifier(PlaybackController *player, Settings *settings, ArtworkCache *artwork, QObject *parent)
    : QObject(parent)
    , m_player(player)
    , m_settings(settings)
    , m_artwork(artwork)
{
    connect(m_player, &PlaybackController::playingChanged, this, &SongNotifier::considerSong);
    connect(m_player, &PlaybackController::currentSongChanged, this, &SongNotifier::considerSong);
    // a server without body markup shows an escaped "&amp;" as it is
    const QDBusMessage capabilities =
        QDBusMessage::createMethodCall(kService, kPath, kService, QStringLiteral("GetCapabilities"));
    auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(capabilities), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *finished) {
        const QDBusPendingReply<QStringList> reply = *finished;
        if (reply.isValid()) m_bodyMarkup = reply.value().contains(QStringLiteral("body-markup"));
        finished->deleteLater();
    });
}

QString SongNotifier::summaryFor(const Song &song)
{
    return song.name.trimmed().isEmpty() ? QGuiApplication::applicationDisplayName() : song.name.trimmed();
}

QString SongNotifier::bodyFor(const Song &song, bool markup)
{
    QStringList parts;
    if (!song.artists.trimmed().isEmpty()) parts << song.artists.trimmed();
    if (!song.albumName.trimmed().isEmpty() && song.albumName.trimmed() != song.name.trimmed()) {
        parts << song.albumName.trimmed();
    }
    const QString body = parts.join(QStringLiteral(" — "));
    return markup ? body.toHtmlEscaped() : body;
}

QVariantMap SongNotifier::hintsFor(const QImage &cover)
{
    QVariantMap hints {
        {QStringLiteral("desktop-entry"), QGuiApplication::desktopFileName()},
        {QStringLiteral("transient"), true},
        {QStringLiteral("urgency"), QVariant::fromValue(uchar(0))},
        {QStringLiteral("category"), QStringLiteral("x-swiftify.song")},
    };
    if (!cover.isNull()) {
        const QImage rgba = cover.convertToFormat(QImage::Format_RGBA8888);
        QDBusArgument data;
        data.beginStructure();
        data << rgba.width() << rgba.height() << int(rgba.bytesPerLine()) << true << 8 << 4
             << QByteArray(reinterpret_cast<const char *>(rgba.constBits()), qsizetype(rgba.sizeInBytes()));
        data.endStructure();
        hints.insert(QStringLiteral("image-data"), QVariant::fromValue(data));
    }
    return hints;
}

void SongNotifier::considerSong()
{
    if (!m_player->isPlaying() || !m_player->hasSong()) {
        return;
    }
    const Song song = m_player->currentSong();
    if (song.instanceId == m_announced) {
        return;
    }
    m_announced = song.instanceId;
    // the window in front already shows what plays
    if (!m_settings->songNotifications() || QGuiApplication::applicationState() == Qt::ApplicationActive) {
        return;
    }
    const quint64 instance = song.instanceId;
    const QUrl coverUrl = m_player->currentArtworkUrl().isValid() ? m_player->currentArtworkUrl() : song.artworkUrl;
    if (!m_artwork || !coverUrl.isValid()) {
        send(song, instance, {});
        return;
    }
    // whichever comes first, the cover or the wait, sends it once
    auto sent = std::make_shared<bool>(false);
    QPointer<SongNotifier> self(this);
    m_artwork->image(coverUrl, kCoverPixels, [self, song, instance, sent](const QImage &cover) {
        if (!self || std::exchange(*sent, true)) return;
        self->send(song, instance, cover);
    });
    QTimer::singleShot(kCoverWaitMs, this, [this, song, instance, sent] {
        if (std::exchange(*sent, true)) return;
        send(song, instance, {});
    });
}

void SongNotifier::send(const Song &song, quint64 instance, const QImage &cover)
{
    // a song skipped past while its cover loaded is not announced late
    if (instance != m_announced || !m_player->hasSong() || m_player->currentSong().instanceId != instance) {
        return;
    }
    QDBusMessage call = QDBusMessage::createMethodCall(kService, kPath, kService, QStringLiteral("Notify"));
    call << QGuiApplication::applicationDisplayName() << m_notificationId << QGuiApplication::desktopFileName()
         << summaryFor(song) << bodyFor(song, m_bodyMarkup) << QStringList() << hintsFor(cover) << kExpireMs;
    auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(call), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *finished) {
        const QDBusPendingReply<quint32> reply = *finished;
        if (reply.isValid()) m_notificationId = reply.value();
        finished->deleteLater();
    });
}

} // namespace swiftify
