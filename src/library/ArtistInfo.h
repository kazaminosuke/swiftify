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

#pragma once

#include "core/Async.h"
#include "spotify/SpotifyTypes.h"

#include <QCoroTask>
#include <QJsonObject>
#include <QObject>
#include <QUrl>
#include <QtQml/qqmlregistration.h>

class QNetworkAccessManager;
class QQmlEngine;
class QJSEngine;

namespace swiftify {

class Settings;

/// a free picture from Wikimedia Commons and who to credit for it
struct CommonsFile {
    QString name;
    QUrl url;
    QUrl page;
    QString credit;
};

/// what Wikidata and Wikipedia say about an artist. Wikidata is CC0; the
/// Wikipedia summary is CC BY-SA 4.0 and Commons files carry their own
/// licence, so both are shown with their credit.
struct ArtistFacts {
    QString item;
    QString description;
    QString summary;
    QUrl article;
    QString born;
    QString died;
    bool group = false;
    QString origin;
    QStringList genres;
    QUrl website;
    QString musicBrainzId;
    CommonsFile signature;
    CommonsFile logo;
    CommonsFile image;

    QJsonObject toJson() const;
    static ArtistFacts fromJson(const QJsonObject &json);
};

namespace artistinfo {

/// "+1983-05-04T00:00:00Z" at Wikidata's precision: a year, else the date
QString formatTime(const QJsonObject &value, const QLocale &locale);
/// the one search hit named as the artist is (a label or an alias, in any
/// case or width); the search has kept only items MusicBrainz or Discogs
/// know as artists. of several, only one far better known than the rest by
/// its Wikipedia articles; else no one is chosen
QString chooseArtist(const QString &name, const QJsonObject &entities);
/// the item's claims and sitelinks read into facts; labels names the
/// places and genres it points at
ArtistFacts readEntity(const QJsonObject &entity, const QJsonObject &labels, const QString &language);
/// the Commons files' urls and credits from an imageinfo query
void readCommons(const QJsonObject &reply, ArtistFacts &facts);

} // namespace artistinfo

/// the artist page's About section, from Wikidata, Wikipedia and Commons.
/// only with the setting on: nothing is asked of Wikimedia otherwise.
/// matched by the YouTube channel id (Wikidata P2397) where it is known,
/// else by name when exactly one music artist has it. kept on disk for 30
/// days, and a miss for 7.
class ArtistInfo : public QObject {
    Q_OBJECT
    QML_NAMED_ELEMENT(ArtistInfo)
    QML_SINGLETON

    Q_PROPERTY(bool loading READ isLoading NOTIFY changed FINAL)
    Q_PROPERTY(bool found READ isFound NOTIFY changed FINAL)
    Q_PROPERTY(QString artistId READ artistId NOTIFY changed FINAL)
    Q_PROPERTY(QString description READ description NOTIFY changed FINAL)
    Q_PROPERTY(QString summary READ summary NOTIFY changed FINAL)
    Q_PROPERTY(QUrl articleUrl READ articleUrl NOTIFY changed FINAL)
    /// born or formed, the place, the genres, joined for a line
    Q_PROPERTY(QString facts READ facts NOTIFY changed FINAL)
    Q_PROPERTY(QUrl signatureUrl READ signatureUrl NOTIFY changed FINAL)
    Q_PROPERTY(QString signatureCredit READ signatureCredit NOTIFY changed FINAL)
    Q_PROPERTY(QUrl signaturePage READ signaturePage NOTIFY changed FINAL)
    Q_PROPERTY(QUrl logoUrl READ logoUrl NOTIFY changed FINAL)
    Q_PROPERTY(QString logoCredit READ logoCredit NOTIFY changed FINAL)
    Q_PROPERTY(QUrl logoPage READ logoPage NOTIFY changed FINAL)
    Q_PROPERTY(QUrl imageUrl READ imageUrl NOTIFY changed FINAL)
    Q_PROPERTY(QString imageCredit READ imageCredit NOTIFY changed FINAL)
    Q_PROPERTY(QUrl imagePage READ imagePage NOTIFY changed FINAL)
    Q_PROPERTY(QUrl website READ website NOTIFY changed FINAL)
    Q_PROPERTY(QUrl musicBrainzUrl READ musicBrainzUrl NOTIFY changed FINAL)
    Q_PROPERTY(QUrl wikidataUrl READ wikidataUrl NOTIFY changed FINAL)

public:
    ArtistInfo(Settings *settings, QNetworkAccessManager *network, const QString &cacheDirectory,
               QObject *parent = nullptr);
    ~ArtistInfo() override;

    static ArtistInfo *create(QQmlEngine *, QJSEngine *);

    bool isLoading() const { return m_loading; }
    bool isFound() const { return !m_facts.item.isEmpty(); }
    QString artistId() const { return m_artist.id; }
    QString description() const { return m_facts.description; }
    QString summary() const { return m_facts.summary; }
    QUrl articleUrl() const { return m_facts.article; }
    QString facts() const;
    QUrl signatureUrl() const { return m_facts.signature.url; }
    QString signatureCredit() const { return m_facts.signature.credit; }
    QUrl signaturePage() const { return m_facts.signature.page; }
    QUrl logoUrl() const { return m_facts.logo.url; }
    QString logoCredit() const { return m_facts.logo.credit; }
    QUrl logoPage() const { return m_facts.logo.page; }
    QUrl imageUrl() const { return m_facts.image.url; }
    QString imageCredit() const { return m_facts.image.credit; }
    QUrl imagePage() const { return m_facts.image.page; }
    QUrl website() const { return m_facts.website; }
    QUrl musicBrainzUrl() const;
    QUrl wikidataUrl() const;

    /// the About section follows the artist page: a new artist withdraws
    /// the last lookup
    Q_INVOKABLE void lookUp(const swiftify::Artist &artist);
    Q_INVOKABLE void clear();
    /// asks again for the artist last asked about: the setting or the
    /// language changed
    void refresh();
    /// forgets every artist kept on disk, for the privacy settings
    Q_INVOKABLE void clearCache();

    /// the language asked of Wikipedia: the app's, else English
    void setLanguage(const QString &language);

    /// what is kept on disk for an artist in a language, while it is fresh:
    /// an empty item is a miss
    std::optional<ArtistFacts> cached(const QString &artistId, const QString &language) const;
    void keep(const QString &artistId, const QString &language, const ArtistFacts &facts) const;

signals:
    void changed();

private:
    QCoro::Task<> run(Artist artist, QString language, CancelToken token);
    QCoro::Task<QJsonObject> getJson(QUrl url, CancelToken token);
    QCoro::Task<QString> resolve(const Artist &artist, const QString &language, CancelToken token);
    QString cachePath(const QString &artistId, const QString &language) const;
    void show(const ArtistFacts &facts);

    Settings *m_settings;
    QNetworkAccessManager *m_network;
    QString m_cacheDirectory;
    QString m_language = QStringLiteral("en");
    TaskSlot m_lookup;
    Artist m_artist;
    ArtistFacts m_facts;
    bool m_loading = false;
};

} // namespace swiftify
