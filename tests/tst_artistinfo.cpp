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

#include "app/Settings.h"
#include "artwork/ArtworkCache.h"
#include "library/ArtistInfo.h"
#include "ArtistInfoFixtures.h"

#include <QElapsedTimer>
#include <QJsonArray>
#include <QJsonDocument>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace swiftify;

namespace {

QJsonObject json(const char *text)
{
    QJsonParseError error;
    const QJsonDocument document = QJsonDocument::fromJson(QByteArray(text), &error);
    if (error.error != QJsonParseError::NoError) qFatal("bad fixture: %s", qPrintable(error.errorString()));
    return document.object();
}

/// every request is counted and sent nowhere, so a test can tell whether
/// Wikimedia would have been asked
class CountingNetwork : public QNetworkAccessManager {
public:
    int requests = 0;
    QList<QUrl> urls;

protected:
    QNetworkReply *createRequest(Operation operation, const QNetworkRequest &request, QIODevice *data) override
    {
        ++requests;
        urls.append(request.url());
        QNetworkRequest nowhere(request);
        nowhere.setUrl(QUrl(QStringLiteral("http://127.0.0.1:9/")));
        return QNetworkAccessManager::createRequest(operation, nowhere, data);
    }
};





} // namespace

class ArtistInfoTest : public QObject {
    Q_OBJECT

private slots:
    void wikidataTimesKeepTheirPrecision();
    void anArtistIsChosenByNameOnlyWhenOneHasIt();
    void anItemIsReadIntoFacts();
    void commonsFilesComeWithTheirCredit();
    void keptFactsAreCheckedWhenRead();
    void wikimediaIsAskedOnlyWhenTurnedOn();
    void theLiveServicesAnswerAsExpected();
};

void ArtistInfoTest::wikidataTimesKeepTheirPrecision()
{
    const QLocale locale(QLocale::English, QLocale::UnitedStates);
    QCOMPARE(artistinfo::formatTime(json(R"({"time": "+2000-00-00T00:00:00Z", "precision": 9})"), locale),
             QStringLiteral("2000"));
    QCOMPARE(artistinfo::formatTime(json(R"({"time": "+1983-05-04T00:00:00Z", "precision": 11})"), locale),
             locale.toString(QDate(1983, 5, 4), QLocale::ShortFormat));
    // a century, or no time at all, says nothing worth showing
    QCOMPARE(artistinfo::formatTime(json(R"({"time": "+1900-00-00T00:00:00Z", "precision": 7})"), locale), QString());
    QCOMPARE(artistinfo::formatTime(json(R"({"time": "yesterday"})"), locale), QString());
}

// a name finds the artist only when one music artist has it
void ArtistInfoTest::anArtistIsChosenByNameOnlyWhenOneHasIt()
{
    const QJsonObject one = json(kOneNamed);
    // width and case aside
    QCOMPARE(artistinfo::chooseArtist(QStringLiteral("ＹＯＡＳＯＢＩ"), one), QStringLiteral("Q1"));
    QCOMPARE(artistinfo::chooseArtist(QStringLiteral("yoasobi"), one), QStringLiteral("Q1"));
    const QJsonObject two = json(kTwoNamed);
    QCOMPARE(artistinfo::chooseArtist(QStringLiteral("Perfume"), two), QString());
    // of several, one written up in many more Wikipedias than the others
    QJsonObject famous = two;
    QJsonObject sitelinks;
    for (int wiki = 0; wiki < 40; ++wiki) sitelinks.insert(QStringLiteral("wiki%1").arg(wiki), QJsonObject {});
    QJsonObject first = famous.value(QStringLiteral("Q10")).toObject();
    first.insert(QStringLiteral("sitelinks"), sitelinks);
    famous.insert(QStringLiteral("Q10"), first);
    QCOMPARE(artistinfo::chooseArtist(QStringLiteral("Perfume"), famous), QStringLiteral("Q10"));
    QCOMPARE(artistinfo::chooseArtist(QStringLiteral("Nobody"), two), QString());
    // only item ids, whatever the search let through
    QCOMPARE(artistinfo::chooseArtist(QStringLiteral("x"), json(R"({"P5": {"labels": {"en": {"value": "x"}}}})")), QString());
}

void ArtistInfoTest::anItemIsReadIntoFacts()
{
    const ArtistFacts facts = artistinfo::readEntity(json(kEntity), json(kLabels), QStringLiteral("ja"));
    QCOMPARE(facts.item, QStringLiteral("Q26897"));
    QCOMPARE(facts.description, QStringLiteral("Japanese electropop girl group"));
    QVERIFY(facts.group);
    QCOMPARE(facts.born, QStringLiteral("2000"));
    QCOMPARE(facts.origin, QStringLiteral("広島市"));
    // the deprecated genre is passed over, the rest named in English
    // where there is no Japanese
    QCOMPARE(facts.genres, (QStringList {QStringLiteral("electropop"), QStringLiteral("J-POP")}));
    QCOMPARE(facts.website, QUrl(QStringLiteral("https://www.perfume-web.jp/")));
    QCOMPARE(facts.musicBrainzId, QStringLiteral("dab5a2e1-9c4b-4d46-b2b1-8c3b6c1fbe86"));
    QCOMPARE(facts.logo.name, QStringLiteral("Perfume logo.svg"));
    // "some value" names no file
    QVERIFY(facts.signature.name.isEmpty());
}

void ArtistInfoTest::commonsFilesComeWithTheirCredit()
{
    ArtistFacts facts;
    facts.logo.name = QStringLiteral("Perfume_logo.svg");
    facts.signature.name = QStringLiteral("Signature.svg");
    facts.image.name = QStringLiteral("Elsewhere.jpg");
    artistinfo::readCommons(json(kCommons), facts);
    // where Commons now serves thumbnails, without its campaign tags
    QCOMPARE(facts.logo.url, QUrl(QStringLiteral("https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/Perfume_logo.svg/960px-Perfume_logo.svg.png")));
    QCOMPARE(facts.logo.page, QUrl(QStringLiteral("https://commons.wikimedia.org/wiki/File:Perfume_logo.svg")));
    QCOMPARE(facts.logo.credit, QStringLiteral("Some Designer · Public domain"));
    // a picture from anywhere but Commons, or none at all, is left out
    QVERIFY(facts.signature.url.isEmpty());
    QVERIFY(facts.signature.name.isEmpty());
    QVERIFY(facts.image.url.isEmpty());
}

void ArtistInfoTest::keptFactsAreCheckedWhenRead()
{
    ArtistFacts facts = artistinfo::readEntity(json(kEntity), json(kLabels), QStringLiteral("en"));
    facts.summary = QStringLiteral("Perfume is a Japanese pop girl group.");
    facts.article = QUrl(QStringLiteral("https://en.wikipedia.org/wiki/Perfume_(Japanese_band)"));
    facts.logo.url = QUrl(QStringLiteral("https://upload.wikimedia.org/x.png"));
    const ArtistFacts again = ArtistFacts::fromJson(facts.toJson());
    QCOMPARE(again.toJson(), facts.toJson());

    QJsonObject tampered = facts.toJson();
    tampered.insert(QStringLiteral("article"), QStringLiteral("https://evil.example/wiki"));
    tampered.insert(QStringLiteral("logo"), QJsonObject {{QStringLiteral("url"), QStringLiteral("https://evil.example/x.png")}});
    tampered.insert(QStringLiteral("musicBrainz"), QStringLiteral("../../etc"));
    const ArtistFacts cleaned = ArtistFacts::fromJson(tampered);
    QVERIFY(cleaned.article.isEmpty());
    QVERIFY(cleaned.logo.url.isEmpty());
    QVERIFY(cleaned.musicBrainzId.isEmpty());
    QVERIFY(ArtistFacts::fromJson({{QStringLiteral("item"), QStringLiteral("not an item")}}).item.isEmpty());
}

// nothing is asked of Wikimedia until the user turns it on; what was
// found before is shown again without asking
void ArtistInfoTest::wikimediaIsAskedOnlyWhenTurnedOn()
{
    QTemporaryDir directory;
    Settings settings(directory.filePath(QStringLiteral("swiftify.conf")));
    CountingNetwork network;
    ArtistInfo info(&settings, &network, directory.filePath(QStringLiteral("artist-info")));
    Artist artist;
    artist.id = QStringLiteral("UCaaaaaaaaaaaaaaaaaaaaaa");
    artist.name = QStringLiteral("Perfume");

    info.lookUp(artist);
    QVERIFY(!info.isLoading());
    QCOMPARE(network.requests, 0);
    QVERIFY(!ArtworkCache::allowsRemote(QUrl(QStringLiteral("https://upload.wikimedia.org/a.png")),
                                        ArtworkCache::Remote::YouTube));

    ArtistFacts known = artistinfo::readEntity(json(kEntity), json(kLabels), QStringLiteral("en"));
    info.keep(artist.id, QStringLiteral("en"), known);
    settings.setArtistInfo(true);
    QVERIFY(ArtworkCache::allowsRemote(QUrl(QStringLiteral("https://upload.wikimedia.org/a.png")),
                                       ArtworkCache::Remote::YouTube));
    info.lookUp(artist);
    QVERIFY(info.isFound());
    QCOMPARE(info.artistId(), artist.id);
    QVERIFY(info.facts().contains(QStringLiteral("2000")));
    QCOMPARE(info.wikidataUrl(), QUrl(QStringLiteral("https://www.wikidata.org/wiki/Q26897")));
    QCOMPARE(network.requests, 0);

    // another artist is asked for by its channel, and an unreachable
    // Wikimedia leaves the section empty rather than stuck loading
    Artist other = artist;
    other.id = QStringLiteral("UCbbbbbbbbbbbbbbbbbbbbbb");
    info.lookUp(other);
    QVERIFY(info.isLoading());
    QTRY_VERIFY(!info.isLoading());
    QVERIFY(!info.isFound());
    QVERIFY(network.requests >= 1);
    QVERIFY(network.urls.first().query(QUrl::FullyDecoded).contains(QStringLiteral("haswbstatement:P2397=UCbbbbbbbbbbbbbbbbbbbbbb")));
    // nothing about the listener goes with it
    QVERIFY(!network.urls.first().query().contains(QStringLiteral("swiftify.conf")));

    settings.setArtistInfo(false);
    QVERIFY(!info.isFound());
    QVERIFY(!ArtworkCache::allowsRemote(QUrl(QStringLiteral("https://upload.wikimedia.org/a.png")),
                                        ArtworkCache::Remote::YouTube));
    info.clearCache();
    QVERIFY(!info.cached(artist.id, QStringLiteral("en")));
}

// against Wikimedia itself, when asked for: SWIFTIFY_LIVE_WIKIMEDIA=1. an
// artist found by its YouTube channel, and one by name with a signature
void ArtistInfoTest::theLiveServicesAnswerAsExpected()
{
    if (!qEnvironmentVariableIsSet("SWIFTIFY_LIVE_WIKIMEDIA")) QSKIP("set SWIFTIFY_LIVE_WIKIMEDIA=1 to ask Wikimedia");
    QTemporaryDir directory;
    Settings settings(directory.filePath(QStringLiteral("swiftify.conf")));
    settings.setArtistInfo(true);
    QNetworkAccessManager network;
    ArtistInfo info(&settings, &network, directory.filePath(QStringLiteral("artist-info")));
    info.setLanguage(QStringLiteral("ja"));

    Artist channel;
    channel.id = QStringLiteral("UCvpredjG93ifbCP1Y77JyFA");
    channel.name = QStringLiteral("YOASOBI");
    QElapsedTimer timer;
    timer.start();
    info.lookUp(channel);
    QTRY_VERIFY_WITH_TIMEOUT(!info.isLoading(), 30'000);
    qInfo() << "by channel:" << timer.elapsed() << "ms" << info.wikidataUrl() << info.facts();
    QCOMPARE(info.wikidataUrl(), QUrl(QStringLiteral("https://www.wikidata.org/wiki/Q95688943")));
    QVERIFY(!info.summary().isEmpty());
    QCOMPARE(info.articleUrl().host(), QStringLiteral("ja.wikipedia.org"));

    Artist named;
    named.id = QStringLiteral("local:michael-jackson");
    named.name = QStringLiteral("Michael Jackson");
    timer.restart();
    info.lookUp(named);
    QTRY_VERIFY_WITH_TIMEOUT(!info.isLoading(), 30'000);
    qInfo() << "by name:" << timer.elapsed() << "ms" << info.wikidataUrl() << info.signatureUrl() << info.signatureCredit();
    QCOMPARE(info.wikidataUrl(), QUrl(QStringLiteral("https://www.wikidata.org/wiki/Q2831")));
    QVERIFY(ArtworkCache::isWikimediaHost(info.signatureUrl().host()));
    QVERIFY(!info.signatureCredit().isEmpty());

    // the second time comes from the disk
    info.clear();
    timer.restart();
    info.lookUp(named);
    QVERIFY(info.isFound());
    qInfo() << "from the cache:" << timer.elapsed() << "ms";
}

QTEST_MAIN(ArtistInfoTest)
#include "tst_artistinfo.moc"
