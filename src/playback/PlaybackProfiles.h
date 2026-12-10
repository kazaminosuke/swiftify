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

#include <QJsonObject>
#include <QObject>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

class QQmlEngine;
class QJSEngine;

namespace swiftify {

class AudioShaping;
class PlaybackController;
class PlaybackCore;
class Settings;

/// how an album or a playlist plays: its own speed, equalizer curve,
/// crossfade and silence skipping, over the settings while it plays and
/// gone again when something else does. MusicBeatSP keeps the same per
/// collection (PlaylistPlaybackProfile); this is Swiftify's own code.
class PlaybackProfiles : public QObject {
    Q_OBJECT
    QML_NAMED_ELEMENT(Profiles)
    QML_SINGLETON

    /// the playing collection has a profile, and what it is called
    Q_PROPERTY(bool active READ isActive NOTIFY activeChanged FINAL)
    Q_PROPERTY(QString activeName READ activeName NOTIFY activeChanged FINAL)
    Q_PROPERTY(bool skipsSilence READ skipsSilence NOTIFY activeChanged FINAL)
    /// the profile, not the settings, decides these now
    Q_PROPERTY(bool skipSilenceFromProfile READ skipSilenceFromProfile NOTIFY activeChanged FINAL)
    Q_PROPERTY(bool crossfadeFromProfile READ crossfadeFromProfile NOTIFY activeChanged FINAL)
    Q_PROPERTY(bool crossfades READ crossfades NOTIFY activeChanged FINAL)

public:
    PlaybackProfiles(Settings *settings, AudioShaping *sound, PlaybackController *player, PlaybackCore *core,
                     QObject *parent = nullptr);
    ~PlaybackProfiles() override;

    static PlaybackProfiles *create(QQmlEngine *, QJSEngine *);

    bool isActive() const { return !m_active.isEmpty(); }
    QString activeName() const;
    /// what plays now: the profile's choice, else the settings'
    bool skipsSilence() const;
    bool skipSilenceFromProfile() const;
    bool crossfadeFromProfile() const;
    bool crossfades() const;

    /// a collection's profile for the editor: "tempo" (a number, or absent),
    /// "gains" (a list, or absent), "crossfade" (-1 follows the settings, 0
    /// off, else seconds) and "skipSilence" (-1 follows, 0 off, 1 on)
    Q_INVOKABLE QVariantMap profile(const QString &collection) const;
    Q_INVOKABLE bool hasProfile(const QString &collection) const;
    /// keeps a profile; one that follows the settings in everything is let go
    Q_INVOKABLE void setProfile(const QString &collection, const QString &name, const QVariantMap &values);
    Q_INVOKABLE void clearProfile(const QString &collection);

signals:
    void activeChanged();
    void profilesChanged();

private:
    void load();
    void store();
    /// lays the playing collection's profile over the settings, or lifts it
    void follow();
    /// the speed or curve was moved while the profile held it
    void keepEdit();

    Settings *m_settings;
    AudioShaping *m_sound;
    PlaybackController *m_player;
    PlaybackCore *m_core;
    QJsonObject m_profiles;
    /// the collection whose profile is laid over the settings
    QString m_active;
};

} // namespace swiftify
