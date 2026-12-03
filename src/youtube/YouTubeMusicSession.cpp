// SPDX-License-Identifier: GPL-3.0-or-later

#ifdef SWIFTIFY_YOUTUBE_HAS_SECRET_STORE
#include <libsecret/secret.h>
#endif

#include "youtube/YouTubeMusicSession.h"

#include "core/Async.h"
#include "core/RustCore.h"

#include <QCoroSignal>
#include <QClipboard>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QFutureWatcher>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QPointer>
#include <QRandomGenerator>
#include <QStandardPaths>
#include <QTcpSocket>
#include <QUuid>
#include <QtConcurrentRun>

#ifdef Q_OS_LINUX
#include <linux/magic.h>
#include <sys/vfs.h>
#include <unistd.h>
#endif

#include <algorithm>
#include <chrono>
#include <cstring>
#include <utility>

using namespace std::chrono_literals;

namespace swiftify {
namespace {

constexpr auto extensionId = "youtube-connect@swiftify.local";
constexpr qsizetype maxHeader = 8 * 1024;
constexpr qsizetype maxPayload = 32 * 1024;
constexpr qsizetype maxRequest = maxHeader + maxPayload;
constexpr qsizetype maxConnections = 4;

enum class VaultOperation { Read, Write, Remove };

struct VaultResult {
    bool ok = false;
    QByteArray data;
};

QCoro::Task<VaultResult> vault(VaultOperation operation, QByteArray payload = {})
{
#ifdef SWIFTIFY_YOUTUBE_HAS_SECRET_STORE
    static constexpr SecretSchema schema {
        "org.swiftify.YouTubeMusic", SECRET_SCHEMA_NONE,
        {{"application", SECRET_SCHEMA_ATTRIBUTE_STRING}, {"scope", SECRET_SCHEMA_ATTRIBUTE_STRING}},
        0, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr,
    };
    const auto cancellation = std::shared_ptr<GCancellable>(g_cancellable_new(), g_object_unref);
    QTimer deadline;
    deadline.setSingleShot(true);
    QObject::connect(&deadline, &QTimer::timeout, [&] { g_cancellable_cancel(cancellation.get()); });
    deadline.start(12s);
    QFutureWatcher<VaultResult> watch;
    watch.setFuture(QtConcurrent::run([operation, payload = std::move(payload), cancellation]() mutable {
        constexpr auto application = "application";
        constexpr auto swiftify = "swiftify";
        constexpr auto scope = "scope";
        constexpr auto session = "youtube-music";
        GError *error = nullptr;
        VaultResult result;
        switch (operation) {
        case VaultOperation::Read: {
            char *stored = secret_password_lookup_sync(&schema, cancellation.get(), &error,
                application, swiftify, scope, session, nullptr);
            if (stored) {
                const auto length = std::strlen(stored);
                if (length > size_t(maxPayload)) {
                    // Keep an invalid marker so the UI still permits removing the entry.
                    result.data = "{}";
                } else {
                    result.data = QByteArray(stored, qsizetype(length));
                }
                secret_password_free(stored);
            }
            result.ok = !error;
            break;
        }
        case VaultOperation::Write:
            result.ok = secret_password_store_sync(&schema, SECRET_COLLECTION_DEFAULT,
                "Swiftify YouTube Music session", payload.constData(), cancellation.get(), &error,
                application, swiftify, scope, session, nullptr);
            payload.fill('\0');
            break;
        case VaultOperation::Remove:
            secret_password_clear_sync(&schema, cancellation.get(), &error,
                application, swiftify, scope, session, nullptr);
            result.ok = !error;
            break;
        }
        g_clear_error(&error);
        return result;
    }));
    co_await qCoro(&watch, &QFutureWatcher<VaultResult>::finished);
    co_return watch.result();
#else
    Q_UNUSED(operation);
    payload.fill('\0');
    co_return VaultResult{};
#endif
}

QString privateRuntime()
{
#ifdef Q_OS_LINUX
    const QString path = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
    const QFileInfo info(path);
    struct statfs fs {};
    if (!path.isEmpty() && info.isDir() && !info.isSymLink() && info.ownerId() == getuid()
        && !(info.permissions() & (QFileDevice::ReadGroup | QFileDevice::WriteGroup | QFileDevice::ExeGroup
                                 | QFileDevice::ReadOther | QFileDevice::WriteOther | QFileDevice::ExeOther))
        && statfs(QFile::encodeName(path).constData(), &fs) == 0 && fs.f_type == TMPFS_MAGIC) {
        return path;
    }
#endif
    return {};
}

bool writeFile(const QString &path, const QByteArray &data)
{
    QFile file(path);
    return file.open(QIODevice::WriteOnly | QIODevice::NewOnly) && file.write(data) == data.size()
        && file.flush();
}

bool prepareBrowser(const QString &root, const QString &uuid)
{
    const QDir dir(root);
    if (!dir.mkdir(QStringLiteral("profile")) || !dir.mkpath(QStringLiteral("addon/_locales/en"))
        || !dir.mkpath(QStringLiteral("addon/_locales/ja"))) {
        return false;
    }
    const QByteArray preferences = QByteArrayLiteral("user_pref(\"extensions.webextensions.uuids\", \"{\\\"")
        + extensionId + QByteArrayLiteral("\\\":\\\"") + uuid.toLatin1()
        + QByteArrayLiteral("\\\"}\");\n");
    if (!writeFile(dir.filePath(QStringLiteral("profile/user.js")), preferences)) {
        return false;
    }
    for (const QString &name : {QStringLiteral("manifest.json"), QStringLiteral("popup.html"), QStringLiteral("popup.js"),
             QStringLiteral("_locales/en/messages.json"), QStringLiteral("_locales/ja/messages.json")}) {
        QFile source(QStringLiteral(":/swiftify/youtube-connect/") + name);
        if (!source.open(QIODevice::ReadOnly)
            || !writeFile(dir.filePath(QStringLiteral("addon/") + name), source.readAll())) {
            return false;
        }
    }
    return true;
}

QByteArray makeToken()
{
    auto *random = QRandomGenerator::system();
    quint32 words[8];
    random->fillRange(words);
    return QByteArray(reinterpret_cast<const char *>(words), sizeof(words)).toHex();
}

bool matchesToken(QByteArrayView a, QByteArrayView b)
{
    if (a.size() != b.size()) {
        return false;
    }
    unsigned char diff = 0;
    for (qsizetype i = 0; i < a.size(); ++i) {
        diff |= static_cast<unsigned char>(a[i] ^ b[i]);
    }
    return diff == 0;
}

enum class Request { Incomplete, Invalid, Preflight, Session };

Request parseRequest(const QByteArray &wire, QByteArrayView host, QByteArrayView origin, QByteArrayView token,
                     QByteArray &session)
{
    if (origin.isEmpty() || token.size() != 64) {
        return Request::Invalid;
    }
    const auto separator = wire.indexOf("\r\n\r\n");
    if (separator < 0) {
        return wire.size() >= maxHeader ? Request::Invalid : Request::Incomplete;
    }
    if (separator + 4 > maxHeader || wire.size() > maxRequest) {
        return Request::Invalid;
    }
    const auto lines = wire.first(separator).split('\n');
    if (!lines.front().endsWith('\r')) {
        return Request::Invalid;
    }
    const auto first = lines.front().chopped(1);
    const bool preflight = first == "OPTIONS /handoff HTTP/1.1";
    if (!preflight && first != "POST /handoff HTTP/1.1") {
        return Request::Invalid;
    }
    QHash<QByteArray, QByteArray> headers;
    for (qsizetype i = 1; i < lines.size(); ++i) {
        const auto &line = lines.at(i);
        const auto colon = line.indexOf(':');
        if (colon <= 0 || (i + 1 < lines.size() && !line.endsWith('\r'))) {
            return Request::Invalid;
        }
        const auto name = line.first(colon).toLower();
        const auto value = line.sliced(colon + 1).trimmed();
        if (headers.contains(name) || !std::ranges::all_of(name, [](char ch) {
                return (ch >= 'a' && ch <= 'z') || (ch >= '0' && ch <= '9') || ch == '-';
            }) || !std::ranges::all_of(value, [](unsigned char ch) { return ch >= 32 && ch < 127; })) {
            return Request::Invalid;
        }
        headers.insert(name, value);
    }
    if (headers.value("host") != host || headers.value("origin") != origin || headers.contains("transfer-encoding")) {
        return Request::Invalid;
    }
    const auto bodySize = wire.size() - separator - 4;
    const auto contentLength = headers.value("content-length");
    if (preflight) {
        return (bodySize == 0 && (contentLength.isEmpty() || contentLength == "0")
            && headers.value("access-control-request-method") == "POST") ? Request::Preflight : Request::Invalid;
    }
    bool validLength = false;
    const auto length = contentLength.toInt(&validLength);
    if (!validLength || QByteArray::number(length) != contentLength || length <= 0 || length > maxPayload
        || headers.value("content-type") != "application/json"
        || !matchesToken(headers.value("x-swiftify-pair"), token) || bodySize > length) {
        return Request::Invalid;
    }
    if (bodySize < length) {
        return Request::Incomplete;
    }
    session = wire.sliced(separator + 4);
    return Request::Session;
}

bool isSession(const QByteArray &payload)
{
    if (payload.size() > maxPayload || payload.contains('\0')) {
        return false;
    }
    const auto object = QJsonDocument::fromJson(payload).object();
    const auto cookies = object.value(QStringLiteral("cookies")).toObject();
    const auto userAgent = object.value(QStringLiteral("userAgent")).toString();
    return object.size() == 2 && cookies.size() <= 21 && userAgent.contains(QStringLiteral("Firefox/"))
        && (!cookies.value(QStringLiteral("SAPISID")).toString().isEmpty()
            || !cookies.value(QStringLiteral("__Secure-3PAPISID")).toString().isEmpty());
}

void writeResponse(QTcpSocket *socket, QByteArray status, const QByteArray &origin = {})
{
    QByteArray wire = "HTTP/1.1 " + status + "\r\nConnection: close\r\nContent-Length: 0\r\n";
    if (!origin.isEmpty()) {
        wire += "Access-Control-Allow-Origin: " + origin
            + "\r\nAccess-Control-Allow-Methods: POST\r\nAccess-Control-Allow-Headers: Content-Type, X-Swiftify-Pair\r\n";
    }
    socket->write(wire + "\r\n");
    socket->disconnectFromHost();
}

} // namespace

YouTubeMusicSession::YouTubeMusicSession(RustCore &core, QObject *parent)
    : QObject(parent), m_core(core)
{
    Q_ASSERT(!s_instance);
    s_instance = this;
    m_server.setMaxPendingConnections(int(maxConnections));
    m_deadline.setSingleShot(true);
    connect(&m_server, &QTcpServer::newConnection, this, &YouTubeMusicSession::acceptConnections);
    connect(&m_deadline, &QTimer::timeout, this, [this] {
        finishPairing(tr("The YouTube Music connection expired."));
    });
    connect(&m_firefox, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart && m_server.isListening()) {
            finishPairing(tr("Could not start Firefox for YouTube Music."));
        }
    });
    connect(&m_firefox, &QProcess::finished, this, [this] {
        if (m_server.isListening()) {
            finishPairing(tr("Firefox closed before YouTube Music was connected."));
        } else {
            m_temporary.reset();
        }
    });
}

YouTubeMusicSession::~YouTubeMusicSession()
{
    disconnect(&m_firefox, nullptr, this, nullptr);
    m_server.close();
    for (auto *socket : m_requests.keys()) {
        m_requests[socket].fill('\0');
        socket->disconnect(this);
        socket->abort();
    }
    m_pairToken.fill('\0');
    if (m_firefox.state() != QProcess::NotRunning) {
        m_firefox.kill();
        m_firefox.waitForFinished(1500);
    }
    s_instance = nullptr;
}

YouTubeMusicSession *YouTubeMusicSession::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

bool YouTubeMusicSession::available() const
{
#ifdef SWIFTIFY_YOUTUBE_HAS_SECRET_STORE
    return true;
#else
    return false;
#endif
}

QString YouTubeMusicSession::pairingCode() const
{
    if (!m_server.isListening()) {
        return {};
    }
    return QStringLiteral("127.0.0.1:%1/%2").arg(m_server.serverPort()).arg(QString::fromLatin1(m_pairToken));
}

QString YouTubeMusicSession::extensionManifestPath() const
{
    return m_server.isListening() && m_temporary
        ? m_temporary->filePath(QStringLiteral("addon/manifest.json")) : QString{};
}

void YouTubeMusicSession::copyPairingCode() const
{
    if (const auto code = pairingCode(); !code.isEmpty()) {
        QGuiApplication::clipboard()->setText(code);
    }
}

void YouTubeMusicSession::copyExtensionManifestPath() const
{
    if (const auto path = extensionManifestPath(); !path.isEmpty()) {
        QGuiApplication::clipboard()->setText(path);
    }
}

void YouTubeMusicSession::connectAccount()
{
    if (m_busy || m_firefox.state() != QProcess::NotRunning) {
        return;
    }
    if (!available()) {
        finishOperation(tr("A secure credential store is unavailable for YouTube Music."));
        return;
    }
    const auto firefox = QStandardPaths::findExecutable(QStringLiteral("firefox"));
    const auto runtime = privateRuntime();
    if (firefox.isEmpty() || runtime.isEmpty()) {
        finishOperation(tr("Connecting YouTube Music requires Firefox and a private, memory-backed runtime directory."));
        return;
    }
    auto temporary = std::make_unique<QTemporaryDir>(QDir(runtime).filePath(QStringLiteral("swiftify-youtube-XXXXXX")));
    const auto uuid = QUuid::createUuid().toString(QUuid::WithoutBraces);
    if (!temporary->isValid() || !prepareBrowser(temporary->path(), uuid)
        || !m_server.listen(QHostAddress::LocalHost, 0)) {
        finishOperation(tr("Could not prepare the secure YouTube Music connection."));
        return;
    }
    m_temporary = std::move(temporary);
    m_pairToken = makeToken();
    m_origin = "moz-extension://" + uuid.toLatin1();
    m_busy = true;
    m_connecting = true;
    m_error.clear();
    m_deadline.start(10min);

    auto environment = QProcessEnvironment::systemEnvironment();
    environment.insert(QStringLiteral("MOZ_CRASHREPORTER_DISABLE"), QStringLiteral("1"));
    environment.insert(QStringLiteral("XDG_CACHE_HOME"), m_temporary->filePath(QStringLiteral("cache")));
    environment.insert(QStringLiteral("XDG_STATE_HOME"), m_temporary->filePath(QStringLiteral("state")));
    m_firefox.setProcessEnvironment(environment);
    m_firefox.setStandardOutputFile(QProcess::nullDevice());
    m_firefox.setStandardErrorFile(QProcess::nullDevice());
    m_firefox.start(firefox, {QStringLiteral("--no-remote"), QStringLiteral("--profile"),
        m_temporary->filePath(QStringLiteral("profile")), QStringLiteral("about:debugging#/runtime/this-firefox"),
        QStringLiteral("https://music.youtube.com/")});
    emit changed();
}

void YouTubeMusicSession::cancelConnection()
{
    if (m_server.isListening()) {
        finishPairing();
    }
}

void YouTubeMusicSession::acceptConnections()
{
    while (auto *socket = m_server.nextPendingConnection()) {
        if (!m_server.isListening() || socket->peerAddress() != QHostAddress::LocalHost
            || m_requests.size() >= maxConnections) {
            socket->abort();
            socket->deleteLater();
            continue;
        }
        socket->setReadBufferSize(maxRequest + 1);
        m_requests.insert(socket, {});
        connect(socket, &QTcpSocket::readyRead, this, [this, socket] { readRequest(socket); });
        connect(socket, &QTcpSocket::disconnected, this, [this, socket] {
            auto bytes = m_requests.take(socket);
            bytes.fill('\0');
            socket->deleteLater();
        });
        QTimer::singleShot(4s, socket, [socket] { socket->abort(); });
        if (socket->bytesAvailable()) {
            readRequest(socket);
        }
    }
}

void YouTubeMusicSession::readRequest(QTcpSocket *socket)
{
    auto request = m_requests.find(socket);
    if (!m_server.isListening() || socket->state() != QAbstractSocket::ConnectedState
        || request == m_requests.end()) {
        return;
    }
    // read what arrived, not the room left: read(n) would size a buffer for n
    request.value().append(socket->read(std::min(socket->bytesAvailable(), maxRequest + 1 - request.value().size())));
    const auto host = "127.0.0.1:" + QByteArray::number(m_server.serverPort());
    QByteArray payload;
    switch (parseRequest(request.value(), host, m_origin, m_pairToken, payload)) {
    case Request::Incomplete:
        return;
    case Request::Invalid:
        request.value().fill('\0');
        writeResponse(socket, "403 Forbidden");
        return;
    case Request::Preflight:
        writeResponse(socket, "204 No Content", m_origin);
        return;
    case Request::Session:
        break;
    }
    if (!isSession(payload)) {
        payload.fill('\0');
        request.value().fill('\0');
        writeResponse(socket, "400 Bad Request", m_origin);
        return;
    }
    // Consume the token before notifying the browser or starting any asynchronous work.
    const auto origin = m_origin;
    m_server.close();
    m_deadline.stop();
    m_pairToken.fill('\0');
    m_pairToken.clear();
    m_origin.clear();
    for (auto *peer : m_requests.keys()) {
        if (peer != socket) {
            peer->abort();
        }
    }
    auto bytes = m_requests.take(socket);
    bytes.fill('\0');
    writeResponse(socket, "202 Accepted", origin);
    emit changed();
    detach(applySession(std::move(payload), true));
}

void YouTubeMusicSession::finishPairing(const QString &error)
{
    m_server.close();
    m_deadline.stop();
    m_pairToken.fill('\0');
    m_pairToken.clear();
    m_origin.clear();
    for (auto *socket : m_requests.keys()) {
        socket->abort();
    }
    stopBrowser();
    finishOperation(error);
}

void YouTubeMusicSession::stopBrowser()
{
    if (m_firefox.state() == QProcess::NotRunning) {
        m_temporary.reset();
        return;
    }
    m_firefox.terminate();
    QTimer::singleShot(2s, this, [this] {
        // A new pairing cannot start until the old browser has exited.
        if (!m_server.isListening() && m_firefox.state() != QProcess::NotRunning) {
            m_firefox.kill();
        }
    });
}

void YouTubeMusicSession::finishOperation(const QString &error)
{
    m_busy = false;
    m_connecting = false;
    m_error = error;
    emit changed();
}

void YouTubeMusicSession::restore()
{
    if (available() && !m_busy && !m_connected) {
        m_busy = true;
        emit changed();
        detach(restoreSession());
    }
}

QCoro::Task<> YouTubeMusicSession::restoreSession()
{
    const QPointer<YouTubeMusicSession> self(this);
    auto result = co_await vault(VaultOperation::Read);
    if (!self) {
        result.data.fill('\0');
        co_return;
    }
    if (!result.ok) {
        finishOperation(tr("Could not read the saved YouTube Music session."));
    } else if (result.data.isEmpty()) {
        finishOperation();
    } else {
        m_saved = true;
        if (!isSession(result.data)) {
            result.data.fill('\0');
            finishOperation(tr("The saved YouTube Music session is invalid."));
            co_return;
        }
        co_await applySession(std::move(result.data), false);
    }
}

QCoro::Task<> YouTubeMusicSession::applySession(QByteArray payload, bool save)
{
    const QPointer<YouTubeMusicSession> self(this);
    try {
        co_await m_core.setYoutubeSession(payload);
    } catch (...) {
        payload.fill('\0');
        if (self) {
            if (save) {
                stopBrowser();
            }
            finishOperation(tr("YouTube Music could not verify this session."));
        }
        co_return;
    }
    if (!self) {
        payload.fill('\0');
        co_return;
    }
    m_connected = true;
    emit sessionReplaced(save);
    if (save) {
        stopBrowser();
        const auto result = co_await vault(VaultOperation::Write, std::move(payload));
        if (!self) {
            co_return;
        }
        if (!result.ok) {
            finishOperation(tr("YouTube Music is connected for this run. The credential store could not save the session."));
            co_return;
        }
        m_saved = true;
    } else {
        payload.fill('\0');
    }
    finishOperation();
}

void YouTubeMusicSession::disconnectAccount()
{
    if (!m_busy && canDisconnect()) {
        m_busy = true;
        m_error.clear();
        emit changed();
        detach(removeSession());
    }
}

QCoro::Task<> YouTubeMusicSession::removeSession()
{
    const QPointer<YouTubeMusicSession> self(this);
    const auto result = co_await vault(VaultOperation::Remove);
    if (!self) {
        co_return;
    }
    if (!result.ok && m_saved) {
        finishOperation(tr("Could not remove the saved YouTube Music session."));
        co_return;
    }
    m_saved = false;
    try {
        co_await m_core.setYoutubeSession({});
    } catch (...) {
        if (self) {
            finishOperation(tr("Could not disconnect YouTube Music."));
        }
        co_return;
    }
    if (self) {
        m_connected = false;
        emit sessionReplaced(true);
        finishOperation();
    }
}

} // namespace swiftify
