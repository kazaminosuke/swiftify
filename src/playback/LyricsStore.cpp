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

#include "playback/LyricsStore.h"

#include <QCryptographicHash>
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSaveFile>

namespace swiftify {

namespace {

constexpr qsizetype kMostFiles = 3000;
constexpr qint64 kLargestFile = 1024 * 1024;
constexpr int kOldestDays = 90;

QString digest(const QString &text)
{
    return QString::fromLatin1(QCryptographicHash::hash(text.toUtf8(), QCryptographicHash::Sha256).toHex().first(24));
}

} // namespace

QString LyricsStore::path(const QString &key, const QString &uri) const
{
    return m_directory + u'/' + digest(uri) + u'-' + digest(key) + QStringLiteral(".lyrics");
}

std::optional<LyricsStore::Entry> LyricsStore::load(const QString &key, const QString &uri) const
{
    if (m_directory.isEmpty()) return std::nullopt;
    QFile file(path(key, uri));
    if (file.size() > kLargestFile || !file.open(QIODevice::ReadOnly)) return std::nullopt;
    const auto data = QJsonDocument::fromJson(qUncompress(file.readAll())).object();
    const qint64 at = data.value(QStringLiteral("at")).toInteger();
    const qint64 now = QDateTime::currentSecsSinceEpoch();
    if (data.value(QStringLiteral("key")).toString() != key || at <= 0 || at > now) return std::nullopt;
    return Entry {data.value(QStringLiteral("reply")).toString().toUtf8(),
                  data.value(QStringLiteral("external")).toBool(),
                  data.value(QStringLiteral("durationMs")).toInt(), std::chrono::seconds(now - at)};
}

void LyricsStore::store(const QString &key, const QString &uri, const Entry &entry)
{
    if (m_directory.isEmpty() || entry.reply.isEmpty() || !QDir().mkpath(m_directory)) return;
    const QJsonObject data {{QStringLiteral("key"), key},
                            {QStringLiteral("at"), QDateTime::currentSecsSinceEpoch()},
                            {QStringLiteral("external"), entry.fromExternal},
                            {QStringLiteral("durationMs"), entry.durationMs},
                            {QStringLiteral("reply"), QString::fromUtf8(entry.reply)}};
    QSaveFile file(path(key, uri));
    const QByteArray packed = qCompress(QJsonDocument(data).toJson(QJsonDocument::Compact));
    if (packed.size() > kLargestFile || !file.open(QIODevice::WriteOnly)) return;
    file.write(packed);
    file.commit();
    prune();
}

void LyricsStore::forget(const QString &uri)
{
    if (m_directory.isEmpty()) return;
    QDir directory(m_directory);
    for (const auto &name : directory.entryList({digest(uri) + QStringLiteral("-*.lyrics")}, QDir::Files)) {
        directory.remove(name);
    }
}

void LyricsStore::clear()
{
    if (m_directory.isEmpty()) return;
    QDir directory(m_directory);
    for (const auto &name : directory.entryList({QStringLiteral("*.lyrics")}, QDir::Files)) {
        directory.remove(name);
    }
}

void LyricsStore::prune()
{
    // once for as long as the app runs is often enough
    if (std::exchange(m_pruned, true)) return;
    const auto files = QDir(m_directory).entryInfoList({QStringLiteral("*.lyrics")}, QDir::Files, QDir::Time);
    const auto oldest = QDateTime::currentDateTime().addDays(-kOldestDays);
    for (qsizetype index = 0; index < files.size(); ++index) {
        if (index >= kMostFiles || files.at(index).lastModified() < oldest) {
            QFile::remove(files.at(index).filePath());
        }
    }
}

} // namespace swiftify
