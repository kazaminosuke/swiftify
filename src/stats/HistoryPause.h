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

#include <QDateTime>
#include <QObject>
#include <QQmlEngine>
#include <QTimer>
#include <QtQmlIntegration/qqmlintegration.h>

namespace swiftify {

class Settings;

/// a pause in listening and search history: while it lasts nothing played
/// is counted in the stats, nothing is sent to the YouTube Music history
/// and no search is remembered. It lasts a while, or until turned back on,
/// and outlives a restart
class HistoryPause : public QObject {
    Q_OBJECT
    QML_NAMED_ELEMENT(HistoryPause)
    QML_SINGLETON

    Q_PROPERTY(bool paused READ isPaused NOTIFY changed FINAL)
    /// when it ends; invalid while it lasts until turned back on
    Q_PROPERTY(QDateTime until READ until NOTIFY changed FINAL)

public:
    explicit HistoryPause(Settings *settings, QObject *parent = nullptr);
    ~HistoryPause() override;
    static HistoryPause *create(QQmlEngine *, QJSEngine *);

    bool isPaused() const;
    QDateTime until() const;

    /// pauses for `minutes`, or until resumed when it is 0 or less
    Q_INVOKABLE void pauseFor(int minutes);
    Q_INVOKABLE void resume();

signals:
    void changed();

private:
    /// ends the pause once its time has come, and waits for it otherwise
    void check();

    Settings *m_settings;
    QTimer m_timer;
};

} // namespace swiftify
