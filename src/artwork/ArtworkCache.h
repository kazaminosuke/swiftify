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

#include <QCache>
#include <QHash>
#include <QImage>
#include <QObject>
#include <QQuickAsyncImageProvider>
#include <QQueue>
#include <QThreadPool>
#include <QUrl>
#include <atomic>
#include <functional>
#include <memory>

class QNetworkAccessManager;
class QNetworkReply;

namespace swiftify {

/// cover art, fetched once and kept (ArtworkDataRepository.swift).
///
/// encoded bytes come through a disk cache under ~/.cache/Swiftify and a small
/// memory cache; requests for the same url share one download. decoded images
/// are cached per size bucket, decoded off the gui thread straight at the size
/// they are shown, never at the full size spotify serves.
class ArtworkCache : public QObject {
    Q_OBJECT

public:
    using ImageCallback = std::function<void(const QImage &)>;

    enum class Remote { Playback, YouTube, Disabled };
    explicit ArtworkCache(QNetworkAccessManager *network, QObject *parent = nullptr,
                          Remote remote = Remote::Playback);
    static bool allowsRemote(const QUrl &url, Remote remote);
    /// Commons pictures for the artist page's About section, while the user
    /// has asked for it
    static void allowWikimedia(bool allowed);
    /// where Commons serves its files and thumbnails from
    static bool isWikimediaHost(const QString &host);
    void cancelRemote();
    ~ArtworkCache() override;

    static ArtworkCache *instance();

    /// `pixels` rounded up to 32, from 32 up to 2048
    static int bucket(int pixels);

    /// Decode at up to `pixels` on the longer side, rounded to the cache bucket.
    void image(const QUrl &url, int pixels, ImageCallback callback,
               std::shared_ptr<const std::atomic_bool> cancelled = {});
    /// drops a url whose bytes changed under it, as a playlist cover's does
    void invalidate(const QUrl &url);

private:
    struct DownloadRequest {
        std::function<void(const QByteArray &)> deliver;
        std::function<bool()> wanted;
    };
    struct ImageRequest {
        ImageCallback deliver;
        std::shared_ptr<const std::atomic_bool> cancelled;
        bool wanted() const { return !cancelled || !cancelled->load(std::memory_order_relaxed); }
    };

    void requestBytes(const QUrl &url, DownloadRequest request);
    bool wantsBytes(const QUrl &url) const;
    bool wantsImage(const QString &key) const;
    void finishImage(const QString &key, const QImage &image);
    void dropAbandonedDecodes();
    void pumpDownloads();
    void finishDownload(const QUrl &url, const QByteArray &data);
    void deliver(const QUrl &url, const QByteArray &data);

    QNetworkAccessManager *m_network;
    const Remote m_remote;
    QThreadPool m_workers;
    QQueue<QUrl> m_waiting;
    QHash<QUrl, QNetworkReply *> m_replies;
    int m_active = 0;
    qint64 m_decodingBytes = 0;
    QCache<QUrl, QByteArray> m_encoded;
    QCache<QString, QImage> m_decoded;
    QHash<QUrl, QList<DownloadRequest>> m_downloads;
    QHash<QString, QList<ImageRequest>> m_decodes;
};

/// image://art/<percent-encoded-url> for QML images
class ArtworkImageProvider : public QQuickAsyncImageProvider {
public:
    QQuickImageResponse *requestImageResponse(const QString &id, const QSize &requestedSize) override;
};

} // namespace swiftify
