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

#include "stats/HistoryPause.h"

#include "app/Settings.h"

#include <algorithm>

namespace swiftify {

namespace {
HistoryPause *s_instance = nullptr;
// the clock is looked at at least this often, so a pause still ends on time
// after the computer slept through it or its clock was changed
constexpr qint64 kLongestWaitMs = 60'000;
// a pause of up to a week
constexpr int kLongestPauseMinutes = 7 * 24 * 60;
} // namespace

HistoryPause::HistoryPause(Settings *settings, QObject *parent)
    : QObject(parent)
    , m_settings(settings)
{
    m_timer.setSingleShot(true);
    connect(&m_timer, &QTimer::timeout, this, &HistoryPause::check);
    connect(m_settings, &Settings::historyPausedUntilChanged, this, [this] {
        check();
        emit changed();
    });
    check();
    s_instance = this;
}

HistoryPause::~HistoryPause()
{
    if (s_instance == this) s_instance = nullptr;
}

HistoryPause *HistoryPause::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

bool HistoryPause::isPaused() const
{
    return m_settings->historyPaused();
}

QDateTime HistoryPause::until() const
{
    const qint64 until = m_settings->historyPausedUntil();
    return until > 0 ? QDateTime::fromMSecsSinceEpoch(until) : QDateTime();
}

void HistoryPause::pauseFor(int minutes)
{
    if (minutes <= 0) {
        m_settings->setHistoryPausedUntil(-1);
        return;
    }
    const qint64 lengthMs = qint64(std::min(minutes, kLongestPauseMinutes)) * 60'000;
    m_settings->setHistoryPausedUntil(QDateTime::currentMSecsSinceEpoch() + lengthMs);
}

void HistoryPause::resume()
{
    m_settings->setHistoryPausedUntil(0);
}

void HistoryPause::check()
{
    const qint64 until = m_settings->historyPausedUntil();
    if (until <= 0) {
        m_timer.stop();
        return;
    }
    const qint64 left = until - QDateTime::currentMSecsSinceEpoch();
    if (left <= 0) {
        // emits, and comes back here to stop the timer
        m_settings->setHistoryPausedUntil(0);
        return;
    }
    m_timer.start(int(std::min(left, kLongestWaitMs)));
}

} // namespace swiftify
