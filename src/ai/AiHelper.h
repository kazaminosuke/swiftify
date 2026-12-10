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

#include "core/Async.h"

#include <QByteArray>
#include <QJsonObject>
#include <QObject>
#include <QProcess>
#include <QTimer>

#include <deque>
#include <functional>
#include <memory>
#include <stdexcept>

namespace swiftify {

/// what the helper said went wrong: a word of its own ("no-words"), or
/// "helper" when it would not run
class AiError : public std::runtime_error {
public:
    explicit AiError(const QString &reason) : std::runtime_error(reason.toStdString()), m_reason(reason) {}
    QString reason() const { return m_reason; }

private:
    QString m_reason;
};

class AiJob : public QObject {
    Q_OBJECT

public:
    quint64 id = 0;
    QByteArray request;
    std::function<void(const QJsonObject &)> said;

signals:
    void finished(bool ok, const QJsonObject &result);
};

/// `swiftify-ai`, the program that runs the models (ai/): started for the
/// first job, one job at a time, and stopped once there have been none for a
/// while, so that nothing of it is there while it isn't used. Withdrawing the
/// job it is at stops it at once.
class AiHelper : public QObject {
    Q_OBJECT

public:
    explicit AiHelper(QString program, QObject *parent = nullptr);
    ~AiHelper() override;

    /// where the program is, beside the app or where it was installed; empty
    /// if it wasn't built
    static QString find();
    bool isAvailable() const { return !m_program.isEmpty(); }
    bool isRunning() const { return m_process.state() != QProcess::NotRunning; }

    /// the result of `job`, given `payload` after it; `said` hears how it is
    /// coming along. throws AiError, or Cancelled
    QCoro::Task<QJsonObject> run(QJsonObject job, QByteArray payload, CancelToken token,
                                 std::function<void(const QJsonObject &)> said = {});

private:
    void next();
    void read();
    void ended();
    void finish(bool ok, const QJsonObject &result);
    void withdraw(quint64 id);

    QString m_program;
    QProcess m_process;
    QTimer m_idle;
    QByteArray m_read;
    std::deque<std::shared_ptr<AiJob>> m_waiting;
    std::shared_ptr<AiJob> m_job;
    quint64 m_lastId = 0;
};

} // namespace swiftify
