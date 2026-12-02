// SPDX-License-Identifier: GPL-3.0-or-later

#include "Lab.h"
#include "JobFiles.h"

#include <QDataStream>
#include <QFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QXmlStreamReader>
#include <QtTest>

class WorkerTest : public QObject
{
    Q_OBJECT
private slots:
    void alignsExportsAndCancels()
    {
        if (QStandardPaths::findExecutable(QStringLiteral("ffmpeg")).isEmpty()
            || (qEnvironmentVariableIsEmpty("ALIGNMENT_LAB_PYTHON")
                && QStandardPaths::findExecutable(QStringLiteral("python3")).isEmpty())) {
            QSKIP("FFmpeg and Python 3 are required for the worker test.");
        }
        QTemporaryDir temp;
        QVERIFY(temp.isValid());
        qputenv("ALIGNMENT_LAB_REGISTRY", QFile::encodeName(temp.filePath(QStringLiteral("models.json"))));
        const QString input = temp.filePath(QStringLiteral("input.wav"));
        {
            QFile file(input);
            QVERIFY(file.open(QIODevice::WriteOnly));
            QDataStream wav(&file);
            wav.setByteOrder(QDataStream::LittleEndian);
            constexpr quint32 samples = 16'000;
            wav.writeRawData("RIFF", 4);
            wav << quint32(36 + samples * 2);
            wav.writeRawData("WAVEfmt ", 8);
            wav << quint32(16) << quint16(1) << quint16(1)
                << quint32(samples) << quint32(samples * 2) << quint16(2) << quint16(16);
            wav.writeRawData("data", 4);
            const QByteArray pcm(samples * 2, '\0');
            wav << quint32(pcm.size());
            QCOMPARE(wav.writeRawData(pcm.constData(), pcm.size()), pcm.size());
        }
        Lab lab;
        const QString manifestPath = temp.filePath(QLatin1StringView(swiftify::alignment::InputName));
        const auto manifest = QJsonDocument(QJsonObject{
            {QStringLiteral("title"), QStringLiteral("Handoff track")},
            {QStringLiteral("audio"), input},
            {QStringLiteral("lyrics"), QStringLiteral("A & test\nAnd another")},
            {QStringLiteral("durationMs"), 1000},
        }).toJson();
        {
            QFile file(manifestPath);
            QVERIFY(file.open(QIODevice::WriteOnly));
            QCOMPARE(file.write(manifest), manifest.size());
        }
        QVERIFY(lab.loadSwiftifyJob(manifestPath));
        QCOMPARE(lab.trackTitle(), QStringLiteral("Handoff track"));
        QCOMPARE(lab.initialAudio(), QUrl::fromLocalFile(input));
        QVERIFY(!lab.applyToSwiftify(0));
        lab.refresh();
        QTRY_VERIFY_WITH_TIMEOUT(!lab.busy(), 5000);
        QVERIFY2(!lab.models().isEmpty(), qPrintable(lab.error()));
        QCOMPARE(lab.models().front().toMap().value(QStringLiteral("id")).toString(), QStringLiteral("heuristic"));

        const auto run = [&] {
            lab.run({QStringLiteral("heuristic")}, lab.initialAudio(),
                    lab.initialLyrics(), QStringLiteral("en"),
                    QStringLiteral("cpu"), true, QUrl{});
        };
        run();
        lab.cancel();
        QTRY_VERIFY_WITH_TIMEOUT(!lab.busy(), 5000);
        QCOMPARE(lab.status(), QStringLiteral("Cancelled"));

        run();
        QTRY_VERIFY_WITH_TIMEOUT(!lab.busy(), 5000);
        QCOMPARE(lab.reports().size(), 1);
        QCOMPARE(lab.cues(0, 0).size(), 2);
        QCOMPARE(lab.cues(0, 1).size(), 4);
        const auto path = temp.filePath(QStringLiteral("out.json"));
        lab.save(0, QStringLiteral("json"), QUrl::fromLocalFile(path));
        QFile output(path);
        QVERIFY2(output.open(QIODevice::ReadOnly), qPrintable(lab.error()));
        QVERIFY(QJsonDocument::fromJson(output.readAll()).isObject());

        const auto timedPath = temp.filePath(QLatin1StringView(swiftify::alignment::ResultName));
        QVERIFY(!QFile::exists(timedPath));
        QVERIFY2(lab.applyToSwiftify(0), qPrintable(lab.error()));
        QFile timedOutput(timedPath);
        QVERIFY(timedOutput.open(QIODevice::ReadOnly));
        QXmlStreamReader xml(&timedOutput);
        QStringList lyrics;
        while (!xml.atEnd()) {
            if (xml.readNext() == QXmlStreamReader::StartElement && xml.name() == u"p") {
                QVERIFY(xml.attributes().hasAttribute(u"begin"));
                QVERIFY(xml.attributes().hasAttribute(u"end"));
                // Estimated timings must not acquire word or character spans.
                lyrics.append(xml.readElementText(QXmlStreamReader::ErrorOnUnexpectedElement));
            }
        }
        QVERIFY2(!xml.hasError(), qPrintable(xml.errorString()));
        QCOMPARE(lyrics.join(u'\n'), lab.initialLyrics());
    }
};

QTEST_GUILESS_MAIN(WorkerTest)
#include "tst_worker.moc"
