// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QString>

#include <optional>

namespace swiftify {

struct YouTubeMusicLink {
    enum class Kind { Track, Album, Artist, Playlist };

    Kind kind;
    QString id;
};

std::optional<YouTubeMusicLink> parseYouTubeMusicLink(const QString &input);
QString youtubeMusicShareLink(YouTubeMusicLink::Kind kind, const QString &id);

} // namespace swiftify
