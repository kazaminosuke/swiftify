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

#include "render/BackdropClock.h"

#include "motion/FrameTicker.h"
#include "render/SpectrumSource.h"

namespace swiftify {

BackdropClock::BackdropClock(QObject *parent)
    : QObject(parent)
{
}

BackdropClock::~BackdropClock()
{
    FrameTicker::instance()->unsubscribe(this);
}

void BackdropClock::setRunning(bool running)
{
    if (m_running == running) {
        return;
    }
    m_running = running;
    emit runningChanged();
    update();
}

void BackdropClock::setPlaying(bool playing)
{
    if (m_playing == playing) {
        return;
    }
    m_playing = playing;
    emit playingChanged();
    update();
}

void BackdropClock::setReactivity(qreal reactivity)
{
    if (qFuzzyCompare(m_reactivity, reactivity)) {
        return;
    }
    m_reactivity = reactivity;
    emit reactivityChanged();
}

void BackdropClock::update()
{
    const bool flows = m_running && m_playing;
    if (flows == bool(m_ticks)) {
        return;
    }
    FrameTicker *ticker = FrameTicker::instance();
    if (flows) {
        // resume from where the field was held, not from where the clock is
        m_clock.start();
        m_ticks = connect(ticker, &FrameTicker::tick, this, &BackdropClock::tick);
        ticker->subscribe(this);
        tick();
        return;
    }
    disconnect(m_ticks);
    m_ticks = {};
    ticker->unsubscribe(this);
    m_held = m_time;
    m_energy = {};
    m_lead = 0;
    emit frame();
}

void BackdropClock::tick()
{
    m_time = m_held + m_clock.nsecsElapsed() / 1e9;
    if (const SpectrumSource *spectrum = SpectrumSource::instance()) {
        const auto bands = spectrum->energies();
        const float scale = float(m_reactivity);
        m_energy = QVector4D(bands[0], bands[1], bands[2], bands[3]) * scale;
        m_lead = bands[4] * scale;
    }
    emit frame();
}

} // namespace swiftify
