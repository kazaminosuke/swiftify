// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QCoroTask>
#include <QHash>
#include <QObject>
#include <QProcess>
#include <QQmlEngine>
#include <QTcpServer>
#include <QTemporaryDir>
#include <QTimer>

#include <memory>

class QTcpSocket;

namespace swiftify {

class RustCore;

class YouTubeMusicSession final : public QObject {
    Q_OBJECT
    QML_NAMED_ELEMENT(YouTubeMusic)
    QML_SINGLETON

    Q_PROPERTY(bool connected READ connected NOTIFY changed FINAL)
    Q_PROPERTY(bool canDisconnect READ canDisconnect NOTIFY changed FINAL)
    Q_PROPERTY(bool connecting READ connecting NOTIFY changed FINAL)
    Q_PROPERTY(bool busy READ busy NOTIFY changed FINAL)
    Q_PROPERTY(bool available READ available CONSTANT FINAL)
    Q_PROPERTY(QString error READ error NOTIFY changed FINAL)
    Q_PROPERTY(QString pairingCode READ pairingCode NOTIFY changed FINAL)
    Q_PROPERTY(QString extensionManifestPath READ extensionManifestPath NOTIFY changed FINAL)

public:
    explicit YouTubeMusicSession(RustCore &core, QObject *parent = nullptr);
    ~YouTubeMusicSession() override;
    static YouTubeMusicSession *create(QQmlEngine *, QJSEngine *);

    bool connected() const { return m_connected; }
    bool canDisconnect() const { return m_connected || m_saved; }
    bool connecting() const { return m_connecting; }
    bool busy() const { return m_busy; }
    bool available() const;
    QString error() const { return m_error; }
    QString pairingCode() const;
    QString extensionManifestPath() const;

    void restore();
    Q_INVOKABLE void connectAccount();
    Q_INVOKABLE void cancelConnection();
    Q_INVOKABLE void disconnectAccount();
    Q_INVOKABLE void copyPairingCode() const;
    Q_INVOKABLE void copyExtensionManifestPath() const;

signals:
    void changed();
    void sessionReplaced(bool explicitChange);

private:
    void acceptConnections();
    void readRequest(QTcpSocket *socket);
    void finishPairing(const QString &error = {});
    void stopBrowser();
    void finishOperation(const QString &error = {});
    QCoro::Task<> restoreSession();
    QCoro::Task<> applySession(QByteArray payload, bool save);
    QCoro::Task<> removeSession();

    inline static YouTubeMusicSession *s_instance = nullptr;
    RustCore &m_core;
    QTcpServer m_server;
    QTimer m_deadline;
    std::unique_ptr<QTemporaryDir> m_temporary;
    QProcess m_firefox;
    QHash<QTcpSocket *, QByteArray> m_requests;
    QByteArray m_pairToken;
    QByteArray m_origin;
    QString m_error;
    bool m_connected = false;
    bool m_connecting = false;
    bool m_busy = false;
    bool m_saved = false;
};

} // namespace swiftify
