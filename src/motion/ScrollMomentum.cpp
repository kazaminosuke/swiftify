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

#include "motion/ScrollMomentum.h"

#include <QCoreApplication>
#include <QLoggingCategory>
#include <QWheelEvent>

#include <cmath>
#include <utility>

namespace swiftify {

namespace {

Q_LOGGING_CATEGORY(lcScroll, "swiftify.scroll", QtInfoMsg)

// the swipe's speed is read over its last moments: the fingers slow as they
// lift, and an average over the whole swipe would carry its start
constexpr quint64 kSampleWindowMs = 90;
// fingers that came to rest before lifting meant to stop there
constexpr quint64 kRestMs = 75;
// how quickly a glide slows: its speed falls by e every this long, near
// what macos and ios use. a swipe glides on about three times this far
constexpr qreal kDecayMs = 325.0;
// in pixels a millisecond: slower than this a swipe does not glide, and a
// glide this slow has come to rest
constexpr qreal kMinSpeed = 0.04;
constexpr qreal kRestSpeed = 0.015;
constexpr qreal kMaxSpeed = 8.0;
constexpr qreal kMinSpanMs = 8.0;
// Wayland angleDelta uses 120 units per standard wheel notch (~15 logical px)
constexpr qreal kPixelsPerAngleUnit = 15.0 / 120.0;

qreal length(const QPointF &point)
{
    return std::hypot(point.x(), point.y());
}

} // namespace

ScrollMomentum::ScrollMomentum(QObject *parent)
    : QObject(parent)
    , m_driver(this)
{
}

bool ScrollMomentum::eventFilter(QObject *watched, QEvent *event)
{
    if (m_sending || !watched->isWindowType()) {
        return false;
    }
    switch (event->type()) {
    case QEvent::Wheel: {
        auto *window = static_cast<QWindow *>(watched);
        const auto *wheel = static_cast<const QWheelEvent *>(event);
        qCDebug(lcScroll) << wheel->timestamp() << wheel->phase() << wheel->source() << wheel->pixelDelta()
                          << wheel->angleDelta() << wheel->device();
        // a new touch, or a mouse's wheel, takes over from a glide. an end
        // does not: the window can see one end twice (on hyprland), and the
        // second stopped the glide the first had just started
        if (wheel->phase() != Qt::ScrollEnd) {
            stop();
        }
        // only a trackpad says when the fingers lift; a mouse's wheel has
        // no phases and qt already eases it
        if (wheel->source() != Qt::MouseEventSynthesizedBySystem) {
            m_samples.clear();
            m_touchRemainder = {};
            break;
        }
        switch (wheel->phase()) {
        case Qt::ScrollBegin:
            m_samples.clear();
            m_touchRemainder = {};
            if (!wheel->pixelDelta().isNull()) {
                track(window, wheel, QPointF(wheel->pixelDelta()));
            } else if (!wheel->angleDelta().isNull()) {
                m_touchRemainder += QPointF(wheel->angleDelta()) * kPixelsPerAngleUnit;
                const QPoint step(qRound(m_touchRemainder.x()), qRound(m_touchRemainder.y()));
                m_touchRemainder -= QPointF(step);
                track(window, wheel, QPointF(step));
                if (!step.isNull()) {
                    send(Qt::ScrollBegin, step, wheel->timestamp());
                }
                return true;
            } else {
                track(window, wheel, {});
            }
            break;
        case Qt::ScrollUpdate:
            if (!wheel->pixelDelta().isNull()) {
                const QPointF px(wheel->pixelDelta());
                if ((m_touchRemainder.x() > 0 && px.x() < 0) || (m_touchRemainder.x() < 0 && px.x() > 0)) {
                    m_touchRemainder.setX(0);
                }
                if ((m_touchRemainder.y() > 0 && px.y() < 0) || (m_touchRemainder.y() < 0 && px.y() > 0)) {
                    m_touchRemainder.setY(0);
                }
                track(window, wheel, px);
            } else if (!wheel->angleDelta().isNull()) {
                // Sub-pixel touchpad update where Wayland pixelDelta rounded to 0
                // while angleDelta remained non-zero: accumulate into pixel deltas
                // instead of letting QQuickFlickable fall back to discrete wheel flicks.
                m_touchRemainder += QPointF(wheel->angleDelta()) * kPixelsPerAngleUnit;
                const QPoint step(qRound(m_touchRemainder.x()), qRound(m_touchRemainder.y()));
                m_touchRemainder -= QPointF(step);
                track(window, wheel, QPointF(step));
                if (!step.isNull()) {
                    send(Qt::ScrollUpdate, step, wheel->timestamp());
                }
                return true;
            }
            break;
        case Qt::ScrollEnd:
            m_touchRemainder = {};
            // If the swipe has enough velocity to glide, hold back ScrollEnd
            // until the glide rests so QQuickFlickable does not brake or fixup
            // in the gap between finger lift and the first momentum frame.
            if (window == m_window && start(wheel)) {
                return true;
            }
            break;
        default:
            break;
        }
        break;
    }
    case QEvent::MouseButtonPress:
    case QEvent::TouchBegin:
    case QEvent::KeyPress:
        stop();
        break;
    case QEvent::Hide:
    case QEvent::Close:
        if (watched == m_window) {
            stop();
        }
        break;
    default:
        break;
    }
    return false;
}

void ScrollMomentum::track(QWindow *window, const QWheelEvent *event, const QPointF &pixelDelta)
{
    if (window != m_window) {
        m_samples.clear();
        m_window = window;
    }
    m_position = event->position();
    m_globalPosition = event->globalPosition();
    m_modifiers = event->modifiers();
    m_inverted = event->inverted();
    if (!pixelDelta.isNull()) {
        m_samples.append({event->timestamp(), pixelDelta});
    }
    while (!m_samples.isEmpty() && m_samples.constLast().timestamp - m_samples.constFirst().timestamp > kSampleWindowMs) {
        m_samples.removeFirst();
    }
}

bool ScrollMomentum::start(const QWheelEvent *end)
{
    const QList<Sample> samples = std::exchange(m_samples, {});
    qCDebug(lcScroll) << "lift after" << samples.size() << "samples, last"
                      << (samples.isEmpty() ? 0 : end->timestamp() - samples.constLast().timestamp) << "ms before";
    if (samples.size() < 2 || end->timestamp() - samples.constLast().timestamp > kRestMs) {
        return false;
    }
    // the first sample's movement happened before the window began
    QPointF distance;
    for (qsizetype i = 1; i < samples.size(); ++i) {
        distance += samples.at(i).delta;
    }
    const qreal span = qMax<qreal>(samples.constLast().timestamp - samples.constFirst().timestamp, kMinSpanMs);
    QPointF velocity = distance / span;
    const qreal speed = length(velocity);
    qCDebug(lcScroll) << "lift speed" << speed << "px/ms";
    if (speed < kMinSpeed) {
        return false;
    }
    if (speed > kMaxSpeed) {
        velocity *= kMaxSpeed / speed;
    }
    m_velocity = velocity;
    m_remainder = {};
    m_timestamp = end->timestamp();
    m_gliding = true;
    m_clock.start();
    m_lastTickMs = 0.0;
    m_driver.start();
    return true;
}

void ScrollMomentum::glide()
{
    if (!m_gliding || !m_window) {
        stop();
        return;
    }
    const qreal nowMs = m_clock.nsecsElapsed() / 1'000'000.0;
    const qreal elapsed = nowMs - m_lastTickMs;
    if (elapsed <= 0.1) {
        return;
    }
    m_lastTickMs = nowMs;
    // the distance a speed slowing by e every kDecayMs covers in `elapsed`
    const qreal decay = std::exp(-elapsed / kDecayMs);
    m_remainder += m_velocity * kDecayMs * (1.0 - decay);
    m_velocity *= decay;
    const QPoint step(qRound(m_remainder.x()), qRound(m_remainder.y()));
    m_remainder -= QPointF(step);
    if (!step.isNull()) {
        send(Qt::ScrollMomentum, step, m_timestamp + quint64(qMax<qint64>(qRound64(nowMs), 1)));
    }
    if (length(m_velocity) < kRestSpeed) {
        stop();
    }
}

void ScrollMomentum::stop()
{
    if (!m_gliding) {
        return;
    }
    m_gliding = false;
    m_driver.stop();
    if (m_window) {
        send(Qt::ScrollEnd, {}, m_timestamp + quint64(qMax<qint64>(qRound64(m_lastTickMs), 1)));
    }
}

void ScrollMomentum::send(Qt::ScrollPhase phase, const QPoint &pixelDelta, quint64 timestamp)
{
    // no angle: what steps once for every wheel event (a fader, a zoom)
    // goes by it, and only the flickables, which go by pixels, should glide
    QWheelEvent event(m_position, m_globalPosition, pixelDelta, QPoint(), Qt::NoButton, m_modifiers, phase,
                      m_inverted, Qt::MouseEventSynthesizedBySystem);
    // flickables measure speed between events by their timestamps
    event.setTimestamp(timestamp);
    m_sending = true;
    QCoreApplication::sendEvent(m_window, &event);
    m_sending = false;
}

} // namespace swiftify
