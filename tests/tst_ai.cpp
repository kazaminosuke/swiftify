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

// what is done to lyrics by the models, with a script in place of the helper
// that runs them.

#include "FakeCore.h"

#include "ai/AiHelper.h"
#include "ai/AiModels.h"
#include "ai/LyricsTools.h"
#include "playback/LyricsEditor.h"
#include "app/ErrorCenter.h"
#include "app/Settings.h"
#include "playback/PlaybackController.h"
#include "spotify/CredentialStore.h"
#include "spotify/SpotifySession.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QNetworkAccessManager>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>

using namespace swiftify;
using namespace swiftify::testing;
using namespace Qt::StringLiterals;

namespace {

constexpr auto kHelper = R"(#!/usr/bin/env python3
import json, sys, time

def say(**what):
    print(json.dumps(what), flush=True)

for line in sys.stdin.buffer:
    job = json.loads(line)
    id, name, lines = job["id"], job["job"], job.get("lines", [])
    if name == "timing":
        heard = sys.stdin.buffer.read(job["samples"] * 2)
        if not heard:
            say(id=id, error="too-short")
            continue
        say(id=id, progress=0.5)
        timed, at = [], 500
        for words in lines:
            timed.append(dict(start=at, end=at + 400, words=[dict(at=0, length=len(words), start=at, end=at + 400)]))
            at += 1000
        if job.get("known") and lines == ["right"]:
            timed = [dict(start=job["known"][0] + 10, end=9000, words=[])]
        result = dict(lines=timed, confidence=0.9)
        if job.get("known"):
            result.update(anchored="elsewhere" not in lines, offset=10 if lines == ["right"] else 1200)
        say(id=id, result=result)
    elif name == "translate":
        if "bad" in lines:
            say(id=id, error="model: no such file")
            continue
        for row, words in enumerate(lines):
            say(id=id, line=row, text=job["to"] + ":" + words, progress=(row + 1) / len(lines))
        say(id=id, result={})
    elif name == "readings":
        say(id=id, result=dict(lines=[dict(romaji="r:" + words, ruby=[dict(at=0, length=1, kana="k")]) for words in lines]))
    elif name == "spelling":
        say(id=id, result=dict(changes=[dict(line=row, text=words.replace("见", "見"))
                                        for row, words in enumerate(lines) if "见" in words]))
    elif name == "wait":
        time.sleep(60)
    elif name == "die":
        sys.exit(3)
    else:
        say(id=id, error="unknown")
)";

class HearingCore : public FakeCore {
public:
    QStringList heard;
    QByteArray sound = QByteArray(32'000, '\0');

    QCoro::Task<QByteArray> hear(QString song, CancelToken token) override
    {
        heard.append(song);
        throwIfCancelled(token);
        // qcoro would move it out
        co_return QByteArray(sound);
    }
};

struct Rig {
    QTemporaryDir directory;
    Settings settings{directory.filePath(u"swiftify.conf"_s)};
    ErrorCenter errors{nullptr};
    MemoryCredentialStore credentials;
    QNetworkAccessManager network;
    HearingCore core;
    SpotifySession session{&core, &credentials, &network, &errors};
    PlaybackController player{&core, &session, &settings, &errors};
    AiHelper helper;
    AiModels models;
    LyricsTools tools;
    QObject view;

    Rig()
        : helper(writeHelper())
        , models(&settings, withModels())
        , tools(&player, &core, &settings, &models, &helper, directory.filePath(u"translations"_s))
    {
        tools.setAppLanguage(u"en"_s);
        tools.setViewed(&view, true);
    }

    QString writeHelper() const
    {
        const QString path = directory.filePath(u"helper"_s);
        QFile file(path);
        if (!file.open(QIODevice::WriteOnly)) return {};
        file.write(kHelper);
        file.close();
        file.setPermissions(QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
        return path;
    }

    /// every model there is, in name and size
    QString withModels()
    {
        const QString path = directory.filePath(u"models"_s);
        QDir().mkpath(path);
        Settings none(directory.filePath(u"none.conf"_s));
        const AiModels absent(&none, path);
        for (auto *model : absent.translation() + QList{absent.ear()}) {
            QFile file(model->path());
            if (file.open(QIODevice::WriteOnly)) file.resize(qint64(model->size()));
        }
        return path;
    }

    Song song(const QString &name, const QByteArray &lrc) const
    {
        Song song;
        song.name = name;
        song.artists = u"Artist"_s;
        song.uri = QUrl::fromLocalFile(directory.filePath(name + u".flac"_s)).toString();
        song.durationMs = 8'000;
        QFile file(directory.filePath(name + u".lrc"_s));
        if (file.open(QIODevice::WriteOnly)) file.write(lrc);
        return song;
    }

    void play(const Song &song)
    {
        player.play(song, {song});
        std::shared_ptr<PendingCall> call;
        (void)QTest::qWaitFor([&] { return (call = core.take(u"playFile"_s)) != nullptr; });
        QVERIFY(call);
        call->succeed();
        QTRY_VERIFY(player.hasLyrics());
    }

    QStringList translations() const
    {
        QStringList shown;
        for (int row = 0; row < player.lyrics()->rowCount(); ++row) {
            shown.append(player.lyrics()->data(player.lyrics()->index(row), LyricsModel::TranslationRole).toString());
        }
        return shown;
    }
    QVariant shown(int row, LyricsModel::Role role) const
    {
        return player.lyrics()->data(player.lyrics()->index(row), role);
    }
};

} // namespace

class AiTest : public QObject {
    Q_OBJECT

private slots:
    void initTestCase()
    {
        if (QStandardPaths::findExecutable(u"python3"_s).isEmpty()) QSKIP("python3 plays the helper's part");
        QVERIFY(m_data.isValid());
        qputenv("XDG_DATA_HOME", QFile::encodeName(m_data.path()));
    }

    void languageIsToldByItsLetters_data()
    {
        QTest::addColumn<QStringList>("lines");
        QTest::addColumn<QString>("language");
        QTest::newRow("none") << QStringList{u""_s, u"♪"_s} << QString();
        QTest::newRow("japanese") << QStringList{u"静かな夜に"_s, u"Dancing in the moonlight"_s} << u"ja"_s;
        QTest::newRow("english with a japanese word")
            << QStringList{u"You and I, the night is young"_s, u"Dancing in the moonlight and I love it"_s, u"さよなら"_s} << u"en"_s;
        QTest::newRow("chinese") << QStringList{u"我爱你"_s} << u"zh"_s;
        QTest::newRow("korean") << QStringList{u"사랑해 baby"_s} << u"ko"_s;
        QTest::newRow("russian") << QStringList{u"Я люблю тебя"_s} << u"ru"_s;
        QTest::newRow("german") << QStringList{u"Ich liebe dich und du nicht"_s} << u"de"_s;
        QTest::newRow("spanish") << QStringList{u"Yo que te quiero y tu"_s} << u"es"_s;
        QTest::newRow("unknown") << QStringList{u"la la la la la"_s} << QString();
    }
    void languageIsToldByItsLetters()
    {
        QFETCH(QStringList, lines);
        QTEST(LyricsTools::languageOf(lines), "language");
    }

    void timesAreSetIntoTheLines()
    {
        Lyrics lyrics;
        for (const auto &words : {u"one"_s, u"♪"_s, u"two"_s}) {
            LyricLine line;
            line.words = words;
            lyrics.lines.append(line);
        }
        lyrics.lines[2].startTimeMs = 4000;
        lyrics.lines[2].background = u"ooh"_s;
        lyrics.lines[2].backgroundTimings = {LyricWord{4100, 4300, 0, 3}};
        const auto result = QJsonDocument::fromJson(R"({"lines":[
            {"start":1000,"end":2000,"words":[{"at":0,"length":3,"start":1000,"end":2000}]},
            {"start":5000,"end":6000,"words":[{"at":0,"length":3,"start":5000,"end":6000}]}]})").object();
        const auto timed = LyricsTools::timed(lyrics, {0, 2}, result, 7000, false);
        QVERIFY(timed);
        QVERIFY(timed->lyrics.synchronized);
        const auto &lines = timed->lyrics.lines;
        QCOMPARE(lines.size(), 2);
        QCOMPARE(lines.first().words, u"one"_s);
        QCOMPARE(lines.first().startTimeMs, 1000u);
        QCOMPARE(lines.first().timings.size(), 1);
        // the backing vocals keep their place by the line
        QCOMPARE(lines.last().backgroundTimings.first().startTimeMs, 5100u);

        // what doesn't fit the lines is refused
        QVERIFY(!LyricsTools::timed(lyrics, {0}, result, 7000, false));
        QVERIFY(!LyricsTools::timed(lyrics, {0, 9}, result, 7000, false));
        lyrics.lines[2].words = u"x"_s;
        QVERIFY(!LyricsTools::timed(lyrics, {0, 2}, result, 7000, false));
    }

    void timesThatAreThereAreOnlyPutRight()
    {
        Lyrics lyrics;
        lyrics.synchronized = true;
        for (const quint32 start : {1000u, 2000u, 3000u}) {
            LyricLine line;
            line.startTimeMs = start;
            line.endTimeMs = start + 900;
            line.hasKnownEnd = true;
            line.words = u"one two"_s;
            lyrics.lines.append(line);
        }
        // only the second is timed by the word
        lyrics.lines[1].timings = {LyricWord{2000, 2400, 0, 3}, LyricWord{2400, 2900, 4, 3}};
        const auto result = QJsonDocument::fromJson(R"({"anchored":true,"offset":200,"lines":[
            {"start":1210,"end":2000,"words":[{"at":0,"length":7,"start":1210,"end":2000}]},
            {"start":2500,"end":3000,"words":[{"at":0,"length":7,"start":2500,"end":3000}]},
            {"start":3200,"end":4000,"words":[]}]})").object();
        const auto timed = LyricsTools::timed(lyrics, {0, 1, 2}, result, 5000, true);
        QVERIFY(timed);
        QVERIFY(timed->isAnyBetter());
        QCOMPARE(timed->byMs, 200);
        QCOMPARE(timed->moved, 1);
        QCOMPARE(timed->worded, 1);
        const auto &lines = timed->lyrics.lines;
        QCOMPARE(lines.at(0).timings.size(), 1);
        // the words it has go with the line
        QCOMPARE(lines.at(1).timings.size(), 2);
        QCOMPARE(lines.at(1).timings.at(1).startTimeMs, 2900u);
        QCOMPARE(lines.at(1).endTimeMs, 3400u);
        // one that wasn't made out is only moved with the rest
        QCOMPARE(lines.at(2).startTimeMs, 3200u);
        QVERIFY(lines.at(2).timings.isEmpty());

        // a song whose lyrics are right is left alone
        lyrics.lines.resize(1);
        const auto same = QJsonDocument::fromJson(R"({"anchored":true,"offset":20,"lines":[
            {"start":1040,"end":2000,"words":[]}]})").object();
        QVERIFY(!LyricsTools::timed(lyrics, {0}, same, 5000, true)->isAnyBetter());
    }

    void modelsAreTheOnesOnDisk()
    {
        Rig rig;
        QVERIFY(rig.models.translation().first()->isReady());
        QCOMPARE(rig.models.translator(), rig.models.translation().first());
        rig.models.choose(rig.models.translation().at(1));
        QCOMPARE(rig.models.translator(), rig.models.translation().at(1));
        // without the one chosen, the other does
        rig.models.translation().at(1)->remove();
        QCOMPARE(rig.models.translation().at(1)->state(), AiModel::Absent);
        QVERIFY(!QFileInfo::exists(rig.models.translation().at(1)->path()));
        QCOMPARE(rig.models.translator(), rig.models.translation().first());
        rig.models.translation().first()->remove();
        QCOMPARE(rig.models.translator(), nullptr);
        // a file of another size is not the model
        QFile part(rig.models.ear()->path());
        QVERIFY(part.resize(10));
        QCOMPARE(AiModels(&rig.settings, rig.models.directory()).ear()->state(), AiModel::Absent);
    }

    void helperIsStoppedAndStartedAgain()
    {
        Rig rig;
        const auto run = [&](const QString &job, CancelToken token, QString *end) -> QCoro::Task<> {
            try {
                co_await rig.helper.run({{u"job"_s, job}}, {}, token);
                *end = u"done"_s;
            } catch (const Cancelled &) {
                *end = u"cancelled"_s;
            } catch (const AiError &error) {
                *end = error.reason();
            }
        };
        TaskSlot slot;
        QString waited, next, died, after;
        detach(run(u"wait"_s, slot.renew(), &waited));
        QTRY_VERIFY(rig.helper.isRunning());
        detach(run(u"readings"_s, std::make_shared<Cancellation>(), &next));
        slot.cancel();
        QTRY_COMPARE(waited, u"cancelled"_s);
        QTRY_COMPARE(next, u"done"_s);
        detach(run(u"die"_s, std::make_shared<Cancellation>(), &died));
        QTRY_COMPARE(died, u"helper"_s);
        detach(run(u"readings"_s, std::make_shared<Cancellation>(), &after));
        QTRY_COMPARE(after, u"done"_s);
    }

    void lyricsAreTranslatedOnceAndRemembered()
    {
        Rig rig;
        rig.tools.setTranslationLanguage(u"de"_s);
        rig.tools.setShowsTranslation(true);
        const Song song = rig.song(u"English"_s, "[00:01.00]You and I\n[00:02.00]the night is young\n");
        rig.play(song);
        QTRY_COMPARE(rig.translations(), (QStringList{u"de:You and I"_s, u"de:the night is young"_s}));
        QTRY_COMPARE(rig.tools.job(), LyricsTools::None);
        QCOMPARE(rig.tools.error(), QString());

        rig.tools.setShowsTranslation(false);
        QCOMPARE(rig.translations(), (QStringList{QString(), QString()}));
        // from what was kept, with no helper to ask
        rig.tools.setViewed(&rig.view, false);
        rig.tools.setShowsTranslation(true);
        QCOMPARE(rig.translations(), (QStringList{u"de:You and I"_s, u"de:the night is young"_s}));
        // into the language they are in, there is nothing to do
        rig.tools.setTranslationLanguage(u"en"_s);
        QVERIFY(rig.tools.isAlreadyTranslated());
        QCOMPARE(rig.translations(), (QStringList{QString(), QString()}));
    }

    void nothingIsDoneUnseen()
    {
        Rig rig;
        rig.tools.setViewed(&rig.view, false);
        rig.tools.setTranslationLanguage(u"de"_s);
        rig.tools.setShowsTranslation(true);
        rig.tools.setReading(LyricsTools::Furigana);
        rig.play(rig.song(u"Unseen"_s, "[00:01.00]静かな夜に\n"));
        QTest::qWait(50);
        QVERIFY(!rig.helper.isRunning());
        rig.tools.setViewed(&rig.view, true);
        QTRY_COMPARE(rig.translations(), QStringList{u"de:静かな夜に"_s});
        QTRY_COMPARE(rig.shown(0, LyricsModel::RomajiRole).toString(), u"r:静かな夜に"_s);
        QCOMPARE(rig.shown(0, LyricsModel::RubyRole).toList(), (QVariantList{0, 1, u"k"_s}));
    }

    void aModelThatFailsIsSaidSoOnce()
    {
        Rig rig;
        rig.tools.setTranslationLanguage(u"de"_s);
        rig.tools.setShowsTranslation(true);
        rig.play(rig.song(u"Bad"_s, "[00:01.00]bad\n"));
        QTRY_VERIFY(!rig.tools.error().isEmpty());
        rig.tools.dismiss();
        rig.tools.setViewed(&rig.view, false);
        rig.tools.setViewed(&rig.view, true);
        QTest::qWait(50);
        QCOMPARE(rig.tools.job(), LyricsTools::None);
        QCOMPARE(rig.tools.error(), QString());
    }

    void newTimingIsTriedOutKeptAndTakenBack()
    {
        Rig rig;
        const Song song = rig.song(u"Timed"_s, "[00:03.00]静かな夜に\n[00:06.00]星が降る\n");
        rig.play(song);
        rig.player.setLyricsDelayMs(300);
        QCOMPARE(rig.tools.ear(), rig.models.ear());
        const auto start = [&] { return rig.player.shownLyrics()->lines.first().startTimeMs; };

        rig.tools.timeLyrics();
        QTRY_VERIFY(rig.tools.isPreviewing());
        QCOMPARE(rig.core.heard, QStringList{song.localPath()});
        QCOMPARE(start(), 500u);
        QCOMPARE(rig.player.lyricsDelayMs(), 0);
        rig.tools.discard();
        QVERIFY(!rig.tools.isPreviewing());
        QCOMPARE(start(), 3000u);
        QCOMPARE(rig.player.lyricsDelayMs(), 300);

        rig.tools.timeLyrics();
        QTRY_VERIFY(rig.tools.isPreviewing());
        rig.tools.keep();
        QVERIFY(!rig.tools.isPreviewing());
        QCOMPARE(start(), 500u);
        QCOMPARE(rig.player.lyricsDelayMs(), 0);
        QVERIFY(rig.tools.canUndo());
        rig.tools.undo();
        QCOMPARE(start(), 3000u);
        QCOMPARE(rig.player.lyricsDelayMs(), 300);
        QVERIFY(!rig.tools.canUndo());
    }

    void lyricsAreEditedByHand()
    {
        Rig rig;
        LyricsEditor editor(&rig.player, &rig.tools);
        const Song song = rig.song(u"Edited"_s, "[00:03.00]静かな夜に\n[00:04.00]星が降る\n[00:06.00]<00:06.00>ひとつ<00:06.50> ふたつ<00:07.00>\n");
        rig.play(song);
        rig.player.setLyricsDelayMs(200);
        const auto shown = [&] {
            QStringList lines;
            for (const auto &line : rig.player.shownLyrics()->lines) {
                if (!line.rest) lines.append(u"%1 %2"_s.arg(line.startTimeMs).arg(line.words));
            }
            return lines.join(u" / ");
        };
        const auto time = [&](int row) { return editor.data(editor.index(row), LyricsEditor::TimeRole).toInt(); };
        const QString before = shown();

        QCOMPARE(editor.begin(int(rig.player.shownLyrics()->lines.size()) - 1), 2);
        QVERIFY(editor.isPlaying());
        QVERIFY(!editor.isChanged());
        QCOMPARE(editor.count(), 3);
        QCOMPARE(editor.untimed(), 0);
        QCOMPARE(editor.rowAt(5000), 1);
        QCOMPARE(editor.rowAt(1000), -1);

        // a line moves with the times of its words, and loses them with its words
        editor.nudge(2, 250);
        QCOMPARE(editor.result().lines.at(2).timings.at(1).startTimeMs, 6750u);
        editor.setWords(2, u"みっつ"_s);
        QVERIFY(editor.result().lines.at(2).timings.isEmpty());
        // one above another that is sung later is marked, and one with no time
        // of its own goes between its neighbours
        editor.setTime(0, 4500);
        QVERIFY(editor.data(editor.index(1), LyricsEditor::EarlyRole).toBool());
        editor.setTime(0, 2000);
        QVERIFY(!editor.data(editor.index(1), LyricsEditor::EarlyRole).toBool());
        editor.insertAfter(0);
        editor.setWords(1, u"空から"_s);
        QCOMPARE(editor.untimed(), 1);
        QCOMPARE(editor.result().lines.at(1).startTimeMs, 3000u);
        QVERIFY(editor.save());
        QCOMPARE(shown(), u"2000 静かな夜に / 3000 空から / 4000 星が降る / 6250 みっつ"_s);
        // the song keeps how late its lyrics are shown, and they can be taken back
        QCOMPARE(rig.player.lyricsDelayMs(), 200);
        QVERIFY(rig.tools.canUndo());
        rig.tools.undo();
        QCOMPARE(shown(), before);

        // as text, what stays as it was keeps its time
        editor.begin();
        editor.setText(u"はじめに\n静かな夜に\n\n  星の降る \nひとつ ふたつ\nおしまい"_s);
        QCOMPARE(editor.count(), 5);
        QCOMPARE(time(0), -1);
        QCOMPARE(time(1), 3000);
        QCOMPARE(time(2), 4000);
        QCOMPARE(time(3), 6000);
        QCOMPARE(time(4), -1);
        QCOMPARE(editor.result().lines.at(3).timings.size(), 2);
        QCOMPARE(editor.result().lines.at(0).startTimeMs, 1500u);
        QCOMPARE(editor.result().lines.at(4).startTimeMs, 9000u);
        // and an lrc's brings its own
        editor.setText(u"[00:01.50]いち\n[00:02.50]に"_s);
        QCOMPARE(time(1), 2500);
        // with no times at all, they are read as they are
        editor.clearTimes();
        QVERIFY(!editor.result().synchronized);
        QVERIFY(editor.save());
        QVERIFY(!rig.player.lyricsSynchronized());
        QCOMPARE(rig.player.shownLyrics()->lines.at(1).words, u"に"_s);

        // another song playing, the first one's are still saved
        const Song other = rig.song(u"Other"_s, "[00:01.00]ほかの歌\n");
        rig.play(other);
        QTRY_COMPARE(rig.player.shownLyrics()->lines.first().words, u"ほかの歌"_s);
        QVERIFY(!editor.isPlaying());
        editor.setTime(0, 1000);
        QVERIFY(editor.save());
        QCOMPARE(rig.player.shownLyrics()->lines.first().words, u"ほかの歌"_s);
        rig.play(song);
        QTRY_COMPARE(shown(), u"1000 いち / 4000 に"_s);
    }

    void anotherSongLeavesWhatWasTriedOut()
    {
        Rig rig;
        const Song first = rig.song(u"Left"_s, "[00:03.00]静かな夜に\n");
        const Song second = rig.song(u"Right"_s, "[00:04.00]星が降る\n");
        rig.play(first);
        rig.player.setLyricsDelayMs(300);
        rig.tools.timeLyrics();
        QTRY_VERIFY(rig.tools.isPreviewing());
        rig.play(second);
        QTRY_COMPARE(rig.player.shownLyrics()->lines.first().startTimeMs, 4000u);
        QVERIFY(!rig.tools.isPreviewing());
        QCOMPARE(rig.player.lyricsDelayMs(), 0);
        rig.play(first);
        QTRY_COMPARE(rig.player.shownLyrics()->lines.first().startTimeMs, 3000u);
        QCOMPARE(rig.player.lyricsDelayMs(), 300);
    }

    void lyricsThatAreRightAreLeftAlone()
    {
        Rig rig;
        rig.play(rig.song(u"Right"_s, "[00:03.00]right\n"));
        rig.tools.timeLyrics();
        QTRY_VERIFY(!rig.tools.outcome().isEmpty());
        QVERIFY(!rig.tools.isPreviewing());
        QCOMPARE(rig.player.shownLyrics()->lines.first().startTimeMs, 3000u);
    }

    void timesOfAnotherSongAreNotCorrected()
    {
        Rig rig;
        rig.play(rig.song(u"Elsewhere"_s, "[00:03.00]elsewhere\n[00:06.00]two\n"));
        rig.tools.timeLyrics();
        QTRY_VERIFY(!rig.tools.error().isEmpty());
        QVERIFY(!rig.tools.isPreviewing());
        // but the lyrics can be timed without them
        rig.tools.timeAnew();
        QTRY_VERIFY(rig.tools.isPreviewing());
        QCOMPARE(rig.player.shownLyrics()->lines.first().startTimeMs, 500u);
    }

    void aSongThatCannotBeHeardIsSaidSo()
    {
        Rig rig;
        rig.core.sound.clear();
        rig.play(rig.song(u"Silent"_s, "[00:03.00]静かな夜に\n"));
        rig.tools.timeLyrics();
        QTRY_VERIFY(!rig.tools.error().isEmpty());
        QCOMPARE(rig.tools.job(), LyricsTools::None);
        QVERIFY(!rig.tools.isPreviewing());
    }

    void spellingIsCorrectedAndTakenBack()
    {
        Rig rig;
        rig.play(rig.song(u"Spelled"_s, "[00:01.00]なに见てはねる\n[00:02.00]月\n[00:03.00]なに见てはねる\n"));
        rig.tools.checkSpelling();
        QTRY_COMPARE(rig.tools.correctionCount(), 2);
        // sung twice, shown once
        QCOMPARE(rig.tools.corrections().size(), 1);
        rig.tools.applyCorrections();
        QCOMPARE(rig.player.shownLyrics()->lines.first().words, u"なに見てはねる"_s);
        QCOMPARE(rig.player.shownLyrics()->lines.at(2).words, u"なに見てはねる"_s);
        QCOMPARE(rig.tools.correctionCount(), 0);
        rig.tools.undo();
        QCOMPARE(rig.player.shownLyrics()->lines.first().words, u"なに见てはねる"_s);
    }

private:
    QTemporaryDir m_data;
};

QTEST_GUILESS_MAIN(AiTest)
#include "tst_ai.moc"
