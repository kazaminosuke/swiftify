// SPDX-License-Identifier: GPL-3.0-or-later

#include "youtube/YouTubeMusicLink.h"

#include <QRegularExpression>
#include <QUrl>
#include <QUrlQuery>

namespace swiftify {
namespace {

using Kind = YouTubeMusicLink::Kind;

std::optional<YouTubeMusicLink> checkedLink(Kind kind, const QString &id)
{
    static const QRegularExpression track(QStringLiteral(R"(\A[A-Za-z0-9_-]{11}\z)"));
    static const QRegularExpression album(QStringLiteral(R"(\AMPRE[A-Za-z0-9_-]{2,188}\z)"));
    static const QRegularExpression artist(QStringLiteral(R"(\AUC[A-Za-z0-9_-]{22}\z)"));
    static const QRegularExpression playlist(QStringLiteral(R"(\A[A-Za-z0-9_-]{2,192}\z)"));
    const QRegularExpression *pattern = &track;
    switch (kind) {
    case Kind::Track: break;
    case Kind::Album: pattern = &album; break;
    case Kind::Artist: pattern = &artist; break;
    case Kind::Playlist: pattern = &playlist; break;
    }
    if (!pattern->match(id).hasMatch()) return std::nullopt;
    return YouTubeMusicLink{kind, id};
}

std::optional<YouTubeMusicLink> typedLink(QStringView input)
{
    const auto separator = input.indexOf(u':');
    if (separator < 0) return std::nullopt;
    const auto type = input.left(separator);
    const QString id = input.mid(separator + 1).toString();
    if (type == u"track") return checkedLink(Kind::Track, id);
    if (type == u"playlist") return checkedLink(Kind::Playlist, id);
    if (type == u"album") return checkedLink(Kind::Album, id);
    if (type == u"artist") return checkedLink(Kind::Artist, id);
    return std::nullopt;
}

std::optional<YouTubeMusicLink> fromQuery(const QUrl &url, QStringView name, Kind kind)
{
    const auto values = QUrlQuery(url).allQueryItemValues(name.toString(), QUrl::FullyDecoded);
    return values.size() == 1 ? checkedLink(kind, values.first()) : std::nullopt;
}

} // namespace

std::optional<YouTubeMusicLink> parseYouTubeMusicLink(const QString &input)
{
    const QString text = input.trimmed();
    if (text.size() > 4096) return std::nullopt;
    if (text.startsWith(QLatin1StringView("youtube:"))) {
        return typedLink(QStringView(text).mid(8));
    }

    const QUrl url(text, QUrl::StrictMode);
    if (!url.isValid() || url.scheme() != QLatin1StringView("https")
        || url.authority().contains(u'@') || url.port(443) != 443) {
        return std::nullopt;
    }

    const QString host = url.host();
    const QString path = url.path(QUrl::FullyEncoded);
    if (host == QLatin1StringView("youtu.be") && path.startsWith(u'/')) {
        return checkedLink(Kind::Track, path.mid(1));
    }
    if (host != QLatin1StringView("music.youtube.com") && host != QLatin1StringView("www.youtube.com")
        && host != QLatin1StringView("youtube.com")) {
        return std::nullopt;
    }
    if (path == QLatin1StringView("/watch")) return fromQuery(url, u"v", Kind::Track);
    if (path == QLatin1StringView("/playlist")) return fromQuery(url, u"list", Kind::Playlist);
    if (path.startsWith(QLatin1StringView("/channel/"))) return checkedLink(Kind::Artist, path.mid(9));
    if (path.startsWith(QLatin1StringView("/browse/"))) {
        const auto id = path.mid(8);
        if (id.startsWith(QLatin1StringView("UC"))) return checkedLink(Kind::Artist, id);
        if (id.startsWith(QLatin1StringView("MPRE"))) return checkedLink(Kind::Album, id);
        if (id.startsWith(QLatin1StringView("VL"))) return checkedLink(Kind::Playlist, id);
    }
    return std::nullopt;
}

QString youtubeMusicShareLink(YouTubeMusicLink::Kind kind, const QString &id)
{
    if (!checkedLink(kind, id)) return {};
    const QString origin = QStringLiteral("https://music.youtube.com");
    switch (kind) {
    case Kind::Track: return origin + QStringLiteral("/watch?v=") + id;
    case Kind::Album: return origin + QStringLiteral("/browse/") + id;
    case Kind::Artist: return origin + QStringLiteral("/channel/") + id;
    case Kind::Playlist:
        return origin + QStringLiteral("/playlist?list=")
            + (id.startsWith(QLatin1StringView("VL")) ? id.mid(2) : id);
    }
    return {};
}

} // namespace swiftify
