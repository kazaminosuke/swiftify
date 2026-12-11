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

#include <QElapsedTimer>
#include <QObject>
#include <QSet>
#include <QTimer>

namespace swiftify {

/// one 30 hz tick shared by everything that moves slowly and for as long as
/// music plays: the shapes that turn (AmbientClock). it runs while anything
/// is subscribed. sharing it puts all their changes in the same frame: two
/// 30 hz timers out of step have the window drawn 60 times a second.
///
/// what is too quick for that, the small meters and the words being sung,
/// ticks at twice the rate, every other time along with the rest. moving
/// with every frame of the display, a meter had the whole window drawn 165
/// times a second where the display can.
class FrameTicker : public QObject {
    Q_OBJECT

public:
    static constexpr int kIntervalMs = 33;
    static constexpr int kFastIntervalMs = 16;

    enum class Rate { Slow, Fast };

    static FrameTicker *instance();

    /// ticks reach `subscriber` through tick(), or fastTick(), until it
    /// unsubscribes or is destroyed; subscribing twice is the same as once,
    /// at the rate asked for last
    void subscribe(QObject *subscriber, Rate rate = Rate::Slow);
    void unsubscribe(QObject *subscriber);
    bool isRunning() const { return m_timer.isActive(); }

signals:
    void tick();
    void fastTick();

private:
    explicit FrameTicker(QObject *parent = nullptr);
    void update();

    QTimer m_timer;
    QSet<QObject *> m_subscribers;
    QSet<QObject *> m_fast;
    bool m_second = false;
};

} // namespace swiftify
