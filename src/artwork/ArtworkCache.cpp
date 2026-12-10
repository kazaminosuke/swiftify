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

#include "artwork/ArtworkCache.h"

#include "app/Paths.h"
#include "artwork/PlaylistCovers.h"
#include "artwork/SafeImage.h"
#include "core/BoundedRead.h"
#include "network/BoundedReply.h"

#include <QBuffer>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QLoggingCategory>
#include <QNetworkAccessManager>
#include <QNetworkDiskCache>
#include <QNetworkReply>
#include <QPointer>
#include <QThreadPool>
#include <QUrlQuery>
#include <QtConcurrent>

#include <algorithm>
#include <atomic>
#include <utility>

namespace swiftify {

Q_LOGGING_CATEGORY(lcArtwork, "swiftify.artwork")

namespace {

ArtworkCache *s_instance = nullptr;

constexpr qint64 kDiskCacheBytes = 200LL * 1024 * 1024;
// the disk cache holds every cover fetched; these only spare it a read, or a
// decode, for what was shown a moment ago. what is on screen is on the gpu,
// its decoded pixels let go once there (QSG_TRANSIENT_IMAGES), so decoded
// covers kept here would only be kept twice. what reads a cover's bytes
// again (another size of it, its colours) does so within moments
constexpr int kEncodedCacheBytes = 8 * 1024 * 1024;
constexpr int kDecodedCacheBytes = 16 * 1024 * 1024;
constexpr qsizetype kEntryOverhead = 256;
constexpr int kMaxDownloads = 6;
constexpr int kMaxPending = 256;
constexpr int kMaxWaiters = 32;
constexpr qint64 kMaxRemoteBytes = 8 * 1024 * 1024;
constexpr qint64 kMaxDecodingBytes = 64 * 1024 * 1024;

QImage decode(const QByteArray &data, int pixels)
{
    QBuffer buffer;
    buffer.setData(data);
    QImage image = readSafeImage(buffer, pixels);
    // the format the scene graph uploads without converting
    return std::move(image).convertToFormat(QImage::Format_ARGB32_Premultiplied);
}

} // namespace

ArtworkCache::ArtworkCache(QNetworkAccessManager *network, QObject *parent, Remote remote)
    : QObject(parent)
    , m_network(network)
    , m_remote(remote)
    , m_encoded(kEncodedCacheBytes)
    , m_decoded(kDecodedCacheBytes)
{
    if (!s_instance) {
        s_instance = this;
    }
    m_workers.setMaxThreadCount(2);
    auto *disk = new QNetworkDiskCache(this);
    disk->setCacheDirectory(paths::cacheDirectory() + QStringLiteral("/artwork"));
    disk->setMaximumCacheSize(kDiskCacheBytes);
    m_network->setCache(disk);
}

ArtworkCache::~ArtworkCache()
{
    for (auto *reply : std::as_const(m_replies)) {
        reply->disconnect(this);
        reply->abort();
        reply->deleteLater();
    }
    if (s_instance == this) {
        s_instance = nullptr;
    }
}

ArtworkCache *ArtworkCache::instance()
{
    return s_instance;
}

int ArtworkCache::bucket(int pixels)
{
    // the size ArtworkImage asks for, rounded up to 32 as it rounds it: a
    // cover is decoded at the size it is shown, give or take a few pixels
    return (std::clamp(pixels, 1, 2048) + 31) / 32 * 32;
}

namespace {
std::atomic_bool s_wikimedia {false};
}

void ArtworkCache::allowWikimedia(bool allowed)
{
    s_wikimedia = allowed;
}

bool ArtworkCache::isWikimediaHost(const QString &host)
{
    return host == QLatin1StringView("upload.wikimedia.org") || host == QLatin1StringView("thumb.wikimedia.org");
}

bool ArtworkCache::allowsRemote(const QUrl &url, Remote remote)
{
    if (!url.isValid() || url.scheme() != QLatin1StringView("https") || !url.userInfo().isEmpty()
        || url.port(443) != 443 || url.hasFragment() || url.toEncoded().size() > 4096) return false;
    const QString host = url.host();
    if (s_wikimedia && isWikimediaHost(host)) return true;
    switch (remote) {
    case Remote::YouTube:
        return host == QLatin1StringView("ytimg.com") || host.endsWith(QLatin1StringView(".ytimg.com"))
            || host == QLatin1StringView("ggpht.com") || host.endsWith(QLatin1StringView(".ggpht.com"))
            || host == QLatin1StringView("googleusercontent.com")
            || host.endsWith(QLatin1StringView(".googleusercontent.com"));
    case Remote::Playback:
        return host.endsWith(QLatin1StringView(".scdn.co")) || host.endsWith(QLatin1StringView(".spotifycdn.com"))
            || host.endsWith(QLatin1StringView(".stats.fm"));
    case Remote::Disabled:
        return false;
    }
    return false;
}

void ArtworkCache::requestBytes(const QUrl &url, DownloadRequest request)
{
    const bool local = url.isLocalFile() && url.host().isEmpty() && !url.hasQuery() && !url.hasFragment()
        && QDir::isAbsolutePath(url.toLocalFile());
    if (!local && !allowsRemote(url, m_remote)) {
        request.deliver({});
        return;
    }
    if (const QByteArray *cached = m_encoded.object(url)) {
        const QByteArray data = *cached;
        request.deliver(data);
        return;
    }
    if (auto pending = m_downloads.find(url); pending != m_downloads.end()) {
        if (m_waiting.removeOne(url)) {
            m_waiting.enqueue(url);
        }
        if (pending->size() >= kMaxWaiters) request.deliver({});
        else pending->append(std::move(request));
        return;
    }
    if (m_downloads.size() >= kMaxPending) {
        // A download no one waits for any more goes first, then the oldest.
        const auto abandoned = std::ranges::find_if(m_waiting, [this](const QUrl &waiting) {
            return !wantsBytes(waiting);
        });
        if (abandoned != m_waiting.end()) {
            const QUrl evicted = *abandoned;
            m_waiting.erase(abandoned);
            deliver(evicted, {});
        } else if (!m_waiting.isEmpty()) {
            const QUrl evicted = m_waiting.dequeue();
            deliver(evicted, {});
        } else {
            request.deliver({});
            return;
        }
    }
    m_downloads.insert(url, {std::move(request)});
    m_waiting.enqueue(url);
    pumpDownloads();
}

void ArtworkCache::pumpDownloads()
{
    while (m_active < kMaxDownloads && !m_waiting.isEmpty()) {
        const QUrl url = m_waiting.takeLast();
        if (!wantsBytes(url)) {
            deliver(url, {});
            continue;
        }
        ++m_active;
        if (url.isLocalFile()) {
            QtConcurrent::run(&m_workers, [path = url.toLocalFile()] {
                const QFileInfo info(path);
                if (!info.isFile() || info.isSymLink() || info.size() > maxImageFileBytes) return QByteArray();
                QFile file(path);
                if (!file.open(QIODevice::ReadOnly)) return QByteArray();
                return readBounded(file, maxImageFileBytes).value_or(QByteArray());
            }).then(this, [this, url](const QByteArray &data) { finishDownload(url, data); });
            continue;
        }

        QNetworkRequest request(url);
        privateRequest(request);
        request.setAttribute(QNetworkRequest::CacheLoadControlAttribute, QNetworkRequest::PreferCache);
        request.setAttribute(QNetworkRequest::CacheSaveControlAttribute, true);
        request.setTransferTimeout(15'000);
        auto *reply = boundReply(m_network->get(request), kMaxRemoteBytes, 20'000);
        m_replies.insert(url, reply);
        connect(reply, &QNetworkReply::finished, this, [this, url, reply] {
            m_replies.remove(url);
            reply->deleteLater();
            const int status = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
            const bool usable = status >= 200 && status < 300 && reply->error() == QNetworkReply::NoError
                && replyLimit(*reply, kMaxRemoteBytes) == ReplyLimit::None;
            finishDownload(url, usable ? readBounded(*reply, kMaxRemoteBytes).value_or(QByteArray()) : QByteArray());
        });
    }
}

void ArtworkCache::cancelRemote()
{
    QQueue<QUrl> local;
    QList<QUrl> cancelled;
    while (!m_waiting.isEmpty()) {
        const auto url = m_waiting.dequeue();
        if (url.isLocalFile()) local.enqueue(url);
        else cancelled.append(url);
    }
    m_waiting = std::move(local);
    for (const auto &url : cancelled) deliver(url, {});
    for (auto *reply : m_replies.values()) reply->abort();
}

void ArtworkCache::finishDownload(const QUrl &url, const QByteArray &data)
{
    --m_active;
    // Kept even when every requester has gone: the read is done, and a row
    // scrolled away and back would otherwise read the same bytes again.
    const qsizetype cost = std::max(data.size(), data.capacity()) + kEntryOverhead + url.toEncoded().size();
    if (!data.isEmpty() && cost <= kEncodedCacheBytes) {
        m_encoded.insert(url, new QByteArray(data), cost);
    }
    deliver(url, data);
    pumpDownloads();
}

bool ArtworkCache::wantsBytes(const QUrl &url) const
{
    const auto pending = m_downloads.constFind(url);
    return pending != m_downloads.cend() && std::ranges::any_of(*pending, [](const DownloadRequest &request) {
        return request.wanted();
    });
}

void ArtworkCache::deliver(const QUrl &url, const QByteArray &data)
{
    const auto requests = m_downloads.take(url);
    for (const DownloadRequest &request : requests) {
        request.deliver(request.wanted() ? data : QByteArray());
    }
}

bool ArtworkCache::wantsImage(const QString &key) const
{
    const auto pending = m_decodes.constFind(key);
    return pending != m_decodes.cend() && std::ranges::any_of(*pending, &ImageRequest::wanted);
}

void ArtworkCache::finishImage(const QString &key, const QImage &image)
{
    // As with the bytes: work already done is kept within the budget, so a
    // cancelled row that comes back on screen does not decode again.
    const qsizetype cost = image.sizeInBytes() + kEntryOverhead + key.size() * sizeof(QChar);
    if (!image.isNull() && cost <= kDecodedCacheBytes) {
        m_decoded.insert(key, new QImage(image), cost);
    }
    const auto requests = m_decodes.take(key);
    for (const ImageRequest &request : requests) {
        request.deliver(request.wanted() ? image : QImage());
    }
}

void ArtworkCache::dropAbandonedDecodes()
{
    QList<QString> abandoned;
    for (auto it = m_decodes.cbegin(); it != m_decodes.cend(); ++it) {
        if (std::ranges::none_of(*it, &ImageRequest::wanted)) abandoned.append(it.key());
    }
    // Their bytes may still arrive; finishImage then finds no one to tell.
    for (const QString &key : std::as_const(abandoned)) {
        const auto requests = m_decodes.take(key);
        for (const ImageRequest &request : requests) request.deliver({});
    }
}

void ArtworkCache::image(const QUrl &url, int pixels, ImageCallback callback,
                         std::shared_ptr<const std::atomic_bool> cancelled)
{
    ImageRequest request {std::move(callback), std::move(cancelled)};
    if (!request.wanted()) {
        request.deliver({});
        return;
    }
    const int size = bucket(pixels);
    const QString key = QString::number(size) + u':' + url.toString();
    if (const QImage *cached = m_decoded.object(key)) {
        const QImage image = *cached;
        request.deliver(image);
        return;
    }
    auto pending = m_decodes.find(key);
    if (pending != m_decodes.end()) {
        if (pending->size() >= kMaxWaiters) request.deliver({});
        else pending->append(std::move(request));
        return;
    }
    if (m_decodes.size() >= kMaxPending) {
        // Rows scrolled past leave cancelled requests behind until their bytes
        // come. Without making room, the rows now on screen would be refused.
        dropAbandonedDecodes();
    }
    if (m_decodes.size() >= kMaxPending) {
        request.deliver({});
        return;
    }
    m_decodes.insert(key, {std::move(request)});

    if (url.scheme() == QStringLiteral("swiftify-cover")) {
        const QString identity = QUrlQuery(url).queryItemValue(QStringLiteral("key"), QUrl::FullyDecoded);
        const bool dark = url.path() == QStringLiteral("/dark");
        QtConcurrent::run(&m_workers, covers::fallback, identity, dark, size)
            .then(this, [this, key](const QImage &image) { finishImage(key, image); });
        return;
    }

    requestBytes(url, {[this, key, size](const QByteArray &data) {
        const auto bytes = std::max(data.size(), data.capacity());
        if (data.isEmpty() || !wantsImage(key) || m_decodingBytes + bytes > kMaxDecodingBytes) {
            finishImage(key, {});
            return;
        }
        m_decodingBytes += bytes;
        QtConcurrent::run(&m_workers, decode, data, size)
            .then(this, [this, key, bytes](const QImage &image) {
                m_decodingBytes -= bytes;
                finishImage(key, image);
            });
    }, [this, key] { return wantsImage(key); }});
}

void ArtworkCache::invalidate(const QUrl &url)
{
    m_encoded.remove(url);
    const QString suffix = u':' + url.toString();
    for (const QString &key : m_decoded.keys()) {
        if (key.endsWith(suffix)) {
            m_decoded.remove(key);
        }
    }
    if (QAbstractNetworkCache *disk = m_network->cache()) {
        disk->remove(url);
    }
}

namespace {

class ArtworkResponse : public QQuickImageResponse {
public:
    ArtworkResponse(const QUrl &url, int pixels)
    {
        // the provider may be asked from the image loader's thread; the cache
        // and its network live on the gui thread.
        const QPointer<ArtworkResponse> self(this);
        auto *cache = ArtworkCache::instance();
        if (cache) {
            QMetaObject::invokeMethod(cache, [self, cache, url, pixels, cancelled = m_cancelled] {
                if (!self) return;
                cache->image(url, pixels, [self](const QImage &image) {
                    if (self) {
                        self->m_image = image;
                        emit self->finished();
                    }
                }, cancelled);
            }, Qt::QueuedConnection);
        } else {
            QMetaObject::invokeMethod(this, &ArtworkResponse::finished, Qt::QueuedConnection);
        }
    }

    void cancel() override { m_cancelled->store(true, std::memory_order_relaxed); }

    QQuickTextureFactory *textureFactory() const override
    {
        return QQuickTextureFactory::textureFactoryForImage(m_image);
    }

    QString errorString() const override
    {
        return m_image.isNull() ? QStringLiteral("The artwork could not be loaded.") : QString();
    }

private:
    const std::shared_ptr<std::atomic_bool> m_cancelled = std::make_shared<std::atomic_bool>(false);
    QImage m_image;
};

} // namespace

QQuickImageResponse *ArtworkImageProvider::requestImageResponse(const QString &id, const QSize &requestedSize)
{
    // id: <url, percent-encoded>. requestedSize carries the device pixels wanted.
    const QUrl url(QUrl::fromPercentEncoding(id.toUtf8()));
    const int pixels = std::max({requestedSize.width(), requestedSize.height(), 48});
    return new ArtworkResponse(url, pixels);
}

} // namespace swiftify
