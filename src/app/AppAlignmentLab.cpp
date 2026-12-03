// SPDX-License-Identifier: GPL-3.0-or-later

#include "app/AppController.h"
#include "core/BoundedRead.h"
#include "app/ErrorCenter.h"
#include "app/Settings.h"
#include "playback/PlaybackController.h"
#include "../../tools/alignment-lab/gui/JobFiles.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSaveFile>
#include <QStandardPaths>
#include <QTemporaryDir>

#include <memory>

namespace swiftify {

namespace {
QString labExecutable()
{
#ifdef Q_OS_WIN
    const QString name = QStringLiteral("alignment-lab.exe");
#else
    const QString name = QStringLiteral("alignment-lab");
#endif
    return QDir(QCoreApplication::applicationDirPath()).filePath(name);
}

void showAlignmentError(const QString &message)
{
    if (auto *errors = ErrorCenter::instance()) {
        errors->show(message);
    }
}
} // namespace

bool AppController::alignmentLabAvailable() const
{
    const QFileInfo executable(labExecutable());
    return executable.isFile() && executable.isExecutable();
}

void AppController::openAlignmentLab()
{
    if (m_alignmentLab) {
        showAlignmentError(tr("Alignment Lab is already open."));
        return;
    }
    auto *player = PlaybackController::instance();
    if (!player || !player->hasSong() || !alignmentLabAvailable()) {
        return;
    }
    const Song song = player->currentSong();
    if (!song.isLocalFile() && !song.isYoutubeMusic()) {
        return;
    }

    QString runtime = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
    if (runtime.isEmpty()) {
        runtime = QDir::tempPath();
    }
    const auto directory = std::make_shared<QTemporaryDir>(QDir(runtime).filePath(QStringLiteral("swiftify-alignment-XXXXXX")));
    const QString inputPath = directory->filePath(QLatin1StringView(alignment::InputName));
    QString lyrics = player->alignmentLyricsText();
    if (lyrics.toUtf8().size() > alignment::MaxLyrics) {
        lyrics.clear();
    }
    const QJsonObject input{
        {QStringLiteral("title"), song.name.left(512)},
        {QStringLiteral("artist"), song.artists.left(512)},
        {QStringLiteral("audio"), song.localPath()},
        {QStringLiteral("durationMs"), song.durationMs > 0 ? song.durationMs : player->durationMs()},
        {QStringLiteral("lyrics"), lyrics},
        {QStringLiteral("uiLanguage"), Settings::instance() ? Settings::instance()->language() : QString{}},
    };
    const QByteArray data = QJsonDocument(input).toJson(QJsonDocument::Compact);
    QSaveFile manifest(inputPath);
    if (!directory->isValid() || data.size() > alignment::MaxInput || !manifest.open(QIODevice::WriteOnly)
        || manifest.write(data) != data.size() || !manifest.commit()) {
        showAlignmentError(tr("Could not prepare the Alignment Lab session."));
        return;
    }

    auto *process = new QProcess(this);
    m_alignmentLab = process;
    process->setStandardOutputFile(QProcess::nullDevice());
    process->setStandardErrorFile(QProcess::nullDevice());
    connect(process, &QProcess::errorOccurred, this, [process](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            showAlignmentError(tr("Could not start Alignment Lab."));
            process->deleteLater();
        }
    });
    const quint64 generation = player->youtubeSessionGeneration();
    connect(process, &QProcess::finished, this, [this, process, directory, song, generation, player = QPointer(player)](int code, QProcess::ExitStatus status) {
        process->deleteLater();
        if (m_quitting) {
            return;
        }
        if (code != 0 || status != QProcess::NormalExit) {
            showAlignmentError(tr("Alignment Lab closed unexpectedly."));
            return;
        }
        const QFileInfo info(directory->filePath(QLatin1StringView(alignment::ResultName)));
        if (!info.exists()) {
            return; // the user closed the window without applying a report
        }
        QFile result(info.absoluteFilePath());
        if (!player || (song.isYoutubeMusic() && generation != player->youtubeSessionGeneration())
            || !info.isFile() || info.isSymLink() || info.size() > alignment::MaxResult || !result.open(QIODevice::ReadOnly)
            || !player->applyAlignmentLyrics(song, readBounded(result, alignment::MaxResult).value_or(QByteArray()))) {
            showAlignmentError(tr("Could not apply the Alignment Lab result."));
        } else {
            emit raiseRequested();
        }
    });
    process->start(labExecutable(), {QStringLiteral("--swiftify-job"), inputPath});
}

void AppController::stopAlignmentLab()
{
    if (m_alignmentLab && m_alignmentLab->state() != QProcess::NotRunning) {
        disconnect(m_alignmentLab, nullptr, this, nullptr);
        // Closing the pipe asks the companion to quit through its Qt event
        // loop, which also cleans up its worker and decoder.
        m_alignmentLab->closeWriteChannel();
        if (!m_alignmentLab->waitForFinished(1200)) {
            m_alignmentLab->terminate();
            m_alignmentLab->waitForFinished(500);
        }
    }
}

} // namespace swiftify
