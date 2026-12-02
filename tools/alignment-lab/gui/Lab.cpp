// SPDX-License-Identifier: GPL-3.0-or-later

#include "Lab.h"
#include "JobFiles.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QSaveFile>
#include <QStandardPaths>
#include <QStringDecoder>
#include <QTimer>
#include <QXmlStreamWriter>

#include <algorithm>

#if defined(Q_OS_UNIX)
#include <csignal>
#include <unistd.h>
#endif

namespace {
constexpr qsizetype MaxOutput = 16 * 1024 * 1024;
using swiftify::alignment::MaxLyrics;

QByteArray timedDocument(const QVariantMap &result)
{
    const bool hasWordIntervals = result.value(QStringLiteral("timing")).toString() == QLatin1StringView("ctc");
    QByteArray document;
    QXmlStreamWriter xml(&document);
    xml.writeStartDocument();
    xml.writeStartElement(QStringLiteral("tt"));
    xml.writeDefaultNamespace(QStringLiteral("http://www.w3.org/ns/ttml"));
    xml.writeStartElement(QStringLiteral("body"));
    xml.writeStartElement(QStringLiteral("div"));
    auto interval = [&xml](QStringView element, int start, int end) {
        xml.writeStartElement(element);
        xml.writeAttribute(QStringLiteral("begin"), QString::number(start) + QLatin1StringView("ms"));
        xml.writeAttribute(QStringLiteral("end"), QString::number(end) + QLatin1StringView("ms"));
    };
    for (const auto &cue : result.value(QStringLiteral("lines")).toList()) {
        const auto line = cue.toMap();
        const int start = line.value(QStringLiteral("start_ms")).toInt();
        const int end = line.value(QStringLiteral("end_ms")).toInt();
        const QString text = line.value(QStringLiteral("text")).toString();
        if (start < 0 || end <= start || text.trimmed().isEmpty()) {
            continue;
        }
        interval(u"p", start, end);
        qsizetype cursor = 0;
        if (hasWordIntervals) {
            for (const auto &child : line.value(QStringLiteral("children")).toList()) {
                const auto word = child.toMap();
                const QString written = word.value(QStringLiteral("text")).toString();
                const int wordStart = word.value(QStringLiteral("start_ms")).toInt();
                const int wordEnd = word.value(QStringLiteral("end_ms")).toInt();
                const qsizetype at = text.indexOf(written, cursor);
                if (written.isEmpty() || at < 0 || wordStart < start || wordEnd <= wordStart || wordEnd > end) {
                    continue;
                }
                xml.writeCharacters(QStringView(text).sliced(cursor, at - cursor));
                interval(u"span", wordStart - start, wordEnd - start);
                xml.writeCharacters(written);
                xml.writeEndElement();
                cursor = at + written.size();
            }
        }
        xml.writeCharacters(QStringView(text).sliced(cursor));
        xml.writeEndElement();
        if (document.size() > swiftify::alignment::MaxResult) {
            return {};
        }
    }
    xml.writeEndDocument();
    return xml.hasError() || document.size() > swiftify::alignment::MaxResult ? QByteArray{} : document;
}

bool sameFile(const QString &path, const QString &input)
{
    if (input.isEmpty()) {
        return false;
    }
    return QFileInfo(path).absoluteFilePath() == QFileInfo(input).absoluteFilePath()
        || (QFileInfo(path).exists() && QFileInfo(path).canonicalFilePath() == QFileInfo(input).canonicalFilePath());
}
}

Lab::Lab(QObject *parent) : QObject(parent)
{
    m_preview.setProgram(QStandardPaths::findExecutable(QStringLiteral("ffplay")));
    m_preview.setStandardOutputFile(QProcess::nullDevice());
    m_preview.setStandardErrorFile(QProcess::nullDevice());
    connect(&m_preview, &QProcess::stateChanged, this, &Lab::previewPlayingChanged);
#if defined(Q_OS_UNIX)
    m_worker.setUnixProcessParameters(QProcess::UnixProcessFlag::CreateNewSession);
#endif
    connect(&m_worker, &QProcess::started, this, [this] {
        if (m_job == Job::Run) {
            m_worker.write(m_lyrics);
        }
        m_worker.closeWriteChannel();
        if (m_cancelled) {
            interrupt(15);
        }
    });
    connect(&m_worker, &QProcess::readyReadStandardOutput, this, &Lab::consume);
    connect(&m_worker, &QProcess::readyReadStandardError, this, [this] {
        const auto data = m_worker.readAllStandardError();
        if (m_stderr.size() < 4096) {
            m_stderr.append(data.left(4096 - m_stderr.size()));
        }
    });
    connect(&m_worker, &QProcess::finished, this, &Lab::finished);
    connect(&m_worker, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            m_job = Job::Idle;
            fail(tr("Could not launch the Alignment Lab worker (%1).").arg(m_worker.errorString()));
        }
    });
}

Lab::~Lab()
{
    m_worker.disconnect(this);
    if (m_worker.state() != QProcess::NotRunning) {
        interrupt(9);
        m_worker.waitForFinished(500);
    }
}

bool Lab::loadSwiftifyJob(const QString &inputPath)
{
    using namespace swiftify::alignment;
    const QFileInfo info(inputPath);
    QFile input(inputPath);
    if (info.fileName() != QLatin1StringView(InputName) || !info.isFile() || info.isSymLink()
        || info.size() > MaxInput || !input.open(QIODevice::ReadOnly)) {
        return false;
    }
    const QByteArray data = input.read(MaxInput + 1);
    const auto job = QJsonDocument::fromJson(data).object();
    const auto title = job.value(QStringLiteral("title"));
    if (data.size() > MaxInput || !title.isString()) {
        return false;
    }
    m_trackTitle = title.toString();
    m_trackArtist = job.value(QStringLiteral("artist")).toString();
    m_uiLanguage = job.value(QStringLiteral("uiLanguage")).toString();
    m_initialLyrics = job.value(QStringLiteral("lyrics")).toString();
    if (m_initialLyrics.toUtf8().size() > MaxLyrics) {
        return false;
    }
    const QString audio = job.value(QStringLiteral("audio")).toString();
    if (QDir::isAbsolutePath(audio) && QFileInfo(audio).isFile()) {
        m_initialAudio = QUrl::fromLocalFile(audio);
    }
    m_trackDurationMs = job.value(QStringLiteral("durationMs")).toInt();
    m_resultPath = info.dir().filePath(QLatin1StringView(ResultName));
    return true;
}

void Lab::refresh()
{
    if (!busy()) {
        start(Job::List, {QStringLiteral("models")});
    }
}

void Lab::registerModel(QString id, QString profile, const QUrl &file, QString name,
                        QString license, QString source)
{
    if (busy()) {
        return;
    }
    if (!file.isLocalFile()) {
        fail(tr("Choose a local ONNX model file."));
        return;
    }
    start(Job::Modify, {QStringLiteral("register"), QStringLiteral("--id=") + id,
                        QStringLiteral("--profile=") + profile,
                        QStringLiteral("--file=") + file.toLocalFile(),
                        QStringLiteral("--name=") + name, QStringLiteral("--license=") + license,
                        QStringLiteral("--source=") + source});
}

void Lab::removeModel(QString id)
{
    if (!busy()) {
        start(Job::Modify, {QStringLiteral("remove"), QStringLiteral("--id=") + id});
    }
}

void Lab::run(QStringList ids, const QUrl &audio, QString lyrics, QString language,
              QString device, bool benchmark, const QUrl &reference)
{
    if (busy()) {
        return;
    }
    if (ids.isEmpty() || !audio.isLocalFile() || lyrics.trimmed().isEmpty()) {
        fail(tr("Choose a model, a local audio file and lyric text."));
        return;
    }
    m_lyrics = lyrics.toUtf8();
    if (m_lyrics.size() > MaxLyrics) {
        fail(tr("Lyrics exceed 64 KiB."));
        return;
    }
    stopPreview();
    m_ids = ids;
    m_reportAudio = audio.toLocalFile();
    m_runCount = ids.size();
    m_progress = 0.0;
    m_reports.clear();
    m_runArgs = {benchmark ? QStringLiteral("benchmark") : QStringLiteral("align"),
                 QStringLiteral("--events"), QStringLiteral("--audio=") + audio.toLocalFile(),
                 QStringLiteral("--lyrics=-"), QStringLiteral("--language=") + language,
                 QStringLiteral("--device=") + device};
    if (reference.isLocalFile()) {
        m_runArgs.append(QStringLiteral("--reference=") + reference.toLocalFile());
    }
    emit reportsChanged();
    nextRun();
}

void Lab::nextRun()
{
    const auto id = m_ids.takeFirst();
    auto arguments = m_runArgs;
    arguments.append(QStringLiteral("--model=") + id);
    start(Job::Run, arguments);
}

void Lab::start(Job job, const QStringList &arguments)
{
    m_job = job;
    m_cancelled = false;
    m_gotReport = false;
    m_stdout.clear();
    m_stderr.clear();
    if (job != Job::Run || m_ids.size() == m_runCount - 1) {
        m_error.clear();
    }

    QString python = qEnvironmentVariable("ALIGNMENT_LAB_PYTHON");
    if (python.isEmpty()) {
        python = QStandardPaths::findExecutable(QStringLiteral("python3"));
    }
    if (python.isEmpty()) {
        m_job = Job::Idle;
        fail(tr("Python 3 was not found. Set ALIGNMENT_LAB_PYTHON to its executable."));
        return;
    }
    QDir runtime(QCoreApplication::applicationDirPath());
    if (!runtime.exists(QStringLiteral("alignment_lab/__main__.py"))) {
        runtime.cd(QStringLiteral(ALIGNMENT_LAB_DATA_DIR));
    }
    if (!runtime.exists(QStringLiteral("alignment_lab/__main__.py"))) {
        m_job = Job::Idle;
        fail(tr("The Alignment Lab backend files are missing."));
        return;
    }
    m_status = tr("Starting worker…");
    emit stateChanged();
    auto environment = QProcessEnvironment::systemEnvironment();
    environment.insert(QStringLiteral("ALIGNMENT_LAB_BACKGROUND"), QStringLiteral("1"));
    m_worker.setProcessEnvironment(environment);
    m_worker.setWorkingDirectory(runtime.absolutePath());
    m_worker.start(python, QStringList{QStringLiteral("-B"), QStringLiteral("-m"),
                                      QStringLiteral("alignment_lab")} + arguments);
}

void Lab::consume()
{
    const auto data = m_worker.readAllStandardOutput();
    if (m_stdout.size() + data.size() > MaxOutput) {
        fail(tr("The worker exceeded the output limit."));
        interrupt(9);
        return;
    }
    m_stdout += data;
    if (m_job != Job::Run || m_cancelled) {
        return;
    }
    for (qsizetype end = m_stdout.indexOf('\n'); end >= 0; end = m_stdout.indexOf('\n')) {
        const auto event = QJsonDocument::fromJson(m_stdout.first(end)).object();
        m_stdout.remove(0, end + 1);
        const auto type = event.value(QStringLiteral("event")).toString();
        if (type == QStringLiteral("progress")) {
            const int completed = m_runCount - m_ids.size() - 1;
            m_progress = (completed + event.value(QStringLiteral("value")).toDouble()) / m_runCount;
            m_status = event.value(QStringLiteral("stage")).toString();
            emit stateChanged();
        } else if (type == QStringLiteral("result") && !m_gotReport) {
            m_gotReport = true;
            m_reports.append(event.value(QStringLiteral("report")).toObject().toVariantMap());
            emit reportsChanged();
        } else if (type == QStringLiteral("error")) {
            fail(event.value(QStringLiteral("message")).toString());
        }
    }
}

void Lab::finished(int code, QProcess::ExitStatus exit)
{
    consume();
    const auto previous = m_job;
    if (m_cancelled) {
        m_job = Job::Idle;
        m_ids.clear();
        m_status = tr("Cancelled");
        emit stateChanged();
        return;
    }
    if (exit != QProcess::NormalExit || (code != 0 && !m_gotReport)) {
        auto detail = QString::fromUtf8(m_stderr).trimmed();
        if (!detail.isEmpty() || m_error.isEmpty()) {
            fail(detail.isEmpty() ? tr("Worker exited with code %1.").arg(code) : detail);
        }
    } else if (previous == Job::List) {
        const auto obj = QJsonDocument::fromJson(m_stdout).object();
        m_models = obj.value(QStringLiteral("models")).toVariant().toList();
        emit modelsChanged();
    }
    if (previous == Job::Run && !m_ids.isEmpty()) {
        QTimer::singleShot(0, this, [this] {
            if (!m_ids.isEmpty() && !m_cancelled) {
                nextRun();
            } else {
                m_job = Job::Idle;
                emit stateChanged();
            }
        });
        return;
    }
    m_job = Job::Idle;
    if (previous == Job::Modify && code == 0 && exit == QProcess::NormalExit) {
        refresh();
    } else {
        m_status = previous == Job::Run ? tr("Finished") : QString{};
        emit stateChanged();
    }
}

void Lab::interrupt(int signal)
{
    if (m_worker.processId() == 0) {
        return;
    }
#if defined(Q_OS_UNIX)
    if (::kill(-static_cast<pid_t>(m_worker.processId()), signal) == 0) {
        return;
    }
#endif
    if (signal == 9) {
        m_worker.kill();
    } else {
        m_worker.terminate();
    }
}

void Lab::cancel()
{
    if (m_job != Job::Run || m_cancelled) {
        return;
    }
    m_cancelled = true;
    m_ids.clear();
    m_status = tr("Cancelling…");
    emit stateChanged();
    interrupt(15);
    const auto pid = m_worker.processId();
    QTimer::singleShot(500, this, [this, pid] {
        if (m_cancelled && m_worker.processId() == pid) {
            interrupt(9);
        }
    });
}

void Lab::fail(const QString &error)
{
    m_error = error;
    emit stateChanged();
}

QString Lab::readLyrics(const QUrl &url)
{
    QFile file(url.toLocalFile());
    if (!url.isLocalFile() || !file.open(QIODevice::ReadOnly)) {
        fail(tr("The lyric file could not be opened."));
        return {};
    }
    auto raw = file.read(MaxLyrics + 1);
    if (raw.size() > MaxLyrics) {
        fail(tr("Lyrics exceed 64 KiB."));
        return {};
    }
    QStringDecoder utf8(QStringDecoder::Utf8);
    const QString text = utf8(raw);
    if (utf8.hasError()) {
        fail(tr("The lyric file must be UTF-8."));
        return {};
    }
    m_lyricsPath = file.fileName();
    m_error.clear();
    emit stateChanged();
    return text;
}

void Lab::save(int reportIndex, QString format, const QUrl &url)
{
    if (reportIndex < 0 || reportIndex >= m_reports.size() || !url.isLocalFile()) {
        return;
    }
    const QString path = url.toLocalFile();
    if (sameFile(path, m_lyricsPath)) {
        fail(tr("Choose a destination other than the lyric input file."));
        return;
    }
    for (const auto &argument : m_runArgs) {
        if ((argument.startsWith(QStringLiteral("--audio=")) && sameFile(path, argument.sliced(8)))
            || (argument.startsWith(QStringLiteral("--reference=")) && sameFile(path, argument.sliced(12)))) {
            fail(tr("Choose a destination other than the input or reference."));
            return;
        }
    }
    for (const auto &model : m_models) {
        if (sameFile(path, model.toMap().value(QStringLiteral("path")).toString())) {
            fail(tr("Choose a destination other than a registered model file."));
            return;
        }
    }
    const auto result = resultAt(reportIndex);
    QByteArray data;
    if (format == QStringLiteral("json") && !result.isEmpty()) {
        data = QJsonDocument::fromVariant(result).toJson();
    } else {
        data = result.value(format).toString().toUtf8();
    }
    if (data.isEmpty() || !writeExport(path, data)) {
        return;
    }
    m_error.clear();
    m_status = tr("Saved %1").arg(QFileInfo(path).fileName());
    emit stateChanged();
}

QVariantMap Lab::resultAt(int reportIndex) const
{
    return m_reports.value(reportIndex).toMap().value(QStringLiteral("result")).toMap();
}

bool Lab::writeExport(const QString &path, const QByteArray &data)
{
    QSaveFile output(path);
    if (!output.open(QIODevice::WriteOnly) || output.write(data) != data.size() || !output.commit()) {
        fail(tr("The export could not be written (%1).").arg(output.errorString()));
        return false;
    }
    return true;
}

bool Lab::applyToSwiftify(int reportIndex)
{
    const auto result = resultAt(reportIndex);
    if (!linked() || busy() || result.isEmpty()) {
        return false;
    }
    const int duration = result.value(QStringLiteral("duration_ms")).toInt();
    // A local copy of a streamed recording can differ by container padding.
    // Prevent applying a substantially different edit, even though equal
    // lengths alone cannot identify a recording.
    if (duration <= 0 || (m_initialAudio.isEmpty() && m_trackDurationMs > 0
        && std::abs(qint64(duration) - m_trackDurationMs) > std::max(2000, m_trackDurationMs / 50))) {
        fail(tr("The audio duration differs from the Swiftify track. Choose a local copy of the same recording."));
        return false;
    }
    const auto data = timedDocument(result);
    if (data.isEmpty()) {
        fail(tr("The timed lyrics could not be prepared for Swiftify."));
        return false;
    }
    return writeExport(m_resultPath, data);
}

void Lab::playPreview(int reportIndex, int level, int cueIndex)
{
    if (busy() || previewPlaying() || !previewAvailable() || !QFileInfo(m_reportAudio).isFile()) {
        return;
    }
    const auto cue = cues(reportIndex, level).value(cueIndex).toMap();
    if (cue.isEmpty()) {
        return;
    }
    const int start = std::max(0, cue.value(QStringLiteral("start_ms")).toInt() - 750);
    const int length = std::clamp(cue.value(QStringLiteral("end_ms")).toInt() - start + 750, 1000, 8000);
    const auto seconds = [](int ms) { return QString::number(ms / 1000.0, 'f', 3); };
    m_preview.setArguments({QStringLiteral("-nostats"), QStringLiteral("-loglevel"), QStringLiteral("error"),
                            QStringLiteral("-nodisp"), QStringLiteral("-autoexit"), QStringLiteral("-vn"),
                            QStringLiteral("-protocol_whitelist"), QStringLiteral("file,pipe"),
                            QStringLiteral("-ss"), seconds(start), QStringLiteral("-t"), seconds(length),
                            QFileInfo(m_reportAudio).absoluteFilePath()});
    m_preview.start(QIODevice::ReadOnly);
}

void Lab::stopPreview()
{
    if (previewPlaying()) {
        m_preview.kill();
    }
}

QVariantList Lab::cues(int reportIndex, int level) const
{
    if (reportIndex < 0 || reportIndex >= m_reports.size()) {
        return {};
    }
    auto rows = m_reports[reportIndex].toMap().value(QStringLiteral("result")).toMap()
                    .value(QStringLiteral("lines")).toList();
    for (int depth = 0; depth < level; ++depth) {
        QVariantList next;
        for (const auto &entry : rows) {
            next.append(entry.toMap().value(QStringLiteral("children")).toList());
        }
        rows = std::move(next);
    }
    return rows;
}
