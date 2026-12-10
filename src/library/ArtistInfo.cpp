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

#include "library/ArtistInfo.h"

#include "app/Settings.h"
#include "artwork/ArtworkCache.h"
#include "core/BoundedRead.h"
#include "network/BoundedReply.h"

#include <QCoroNetworkReply>
#include <QCryptographicHash>
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QJSEngine>
#include <QJsonArray>
#include <QJsonDocument>
#include <QLocale>
#include <QLoggingCategory>
#include <QNetworkAccessManager>
#include <QNetworkRequest>
#include <QPointer>
#include <QRegularExpression>
#include <QSaveFile>
#include <QScopeGuard>
#include <QTextDocumentFragment>
#include <QUrlQuery>

#include <algorithm>

namespace swiftify {

Q_LOGGING_CATEGORY(lcArtistInfo, "swiftify.artistinfo")

namespace {

ArtistInfo *s_instance = nullptr;

/// Wikimedia asks every client to say what it is and where it lives
constexpr auto kUserAgent = "Swiftify/" SWIFTIFY_VERSION " (https://github.com/swiftify-org/swiftify) Qt";
constexpr qint64 kMaxReplyBytes = 4 * 1024 * 1024;
constexpr qint64 kFoundDays = 30;
constexpr qint64 kMissedDays = 7;
constexpr int kSummaryCharacters = 2'400;
constexpr int kCreditCharacters = 240;

QString key(const char *name)
{
    return QString::fromLatin1(name);
}

/// a name as people mean it: width, case and spacing aside
QString folded(const QString &text)
{
    return text.normalized(QString::NormalizationForm_KC).toCaseFolded().simplified();
}

QString plain(const QString &html, int limit)
{
    return QTextDocumentFragment::fromHtml(html).toPlainText().simplified().left(limit);
}

/// a claim's first value of a kind, for the item or string it holds
QJsonValue firstValue(const QJsonObject &claims, const char *property)
{
    for (const QJsonValue &claim : claims.value(key(property)).toArray()) {
        const QJsonObject statement = claim.toObject();
        if (statement.value(key("rank")).toString() == QLatin1StringView("deprecated")) continue;
        const QJsonObject snak = statement.value(key("mainsnak")).toObject();
        if (snak.value(key("snaktype")).toString() != QLatin1StringView("value")) continue;
        return snak.value(key("datavalue")).toObject().value(key("value"));
    }
    return {};
}

QStringList itemValues(const QJsonObject &claims, const char *property, int limit)
{
    QStringList items;
    for (const QJsonValue &claim : claims.value(key(property)).toArray()) {
        const QJsonObject statement = claim.toObject();
        if (statement.value(key("rank")).toString() == QLatin1StringView("deprecated")) continue;
        const QString id = statement.value(key("mainsnak")).toObject().value(key("datavalue")).toObject()
                               .value(key("value")).toObject().value(key("id")).toString();
        if (!id.isEmpty() && !items.contains(id)) items.append(id);
        if (items.size() >= limit) break;
    }
    return items;
}

QString label(const QJsonObject &labels, const QString &item, const QString &language)
{
    const QJsonObject names = labels.value(item).toObject().value(key("labels")).toObject();
    const QString wanted = names.value(language).toObject().value(key("value")).toString();
    return wanted.isEmpty() ? names.value(key("en")).toObject().value(key("value")).toString() : wanted;
}

bool isItemId(const QString &id)
{
    static const QRegularExpression pattern(QStringLiteral("^Q[1-9][0-9]{0,11}$"));
    return pattern.match(id).hasMatch();
}

/// a Commons thumbnail, and only from where Commons keeps them, without
/// the campaign tags Commons adds to the link
QUrl commonsUrl(const QString &text)
{
    QUrl url(text);
    if (url.scheme() != QLatin1StringView("https") || !ArtworkCache::isWikimediaHost(url.host())) return {};
    url.setQuery(QString());
    url.setFragment(QString());
    return url;
}

QUrl pageUrl(const QString &text, const QString &host)
{
    const QUrl url(text);
    return url.scheme() == QLatin1StringView("https") && (url.host() == host || url.host().endsWith(QLatin1Char('.') + host))
        ? url
        : QUrl();
}

QJsonObject fileJson(const CommonsFile &file)
{
    return {{key("name"), file.name}, {key("url"), file.url.toString()}, {key("page"), file.page.toString()},
            {key("credit"), file.credit}};
}

CommonsFile fileFromJson(const QJsonObject &json)
{
    return {json.value(key("name")).toString(), commonsUrl(json.value(key("url")).toString()),
            pageUrl(json.value(key("page")).toString(), QStringLiteral("wikimedia.org")),
            json.value(key("credit")).toString().left(kCreditCharacters)};
}

} // namespace

QJsonObject ArtistFacts::toJson() const
{
    return {{key("item"), item}, {key("description"), description}, {key("summary"), summary},
            {key("article"), article.toString()}, {key("born"), born}, {key("died"), died}, {key("group"), group},
            {key("origin"), origin}, {key("genres"), QJsonArray::fromStringList(genres)},
            {key("website"), website.toString()}, {key("musicBrainz"), musicBrainzId},
            {key("signature"), fileJson(signature)}, {key("logo"), fileJson(logo)}, {key("image"), fileJson(image)}};
}

ArtistFacts ArtistFacts::fromJson(const QJsonObject &json)
{
    ArtistFacts facts;
    facts.item = json.value(key("item")).toString();
    if (!facts.item.isEmpty() && !isItemId(facts.item)) return {};
    facts.description = json.value(key("description")).toString().left(400);
    facts.summary = json.value(key("summary")).toString().left(kSummaryCharacters);
    facts.article = pageUrl(json.value(key("article")).toString(), QStringLiteral("wikipedia.org"));
    facts.born = json.value(key("born")).toString().left(60);
    facts.died = json.value(key("died")).toString().left(60);
    facts.group = json.value(key("group")).toBool();
    facts.origin = json.value(key("origin")).toString().left(120);
    for (const QJsonValue &genre : json.value(key("genres")).toArray()) {
        if (facts.genres.size() < 3) facts.genres.append(genre.toString().left(60));
    }
    const QUrl website(json.value(key("website")).toString());
    if (website.scheme() == QLatin1StringView("https") || website.scheme() == QLatin1StringView("http")) facts.website = website;
    static const QRegularExpression mbid(QStringLiteral("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"));
    const QString musicBrainz = json.value(key("musicBrainz")).toString();
    if (mbid.match(musicBrainz).hasMatch()) facts.musicBrainzId = musicBrainz;
    facts.signature = fileFromJson(json.value(key("signature")).toObject());
    facts.logo = fileFromJson(json.value(key("logo")).toObject());
    facts.image = fileFromJson(json.value(key("image")).toObject());
    return facts;
}

namespace artistinfo {

QString formatTime(const QJsonObject &value, const QLocale &locale)
{
    static const QRegularExpression pattern(QStringLiteral("^\\+(\\d{4})-(\\d{2})-(\\d{2})T"));
    const QRegularExpressionMatch match = pattern.match(value.value(key("time")).toString());
    if (!match.hasMatch()) return {};
    const int precision = value.value(key("precision")).toInt();
    const int year = match.captured(1).toInt();
    if (precision >= 11) {
        const QDate date(year, match.captured(2).toInt(), match.captured(3).toInt());
        if (date.isValid()) return locale.toString(date, QLocale::ShortFormat);
    }
    return precision >= 9 ? QString::number(year) : QString();
}

QString chooseArtist(const QString &name, const QJsonObject &entities)
{
    const QString wanted = folded(name);
    if (wanted.isEmpty()) return {};
    QList<std::pair<QString, qsizetype>> candidates;
    for (auto it = entities.begin(); it != entities.end(); ++it) {
        const QJsonObject entity = it.value().toObject();
        bool named = false;
        for (const QJsonValue &entry : entity.value(key("labels")).toObject()) {
            named = named || folded(entry.toObject().value(key("value")).toString()) == wanted;
        }
        for (const QJsonValue &language : entity.value(key("aliases")).toObject()) {
            for (const QJsonValue &entry : language.toArray()) {
                named = named || folded(entry.toObject().value(key("value")).toString()) == wanted;
            }
        }
        if (!named || !isItemId(it.key())) continue;
        candidates.append({it.key(), entity.value(key("sitelinks")).toObject().size()});
    }
    if (candidates.size() == 1) return candidates.first().first;
    // several share the name: the one far better known, if one is (written
    // up in three times as many Wikipedias, and in ten at least)
    std::sort(candidates.begin(), candidates.end(), [](const auto &a, const auto &b) { return a.second > b.second; });
    if (candidates.size() > 1 && candidates[0].second >= 10 && candidates[0].second >= 3 * candidates[1].second) {
        return candidates[0].first;
    }
    return {};
}

ArtistFacts readEntity(const QJsonObject &entity, const QJsonObject &labels, const QString &language)
{
    ArtistFacts facts;
    facts.item = entity.value(key("id")).toString();
    if (!isItemId(facts.item)) return {};
    const QJsonObject descriptions = entity.value(key("descriptions")).toObject();
    facts.description = descriptions.value(language).toObject().value(key("value")).toString();
    if (facts.description.isEmpty()) {
        facts.description = descriptions.value(key("en")).toObject().value(key("value")).toString();
    }
    facts.description = facts.description.left(400);

    const QJsonObject claims = entity.value(key("claims")).toObject();
    const QLocale locale;
    const QJsonObject birth = firstValue(claims, "P569").toObject();
    facts.group = birth.isEmpty();
    facts.born = formatTime(facts.group ? firstValue(claims, "P571").toObject() : birth, locale);
    facts.died = formatTime(firstValue(claims, facts.group ? "P576" : "P570").toObject(), locale);
    for (const char *property : {"P740", "P19", "P495", "P27"}) {
        const QStringList places = itemValues(claims, property, 1);
        if (!places.isEmpty()) {
            facts.origin = label(labels, places.first(), language).left(120);
            if (!facts.origin.isEmpty()) break;
        }
    }
    for (const QString &genre : itemValues(claims, "P136", 3)) {
        const QString name = label(labels, genre, language);
        if (!name.isEmpty()) facts.genres.append(name.left(60));
    }
    const QUrl website(firstValue(claims, "P856").toString());
    if (website.scheme() == QLatin1StringView("https") || website.scheme() == QLatin1StringView("http")) facts.website = website;
    static const QRegularExpression mbid(QStringLiteral("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"));
    const QString musicBrainz = firstValue(claims, "P434").toString();
    if (mbid.match(musicBrainz).hasMatch()) facts.musicBrainzId = musicBrainz;
    facts.signature.name = firstValue(claims, "P109").toString();
    facts.logo.name = firstValue(claims, "P154").toString();
    facts.image.name = firstValue(claims, "P18").toString();
    return facts;
}

void readCommons(const QJsonObject &reply, ArtistFacts &facts)
{
    // titles come back normalized: "File:" and spaces for underscores
    const auto title = [](const QString &name) { return QStringLiteral("File:") + QString(name).replace(QLatin1Char('_'), QLatin1Char(' ')); };
    for (const QJsonValue &value : reply.value(key("query")).toObject().value(key("pages")).toArray()) {
        const QJsonObject page = value.toObject();
        const QJsonObject info = page.value(key("imageinfo")).toArray().first().toObject();
        const QJsonObject metadata = info.value(key("extmetadata")).toObject();
        const QString author = plain(metadata.value(key("Artist")).toObject().value(key("value")).toString(), 120);
        const QString licence = plain(metadata.value(key("LicenseShortName")).toObject().value(key("value")).toString(), 80);
        CommonsFile found;
        found.url = commonsUrl(info.value(key("thumburl")).toString());
        found.page = pageUrl(info.value(key("descriptionurl")).toString(), QStringLiteral("wikimedia.org"));
        QStringList credit;
        if (!author.isEmpty()) credit.append(author);
        if (!licence.isEmpty()) credit.append(licence);
        found.credit = credit.join(QStringLiteral(" · ")).left(kCreditCharacters);
        for (CommonsFile *file : {&facts.signature, &facts.logo, &facts.image}) {
            if (!file->name.isEmpty() && title(file->name) == page.value(key("title")).toString()) {
                file->url = found.url;
                file->page = found.page;
                file->credit = found.credit;
            }
        }
    }
    // a file Commons could not show is left out rather than shown broken
    for (CommonsFile *file : {&facts.signature, &facts.logo, &facts.image}) {
        if (file->url.isEmpty()) *file = {};
    }
}

} // namespace artistinfo

ArtistInfo::ArtistInfo(Settings *settings, QNetworkAccessManager *network, const QString &cacheDirectory,
                       QObject *parent)
    : QObject(parent)
    , m_settings(settings)
    , m_network(network)
    , m_cacheDirectory(cacheDirectory)
{
    s_instance = this;
    ArtworkCache::allowWikimedia(m_settings->artistInfo());
    connect(m_settings, &Settings::artistInfoChanged, this, [this] {
        ArtworkCache::allowWikimedia(m_settings->artistInfo());
        refresh();
    });
}

ArtistInfo::~ArtistInfo()
{
    m_lookup.cancel();
    if (s_instance == this) s_instance = nullptr;
}

ArtistInfo *ArtistInfo::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

void ArtistInfo::setLanguage(const QString &language)
{
    static const QRegularExpression code(QStringLiteral("^[a-z]{2,3}$"));
    m_language = code.match(language).hasMatch() ? language : QStringLiteral("en");
}

QString ArtistInfo::facts() const
{
    QStringList parts;
    if (!m_facts.born.isEmpty()) parts.append((m_facts.group ? tr("Formed %1") : tr("Born %1")).arg(m_facts.born));
    if (!m_facts.died.isEmpty()) parts.append((m_facts.group ? tr("Disbanded %1") : tr("Died %1")).arg(m_facts.died));
    if (!m_facts.origin.isEmpty()) parts.append(m_facts.origin);
    if (!m_facts.genres.isEmpty()) parts.append(QLocale().createSeparatedList(m_facts.genres));
    return parts.join(QStringLiteral("  •  "));
}

QUrl ArtistInfo::musicBrainzUrl() const
{
    return m_facts.musicBrainzId.isEmpty() ? QUrl() : QUrl(QStringLiteral("https://musicbrainz.org/artist/") + m_facts.musicBrainzId);
}

QUrl ArtistInfo::wikidataUrl() const
{
    return m_facts.item.isEmpty() ? QUrl() : QUrl(QStringLiteral("https://www.wikidata.org/wiki/") + m_facts.item);
}

void ArtistInfo::lookUp(const Artist &artist)
{
    if (artist.id == m_artist.id && (m_loading || isFound())) return;
    m_lookup.cancel();
    // the artist asked about is kept while the setting is off, so turning
    // it on shows the page's artist at once
    m_artist = artist;
    m_facts = {};
    m_loading = false;
    if (!m_settings->artistInfo() || artist.id.isEmpty() || artist.name.trimmed().isEmpty()) {
        emit changed();
        return;
    }
    if (const std::optional<ArtistFacts> known = cached(artist.id, m_language)) {
        show(*known);
        return;
    }
    m_loading = true;
    emit changed();
    detach(run(artist, m_language, m_lookup.renew()));
}

void ArtistInfo::refresh()
{
    const Artist artist = std::exchange(m_artist, {});
    m_lookup.cancel();
    m_facts = {};
    m_loading = false;
    lookUp(artist);
}

void ArtistInfo::clear()
{
    m_lookup.cancel();
    const bool had = !m_artist.id.isEmpty() || m_loading || isFound();
    m_artist = {};
    m_facts = {};
    m_loading = false;
    if (had) emit changed();
}

void ArtistInfo::clearCache()
{
    QDir(m_cacheDirectory).removeRecursively();
}

void ArtistInfo::show(const ArtistFacts &facts)
{
    m_facts = facts;
    m_loading = false;
    emit changed();
}

QCoro::Task<> ArtistInfo::run(Artist artist, QString language, CancelToken token)
{
    const QPointer<ArtistInfo> self(this);
    try {
        const QString item = co_await resolve(artist, language, token);
        if (!self) co_return;
        ArtistFacts facts;
        if (!item.isEmpty()) {
            QUrl url(QStringLiteral("https://www.wikidata.org/w/api.php"));
            url.setQuery(QUrlQuery {{key("action"), key("wbgetentities")}, {key("ids"), item},
                                    {key("props"), key("claims|descriptions|sitelinks")},
                                    {key("languages"), language + QStringLiteral("|en")},
                                    {key("sitefilter"), language + QStringLiteral("wiki|enwiki")},
                                    {key("format"), key("json")}, {key("formatversion"), key("2")}});
            const QJsonObject entity = (co_await getJson(url, token)).value(key("entities")).toObject().value(item).toObject();
            if (!self) co_return;
            // the places and genres it points at, named in one more request
            const QJsonObject claims = entity.value(key("claims")).toObject();
            QStringList referenced;
            for (const char *property : {"P740", "P19", "P495", "P27"}) referenced += itemValues(claims, property, 1);
            referenced += itemValues(claims, "P136", 3);
            referenced.removeDuplicates();
            QJsonObject labels;
            if (!referenced.isEmpty()) {
                QUrl names(QStringLiteral("https://www.wikidata.org/w/api.php"));
                names.setQuery(QUrlQuery {{key("action"), key("wbgetentities")}, {key("ids"), referenced.join(QLatin1Char('|'))},
                                          {key("props"), key("labels")}, {key("languages"), language + QStringLiteral("|en")},
                                          {key("format"), key("json")}, {key("formatversion"), key("2")}});
                labels = (co_await getJson(names, token)).value(key("entities")).toObject();
                if (!self) co_return;
            }
            facts = artistinfo::readEntity(entity, labels, language);

            // the article in the app's language, else the English one
            const QJsonObject sitelinks = entity.value(key("sitelinks")).toObject();
            QString wiki = language;
            QString title = sitelinks.value(language + QStringLiteral("wiki")).toObject().value(key("title")).toString();
            if (title.isEmpty()) {
                wiki = QStringLiteral("en");
                title = sitelinks.value(key("enwiki")).toObject().value(key("title")).toString();
            }
            if (!title.isEmpty()) {
                // a title with a slash in it (AC/DC) is one segment of the path
                const QUrl summary = QUrl::fromEncoded(
                    "https://" + wiki.toLatin1() + ".wikipedia.org/api/rest_v1/page/summary/"
                    + QUrl::toPercentEncoding(QString(title).replace(QLatin1Char(' '), QLatin1Char('_'))));
                const QJsonObject page = co_await getJson(summary, token);
                if (!self) co_return;
                if (page.value(key("type")).toString() == QLatin1StringView("standard")) {
                    facts.summary = page.value(key("extract")).toString().left(kSummaryCharacters);
                    facts.article = pageUrl(page.value(key("content_urls")).toObject().value(key("desktop")).toObject()
                                                .value(key("page")).toString(),
                                            QStringLiteral("wikipedia.org"));
                }
            }

            QStringList files;
            for (const CommonsFile *file : {&facts.signature, &facts.logo, &facts.image}) {
                if (!file->name.isEmpty()) files.append(QStringLiteral("File:") + file->name);
            }
            if (!files.isEmpty()) {
                QUrl commons(QStringLiteral("https://commons.wikimedia.org/w/api.php"));
                commons.setQuery(QUrlQuery {{key("action"), key("query")}, {key("titles"), files.join(QLatin1Char('|'))},
                                            {key("prop"), key("imageinfo")}, {key("iiprop"), key("url|extmetadata")},
                                            {key("iiurlwidth"), key("640")},
                                            {key("iiextmetadatafilter"), key("Artist|LicenseShortName")},
                                            {key("format"), key("json")}, {key("formatversion"), key("2")}});
                artistinfo::readCommons(co_await getJson(commons, token), facts);
                if (!self) co_return;
            } else {
                artistinfo::readCommons({}, facts);
            }
        }
        keep(artist.id, language, facts);
        m_lookup.finish(token);
        if (m_artist.id == artist.id) show(facts);
    } catch (const Cancelled &) {
    } catch (const std::exception &error) {
        qCDebug(lcArtistInfo) << "Artist information could not be read:" << error.what();
        if (self && m_artist.id == artist.id) {
            m_lookup.finish(token);
            show({});
        }
    }
}

QCoro::Task<QString> ArtistInfo::resolve(const Artist &artist, const QString &language, CancelToken token)
{
    // the channel the YouTube Music page is, where Wikidata knows it
    static const QRegularExpression channel(QStringLiteral("^UC[A-Za-z0-9_-]{22}$"));
    if (channel.match(artist.id).hasMatch()) {
        QUrl url(QStringLiteral("https://www.wikidata.org/w/api.php"));
        url.setQuery(QUrlQuery {{key("action"), key("query")}, {key("list"), key("search")},
                                {key("srsearch"), QStringLiteral("haswbstatement:P2397=") + artist.id},
                                {key("srlimit"), key("2")}, {key("srinfo"), QString()}, {key("srprop"), QString()},
                                {key("format"), key("json")}, {key("formatversion"), key("2")}});
        const QJsonArray hits = (co_await getJson(url, token)).value(key("query")).toObject().value(key("search")).toArray();
        if (hits.size() == 1 && isItemId(hits.first().toObject().value(key("title")).toString())) {
            co_return hits.first().toObject().value(key("title")).toString();
        }
    }
    // by name, among items MusicBrainz or Discogs know as artists
    QUrl search(QStringLiteral("https://www.wikidata.org/w/api.php"));
    search.setQuery(QUrlQuery {{key("action"), key("query")}, {key("list"), key("search")},
                               {key("srsearch"), QStringLiteral("\"%1\" haswbstatement:P434|P1953").arg(QString(artist.name).remove(QLatin1Char('"')).left(120))},
                               {key("srlimit"), key("8")}, {key("srinfo"), QString()}, {key("srprop"), QString()},
                               {key("format"), key("json")}, {key("formatversion"), key("2")}});
    QStringList ids;
    for (const QJsonValue &hit : (co_await getJson(search, token)).value(key("query")).toObject().value(key("search")).toArray()) {
        const QString id = hit.toObject().value(key("title")).toString();
        if (isItemId(id)) ids.append(id);
    }
    if (ids.isEmpty()) co_return QString();
    QUrl names(QStringLiteral("https://www.wikidata.org/w/api.php"));
    names.setQuery(QUrlQuery {{key("action"), key("wbgetentities")}, {key("ids"), ids.join(QLatin1Char('|'))},
                              {key("props"), key("labels|aliases|sitelinks")},
                              {key("format"), key("json")}, {key("formatversion"), key("2")}});
    Q_UNUSED(language)
    co_return artistinfo::chooseArtist(artist.name, (co_await getJson(names, token)).value(key("entities")).toObject());
}

QCoro::Task<QJsonObject> ArtistInfo::getJson(QUrl url, CancelToken token)
{
    throwIfCancelled(token);
    QNetworkRequest request(url);
    privateRequest(request);
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::SameOriginRedirectPolicy);
    request.setHeader(QNetworkRequest::UserAgentHeader, QByteArray(kUserAgent));
    request.setRawHeader("Accept", "application/json");
    request.setTransferTimeout(15'000);
    const QPointer<QNetworkReply> reply(boundReply(m_network->get(request), kMaxReplyBytes, 20'000));
    const auto dispose = qScopeGuard([reply] { if (reply) reply->deleteLater(); });
    if (token) token->watch(reply.data());
    co_await qCoro(reply.data()).waitForFinished();
    if (!reply) throw Cancelled();
    throwIfCancelled(token);
    const int status = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
    if (replyLimit(*reply, kMaxReplyBytes) != ReplyLimit::None || status == 0) {
        throw std::runtime_error("Wikimedia could not be reached");
    }
    if (status == 404) co_return QJsonObject();
    if (status != 200) throw std::runtime_error("Wikimedia answered " + std::to_string(status));
    co_return QJsonDocument::fromJson(readBounded(*reply, kMaxReplyBytes).value_or(QByteArray())).object();
}

QString ArtistInfo::cachePath(const QString &artistId, const QString &language) const
{
    const QByteArray name = QCryptographicHash::hash((artistId + QLatin1Char('|') + language).toUtf8(),
                                                     QCryptographicHash::Sha256).toHex().left(32);
    return m_cacheDirectory + QLatin1Char('/') + QString::fromLatin1(name) + QStringLiteral(".json");
}

std::optional<ArtistFacts> ArtistInfo::cached(const QString &artistId, const QString &language) const
{
    QFile file(cachePath(artistId, language));
    if (!file.open(QIODevice::ReadOnly) || file.size() > 256 * 1024) return std::nullopt;
    const QJsonObject json = QJsonDocument::fromJson(file.readAll()).object();
    const ArtistFacts facts = ArtistFacts::fromJson(json.value(key("facts")).toObject());
    const qint64 age = QDateTime::currentSecsSinceEpoch() - json.value(key("fetched")).toInteger();
    const qint64 lifetime = (facts.item.isEmpty() ? kMissedDays : kFoundDays) * 24 * 60 * 60;
    if (age < 0 || age > lifetime) return std::nullopt;
    return facts;
}

void ArtistInfo::keep(const QString &artistId, const QString &language, const ArtistFacts &facts) const
{
    if (!QDir().mkpath(m_cacheDirectory)) return;
    QSaveFile file(cachePath(artistId, language));
    if (!file.open(QIODevice::WriteOnly)) return;
    const QJsonObject json {{key("fetched"), QDateTime::currentSecsSinceEpoch()}, {key("facts"), facts.toJson()}};
    file.write(QJsonDocument(json).toJson(QJsonDocument::Compact));
    file.commit();
}

} // namespace swiftify
