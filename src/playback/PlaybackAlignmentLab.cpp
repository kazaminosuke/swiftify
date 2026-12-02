// SPDX-License-Identifier: GPL-3.0-or-later

#include "playback/PlaybackController.h"
#include "../../tools/alignment-lab/gui/JobFiles.h"

#include <QCryptographicHash>
#include <QDir>
#include <QFileInfo>
#include <QSaveFile>
#include <QStandardPaths>

namespace swiftify {

QString PlaybackController::managedLocalLyricsBase(const Song &song)
{
    const auto data = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation);
    if (data.isEmpty() || !song.isLocalFile()) {
        return {};
    }
    const auto identity = QCryptographicHash::hash(song.uri.toUtf8(), QCryptographicHash::Sha256).toHex();
    return data + QStringLiteral("/Swiftify/lyrics/local-") + QString::fromLatin1(identity) + QStringLiteral(".track");
}

QString PlaybackController::alignmentLyricsText() const
{
    if (!m_lyrics) {
        return {};
    }
    QStringList lines;
    qsizetype bytes = 0;
    for (const auto &line : m_lyrics->lines) {
        const QString text = line.words.trimmed();
        if (!text.isEmpty() && text != QStringLiteral("♪") && text != QStringLiteral("♫")) {
            bytes += text.toUtf8().size() + 1;
            if (bytes > alignment::MaxLyrics) {
                return {};
            }
            lines.append(text);
        }
    }
    return lines.join(u'\n');
}

bool PlaybackController::applyAlignmentLyrics(const Song &song, const QByteArray &ttml)
{
    if (ttml.isEmpty() || ttml.size() > alignment::MaxResult) {
        return false;
    }
    const auto parsed = Lyrics::fromTtml(QString::fromUtf8(ttml));
    if (!parsed || !parsed->synchronized) {
        return false;
    }
    const auto base = song.isYoutubeMusic() ? youtubeLyricsBase(song) : managedLocalLyricsBase(song);
    if (base.isEmpty() || !QDir().mkpath(QFileInfo(base).absolutePath())) {
        return false;
    }
    QSaveFile output(Lyrics::editedPath(base));
    if (!output.open(QIODevice::WriteOnly) || output.write(ttml) != ttml.size() || !output.commit()) {
        return false;
    }
    invalidateLyricsCache(song.uri);
    if (m_currentSong && m_currentSong->uri == song.uri) {
        loadLyrics(*m_currentSong);
    }
    return true;
}

} // namespace swiftify
