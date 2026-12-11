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

#include "ai/AiModels.h"

#include "app/Settings.h"

#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QNetworkReply>
#include <QStorageInfo>
#include <QThreadPool>
#include <QUrl>

#include <utility>

using namespace Qt::StringLiterals;

namespace swiftify {

namespace {

AiModels *s_instance = nullptr;

constexpr auto kTranslatorKey = "aiTranslator"_L1;
constexpr auto kDeviceKey = "aiDevice"_L1;
/// room left on the disk after a download
constexpr qint64 kSpare = 256LL * 1024 * 1024;

QByteArray digest(const QString &path)
{
    QFile file(path);
    QCryptographicHash hash(QCryptographicHash::Sha256);
    if (!file.open(QIODevice::ReadOnly) || !hash.addData(&file)) return {};
    return hash.result().toHex();
}

} // namespace

// --- a model -----------------------------------------------------------------------

AiModel::AiModel(Source source, AiModels *models)
    : QObject(models)
    , m_source(std::move(source))
    , m_models(models)
{
    // it was checked when it came
    if (QFileInfo(path()).size() == m_source.size) m_state = Ready;
}

AiModel::~AiModel()
{
    if (m_reply) {
        m_reply->disconnect(this);
        m_reply->abort();
    }
}

QString AiModel::page() const
{
    return u"https://huggingface.co/"_s + m_source.repository;
}

QString AiModel::path() const
{
    return m_models->directory() + u'/' + m_source.id + u'.' + QFileInfo(m_source.file).suffix();
}

void AiModel::download()
{
    if (m_state != Absent) return;
    if (!QDir().mkpath(m_models->directory())) return fail(u"space"_s);
    m_part.setFileName(path() + u".part"_s);
    if (!m_part.open(QIODevice::ReadWrite | QIODevice::Append)) return fail(u"space"_s);
    if (m_part.size() > m_source.size) m_part.resize(0);
    const QStorageInfo storage(m_models->directory());
    if (storage.isValid() && storage.bytesAvailable() < m_source.size - m_part.size() + kSpare) {
        m_part.close();
        return fail(u"space"_s);
    }
    start();
}

void AiModel::start()
{
    set(Downloading, qreal(m_part.size()) / qreal(m_source.size));
    if (m_part.size() == m_source.size) return check();
    QNetworkRequest request(QUrl(page() + u"/resolve/"_s + m_source.revision + u'/' + m_source.file));
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::NoLessSafeRedirectPolicy);
    request.setAttribute(QNetworkRequest::CookieLoadControlAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::CookieSaveControlAttribute, QNetworkRequest::Manual);
    request.setHeader(QNetworkRequest::UserAgentHeader, "Swiftify");
    request.setRawHeader("Accept-Encoding", "identity");
    // a stall, not the whole of it
    request.setTransferTimeout(60'000);
    if (m_part.size() > 0) request.setRawHeader("Range", "bytes=" + QByteArray::number(m_part.size()) + '-');
    auto *reply = m_models->network()->get(request);
    m_reply = reply;
    reply->setReadBufferSize(4 * 1024 * 1024);
    connect(reply, &QNetworkReply::readyRead, this, &AiModel::receive);
    connect(reply, &QNetworkReply::finished, this, &AiModel::received);
}

void AiModel::receive()
{
    const int status = m_reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
    // an error's own page is not the model
    if (status != 200 && status != 206) return;
    const bool first = !m_reply->property("_swiftify_begun").toBool();
    m_reply->setProperty("_swiftify_begun", true);
    if (first && status == 200) m_part.resize(0);
    const QByteArray data = m_reply->readAll();
    if (m_part.size() + data.size() > m_source.size) {
        m_part.resize(0);
        m_reply->abort();
        return;
    }
    if (m_part.write(data) != data.size()) {
        m_error = u"space"_s;
        m_reply->abort();
        return;
    }
    const qreal progress = qreal(m_part.size()) / qreal(m_source.size);
    // not for every packet
    if (progress - m_progress >= 0.002 || progress >= 1) set(Downloading, progress, m_error);
}

void AiModel::received()
{
    const auto reply = std::exchange(m_reply, {});
    reply->deleteLater();
    if (reply->bytesAvailable() > 0 && reply->error() == QNetworkReply::NoError) {
        m_reply = reply;
        receive();
        m_reply.clear();
    }
    m_part.flush();
    if (m_state != Downloading) return;
    if (m_part.size() == m_source.size) return check();
    m_part.close();
    fail(m_error.isEmpty() ? u"network"_s : m_error);
}

void AiModel::check()
{
    m_part.close();
    set(Checking, 1);
    QThreadPool::globalInstance()->start([model = QPointer(this), path = m_part.fileName(), generation = ++m_generation] {
        const QByteArray found = digest(path);
        QMetaObject::invokeMethod(
            QCoreApplication::instance(),
            [model, found, generation] {
                if (!model || model->m_generation != generation || model->m_state != Checking) return;
                if (found != model->m_source.sha256) {
                    QFile::remove(model->m_part.fileName());
                    return model->fail(u"damaged"_s);
                }
                QFile::remove(model->path());
                if (!QFile::rename(model->m_part.fileName(), model->path())) return model->fail(u"space"_s);
                for (const auto &old : model->m_source.replaced) {
                    for (const auto &suffix : {QString(), u".part"_s}) {
                        QFile::remove(model->m_models->directory() + u'/' + old + suffix);
                    }
                }
                model->set(Ready);
            },
            Qt::QueuedConnection);
    });
}

void AiModel::cancel()
{
    if (m_state != Downloading && m_state != Checking) return;
    ++m_generation;
    set(Absent);
    if (m_reply) m_reply->abort();
    m_part.close();
}

void AiModel::remove()
{
    cancel();
    QFile::remove(path());
    QFile::remove(path() + u".part"_s);
    set(Absent);
}

void AiModel::fail(const QString &error)
{
    set(Absent, 0, error);
}

void AiModel::set(State state, qreal progress, const QString &error)
{
    m_state = state;
    m_progress = progress;
    m_error = error;
    emit changed();
}

// --- all of them -------------------------------------------------------------------

AiModels::AiModels(Settings *settings, QString directory, QObject *parent)
    : QObject(parent)
    , m_settings(settings)
    , m_directory(std::move(directory))
{
    const auto add = [this](QList<AiModel *> &list, AiModel::Source source) {
        auto *model = new AiModel(std::move(source), this);
        list.append(model);
        connect(model, &AiModel::changed, this, [this, was = model->isReady(), model]() mutable {
            if (std::exchange(was, model->isReady()) != model->isReady()) emit translatorChanged();
        });
    };
    add(m_translation, {u"hy-mt3-1.8b"_s, u"Hy-MT3 1.8B"_s, u"Apache-2.0"_s, u"tencent/Hy-MT3-1.8B-GGUF"_s,
                        u"02969629feae5b30a9c084179517a5de188f8862"_s, u"Hy-MT3-1.8B-Q4_K_M.gguf"_s, 1'348'432'160,
                        "bae6e591103654ff43ef0de7d1492f6e6df1f955505f6bb2cc52e86fc399a942"});
    add(m_translation, {u"hy-mt3-7b"_s, u"Hy-MT3 7B"_s, u"Apache-2.0"_s, u"tencent/Hy-MT3-7B-GGUF"_s,
                        u"4447cb3fa166b0a9b7219fe942a7fa979ac46423"_s, u"Hy-MT3-7B-Q4_K_M.gguf"_s, 5'145'531'232,
                        "e08a5098918c6615e1a84fbe714637237bfdc832e17761bdde4bb65878eb17c9"});
    add(m_timing, {u"w2v-bert-lyrics"_s, u"w2v-BERT 2.0 Music Lyrics"_s, u"MIT"_s,
                   u"aurare/w2v-bert-music-lyrics-ctc-onnx"_s, u"879db78f2d69dc92763a2d5e033c15695c29da2b"_s,
                   u"model.onnx.data"_s, 1'162'871'602,
                   "2dd380bb6ddaa5581804d18c6da949107f4bf8c12f677c232b02bdd75fb29331",
                   {u"hubert-ja.onnx"_s, u"mms-300m.onnx"_s}});
    s_instance = this;
}

AiModels::~AiModels()
{
    if (s_instance == this) s_instance = nullptr;
}

AiModels *AiModels::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

AiModel *AiModels::translator() const
{
    const QString chosen = m_settings->value(kTranslatorKey).toString();
    AiModel *ready = nullptr;
    for (auto *model : m_translation) {
        if (!model->isReady()) continue;
        if (model->modelId() == chosen) return model;
        if (!ready) ready = model;
    }
    return ready;
}

void AiModels::choose(AiModel *translator)
{
    if (!translator || !m_translation.contains(translator)) return;
    m_settings->setValue(kTranslatorKey, translator->modelId());
    emit translatorChanged();
}

QString AiModels::device() const
{
    const QString device = m_settings->value(kDeviceKey).toString();
    return device == "gpu"_L1 || device == "cpu"_L1 ? device : u"auto"_s;
}

void AiModels::setDevice(const QString &device)
{
    if (device == this->device()) return;
    m_settings->setValue(kDeviceKey, device);
    emit deviceChanged();
}

} // namespace swiftify
