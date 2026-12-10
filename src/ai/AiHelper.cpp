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

#include "ai/AiHelper.h"

#include <QCoroSignal>
#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QJsonDocument>
#include <QPointer>

#include <algorithm>
#include <utility>

namespace swiftify {

namespace {

/// how long it is kept, with its model loaded, after the last job
constexpr int kIdleMs = 45'000;
/// no line it says is as long as this
constexpr qsizetype kMostRead = 8 * 1024 * 1024;

} // namespace

AiHelper::AiHelper(QString program, QObject *parent)
    : QObject(parent)
    , m_program(std::move(program))
{
    m_idle.setSingleShot(true);
    m_idle.setInterval(kIdleMs);
    // it ends with its input
    connect(&m_idle, &QTimer::timeout, &m_process, &QProcess::closeWriteChannel);
    m_process.setProcessChannelMode(QProcess::ForwardedErrorChannel);
    connect(&m_process, &QProcess::readyReadStandardOutput, this, &AiHelper::read);
    connect(&m_process, &QProcess::finished, this, &AiHelper::ended);
    connect(&m_process, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) ended();
    });
}

AiHelper::~AiHelper()
{
    m_process.disconnect(this);
    m_process.kill();
    m_process.waitForFinished(1000);
}

QString AiHelper::find()
{
#ifdef Q_OS_WIN
    const QString name = QStringLiteral("swiftify-ai.exe");
#else
    const QString name = QStringLiteral("swiftify-ai");
#endif
    const QDir here(QCoreApplication::applicationDirPath());
    QStringList places{here.filePath(name), here.filePath(QStringLiteral("../lib/swiftify/") + name),
                       here.filePath(QStringLiteral("../libexec/swiftify/") + name)};
    if (const QString given = qEnvironmentVariable("SWIFTIFY_AI_HELPER"); !given.isEmpty()) places = {given};
    for (const QString &place : std::as_const(places)) {
        const QFileInfo file(place);
        if (file.isFile() && file.isExecutable()) return file.canonicalFilePath();
    }
    return {};
}

QCoro::Task<QJsonObject> AiHelper::run(QJsonObject request, QByteArray payload, CancelToken token,
                                       std::function<void(const QJsonObject &)> said)
{
    throwIfCancelled(token);
    if (!isAvailable()) throw AiError(QStringLiteral("helper"));
    const auto job = std::make_shared<AiJob>();
    job->id = ++m_lastId;
    request.insert(QStringLiteral("id"), qint64(job->id));
    job->request = QJsonDocument(request).toJson(QJsonDocument::Compact) + '\n' + payload;
    payload.clear();
    job->said = std::move(said);
    const auto withdrawn = std::make_shared<std::function<void()>>([helper = QPointer(this), id = job->id] {
        if (helper) helper->withdraw(id);
    });
    if (token) token->watch(withdrawn);
    m_waiting.push_back(job);
    // after this has begun to wait
    QMetaObject::invokeMethod(this, &AiHelper::next, Qt::QueuedConnection);
    const auto [ok, result] = co_await qCoro(job.get(), &AiJob::finished);
    throwIfCancelled(token);
    if (!ok) throw AiError(result.value(QLatin1StringView("error")).toString(QStringLiteral("helper")));
    co_return result;
}

void AiHelper::next()
{
    if (m_job || m_waiting.empty()) return;
    m_idle.stop();
    if (m_process.state() == QProcess::NotRunning) {
        m_read.clear();
        m_process.start(m_program, QStringList());
    }
    m_job = m_waiting.front();
    m_waiting.pop_front();
    m_process.write(std::exchange(m_job->request, {}));
}

void AiHelper::read()
{
    m_read += m_process.readAllStandardOutput();
    qsizetype start = 0;
    for (qsizetype end = m_read.indexOf('\n', start); end >= 0; end = m_read.indexOf('\n', start)) {
        const auto message = QJsonDocument::fromJson(QByteArrayView(m_read).sliced(start, end - start).toByteArray()).object();
        start = end + 1;
        if (!m_job || quint64(message.value(QLatin1StringView("id")).toDouble()) != m_job->id) continue;
        if (message.contains(QLatin1StringView("error"))) {
            finish(false, message);
        } else if (const auto result = message.value(QLatin1StringView("result")); result.isObject()) {
            finish(true, result.toObject());
        } else if (m_job->said) {
            m_job->said(message);
        }
    }
    m_read.remove(0, start);
    if (m_read.size() > kMostRead) m_process.kill();
}

void AiHelper::ended()
{
    if (m_job) finish(false, {{QStringLiteral("error"), QStringLiteral("helper")}});
}

void AiHelper::finish(bool ok, const QJsonObject &result)
{
    const auto job = std::exchange(m_job, {});
    m_idle.start();
    if (!m_waiting.empty()) QMetaObject::invokeMethod(this, &AiHelper::next, Qt::QueuedConnection);
    emit job->finished(ok, result);
}

void AiHelper::withdraw(quint64 id)
{
    if (m_job && m_job->id == id) {
        // it can't be told to leave a job, but it starts quickly
        m_process.kill();
        m_process.waitForFinished(1000);
        if (m_job && m_job->id == id) finish(false, {});
        return;
    }
    const auto job = std::find_if(m_waiting.begin(), m_waiting.end(), [id](const auto &each) { return each->id == id; });
    if (job == m_waiting.end()) return;
    const auto gone = *job;
    m_waiting.erase(job);
    emit gone->finished(false, {});
}

} // namespace swiftify
