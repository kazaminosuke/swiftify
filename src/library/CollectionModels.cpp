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

#include "library/CollectionModels.h"

namespace swiftify {

QVariant PlaylistListModel::data(const QModelIndex &index, int role) const
{
    const Playlist *playlist = m_list.at(index);
    if (!playlist) {
        return {};
    }
    switch (role) {
    case PlaylistRole: return QVariant::fromValue(*playlist);
    case IdRole: return playlist->id;
    case NameRole: return playlist->name;
    case DescriptionRole: return playlist->description;
    case SongCountRole: return playlist->songCount;
    case ArtworkUrlRole: return playlist->artworkUrl;
    case OwnerNameRole: return playlist->ownerDisplayName();
    default: return {};
    }
}

QHash<int, QByteArray> PlaylistListModel::roleNames() const
{
    return {{PlaylistRole, "playlist"}, {IdRole, "playlistId"}, {NameRole, "name"}, {DescriptionRole, "description"},
            {SongCountRole, "songCount"}, {ArtworkUrlRole, "artworkUrl"}, {OwnerNameRole, "ownerName"}};
}

PlaylistGridModel::PlaylistGridModel(QObject *parent)
    : QAbstractListModel(parent)
{
}

void PlaylistGridModel::setSource(PlaylistListModel *source)
{
    if (m_source == source) {
        return;
    }
    beginResetModel();
    if (m_source) {
        disconnect(m_source, nullptr, this, nullptr);
    }
    m_source = source;
    m_sourceCount = m_source ? m_source->count() : 0;
    if (m_source) {
        connect(m_source, &QObject::destroyed, this, [this] {
            beginResetModel();
            m_source = nullptr;
            m_sourceCount = 0;
            endResetModel();
            emit sourceChanged();
            emit countChanged();
        });
        connect(m_source, &QAbstractItemModel::modelAboutToBeReset, this, [this] {
            // Keep GridView.header alive across filter/sort resets by translating
            // the post-reset size difference into row insert/remove + dataChanged.
        });
        connect(m_source, &QAbstractItemModel::modelReset, this, [this] {
            const int oldCount = m_sourceCount;
            const int newCount = m_source ? m_source->count() : 0;
            if (newCount < oldCount) {
                beginRemoveRows({}, m_leading + newCount, m_leading + oldCount - 1);
                m_sourceCount = newCount;
                endRemoveRows();
            } else if (newCount > oldCount) {
                beginInsertRows({}, m_leading + oldCount, m_leading + newCount - 1);
                m_sourceCount = newCount;
                endInsertRows();
            } else {
                m_sourceCount = newCount;
            }
            const int common = std::min(oldCount, newCount);
            if (common > 0) {
                emit dataChanged(index(m_leading), index(m_leading + common - 1));
            }
            if (oldCount != newCount) {
                emit countChanged();
            }
        });
        connect(m_source, &QAbstractItemModel::rowsAboutToBeInserted, this,
                [this](const QModelIndex &, int first, int last) {
                    beginInsertRows({}, first + m_leading, last + m_leading);
                });
        connect(m_source, &QAbstractItemModel::rowsInserted, this, [this](const QModelIndex &, int first, int last) {
            m_sourceCount += (last - first + 1);
            endInsertRows();
            emit countChanged();
        });
        connect(m_source, &QAbstractItemModel::rowsAboutToBeRemoved, this,
                [this](const QModelIndex &, int first, int last) {
                    beginRemoveRows({}, first + m_leading, last + m_leading);
                });
        connect(m_source, &QAbstractItemModel::rowsRemoved, this, [this](const QModelIndex &, int first, int last) {
            m_sourceCount = std::max(0, m_sourceCount - (last - first + 1));
            endRemoveRows();
            emit countChanged();
        });
        connect(m_source, &QAbstractItemModel::rowsAboutToBeMoved, this,
                [this](const QModelIndex &, int sFirst, int sLast, const QModelIndex &, int dRow) {
                    beginMoveRows({}, sFirst + m_leading, sLast + m_leading, {}, dRow + m_leading);
                });
        connect(m_source, &QAbstractItemModel::rowsMoved, this, [this] { endMoveRows(); });
        connect(m_source, &QAbstractItemModel::dataChanged, this,
                [this](const QModelIndex &tl, const QModelIndex &br, const QList<int> &roles) {
                    emit dataChanged(index(tl.row() + m_leading), index(br.row() + m_leading), roles);
                });
    }
    endResetModel();
    emit sourceChanged();
    emit countChanged();
}

void PlaylistGridModel::setLeading(int leading)
{
    const int clamped = std::max(0, leading);
    if (m_leading == clamped) {
        return;
    }
    if (clamped > m_leading) {
        beginInsertRows({}, m_leading, clamped - 1);
        m_leading = clamped;
        endInsertRows();
    } else {
        beginRemoveRows({}, clamped, m_leading - 1);
        m_leading = clamped;
        endRemoveRows();
    }
    emit leadingChanged();
    emit countChanged();
}

int PlaylistGridModel::rowCount(const QModelIndex &parent) const
{
    if (parent.isValid()) {
        return 0;
    }
    return m_leading + m_sourceCount;
}

QVariant PlaylistGridModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() < 0 || index.row() >= rowCount()) {
        return {};
    }
    if (role == IsLeadingRole) {
        return index.row() < m_leading;
    }
    if (index.row() < m_leading || !m_source) {
        return {};
    }
    return m_source->data(m_source->index(index.row() - m_leading), role);
}

QHash<int, QByteArray> PlaylistGridModel::roleNames() const
{
    QHash<int, QByteArray> roles = m_source ? m_source->roleNames()
                                           : PlaylistListModel().roleNames();
    roles.insert(IsLeadingRole, "isLeading");
    return roles;
}

QVariant AlbumListModel::data(const QModelIndex &index, int role) const
{
    const Album *album = m_list.at(index);
    if (!album) {
        return {};
    }
    switch (role) {
    case AlbumRole: return QVariant::fromValue(*album);
    case IdRole: return album->id;
    case NameRole: return album->name;
    case ArtistsRole: return album->artists;
    case ArtworkUrlRole: return album->artworkUrl;
    case ReleaseDateRole: return album->releaseDate;
    default: return {};
    }
}

QHash<int, QByteArray> AlbumListModel::roleNames() const
{
    return {{AlbumRole, "album"}, {IdRole, "albumId"}, {NameRole, "name"}, {ArtistsRole, "artists"},
            {ArtworkUrlRole, "artworkUrl"}, {ReleaseDateRole, "releaseDate"}};
}

QVariant ArtistListModel::data(const QModelIndex &index, int role) const
{
    const Artist *artist = m_list.at(index);
    if (!artist) {
        return {};
    }
    switch (role) {
    case ArtistRole: return QVariant::fromValue(*artist);
    case IdRole: return artist->id;
    case NameRole: return artist->name;
    case ArtworkUrlRole: return artist->artworkUrl;
    default: return {};
    }
}

QHash<int, QByteArray> ArtistListModel::roleNames() const
{
    return {{ArtistRole, "artist"}, {IdRole, "artistId"}, {NameRole, "name"}, {ArtworkUrlRole, "artworkUrl"}};
}

} // namespace swiftify
