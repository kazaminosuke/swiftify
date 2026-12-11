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

#include <QCryptographicHash>
#include <QFile>
#include <QList>
#include <QNetworkAccessManager>
#include <QObject>
#include <QPointer>
#include <QQmlEngine>
#include <QString>

class QNetworkReply;

namespace swiftify {

class AiModels;
class Settings;

/// a model the person can have on this computer, fetched from where its makers
/// put it when they ask for it
class AiModel : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Models are listed by AiModels.")

    Q_PROPERTY(QString modelId READ modelId CONSTANT FINAL)
    Q_PROPERTY(QString name READ name CONSTANT FINAL)
    Q_PROPERTY(QString license READ license CONSTANT FINAL)
    /// where its makers describe it
    Q_PROPERTY(QString page READ page CONSTANT FINAL)
    /// in bytes
    Q_PROPERTY(qreal size READ size CONSTANT FINAL)
    Q_PROPERTY(State state READ state NOTIFY changed FINAL)
    Q_PROPERTY(qreal progress READ progress NOTIFY changed FINAL)
    /// why it isn't here, if it was asked for: "network", "space", "damaged"
    Q_PROPERTY(QString error READ error NOTIFY changed FINAL)

public:
    enum State { Absent, Downloading, Checking, Ready };
    Q_ENUM(State)

    struct Source {
        QString id;
        QString name;
        QString license;
        QString repository;
        QString revision;
        QString file;
        qint64 size = 0;
        QByteArray sha256;
        /// files of models it takes the place of, which go when it comes
        QStringList replaced;
    };

    AiModel(Source source, AiModels *models);
    ~AiModel() override;

    QString modelId() const { return m_source.id; }
    QString name() const { return m_source.name; }
    QString license() const { return m_source.license; }
    QString page() const;
    qreal size() const { return qreal(m_source.size); }
    State state() const { return m_state; }
    bool isReady() const { return m_state == Ready; }
    qreal progress() const { return m_progress; }
    QString error() const { return m_error; }
    /// where it is, or will be
    QString path() const;

    Q_INVOKABLE void download();
    /// what has come so far is kept, to go on from
    Q_INVOKABLE void cancel();
    Q_INVOKABLE void remove();

signals:
    void changed();

private:
    void start();
    void receive();
    void received();
    void check();
    void fail(const QString &error);
    void set(State state, qreal progress = 0, const QString &error = {});

    Source m_source;
    AiModels *m_models;
    State m_state = Absent;
    qreal m_progress = 0;
    QString m_error;
    QPointer<QNetworkReply> m_reply;
    QFile m_part;
    quint64 m_generation = 0;
};

/// the models there are to have, and which of them are here
class AiModels : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(QList<swiftify::AiModel *> translation READ translation CONSTANT FINAL)
    Q_PROPERTY(swiftify::AiModel *ear READ ear CONSTANT FINAL)
    /// the one lyrics are translated with; none if there is none here
    Q_PROPERTY(swiftify::AiModel *translator READ translator NOTIFY translatorChanged FINAL)
    /// "auto", "gpu" or "cpu"
    Q_PROPERTY(QString device READ device WRITE setDevice NOTIFY deviceChanged FINAL)

public:
    AiModels(Settings *settings, QString directory, QObject *parent = nullptr);
    ~AiModels() override;
    static AiModels *create(QQmlEngine *, QJSEngine *);

    QList<AiModel *> translation() const { return m_translation; }
    QList<AiModel *> timing() const { return m_timing; }
    /// the one that hears when lyrics are sung
    AiModel *ear() const { return m_timing.value(0); }
    AiModel *translator() const;
    Q_INVOKABLE void choose(swiftify::AiModel *translator);
    QString device() const;
    void setDevice(const QString &device);

    QString directory() const { return m_directory; }
    QNetworkAccessManager *network() { return &m_network; }

signals:
    void translatorChanged();
    void deviceChanged();

private:
    Settings *m_settings;
    QString m_directory;
    QNetworkAccessManager m_network;
    QList<AiModel *> m_translation;
    QList<AiModel *> m_timing;
};

} // namespace swiftify
