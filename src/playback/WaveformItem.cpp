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

#include "playback/WaveformItem.h"

#include <QPainter>

#include <algorithm>
#include <cmath>

namespace swiftify {

WaveformItem::WaveformItem(QQuickItem *parent)
    : QQuickPaintedItem(parent)
{
    setAntialiasing(true);
    connect(this, &WaveformItem::appearanceChanged, this, [this] { update(); });
}

void WaveformItem::setPeaks(const QByteArray &peaks)
{
    if (m_peaks == peaks) return;
    m_peaks = peaks;
    emit appearanceChanged();
}

void WaveformItem::setBucketMs(int bucketMs)
{
    if (m_bucketMs == bucketMs || bucketMs <= 0) return;
    m_bucketMs = bucketMs;
    emit appearanceChanged();
}

void WaveformItem::setDurationMs(double durationMs)
{
    if (qFuzzyCompare(m_durationMs, durationMs)) return;
    m_durationMs = durationMs;
    emit appearanceChanged();
}

void WaveformItem::setColor(const QColor &color)
{
    if (m_color == color) return;
    m_color = color;
    emit appearanceChanged();
}

void WaveformItem::setBarWidth(double width)
{
    if (qFuzzyCompare(m_barWidth, width) || width <= 0) return;
    m_barWidth = width;
    emit appearanceChanged();
}

void WaveformItem::setBarGap(double gap)
{
    if (qFuzzyCompare(m_barGap, gap) || gap < 0) return;
    m_barGap = gap;
    emit appearanceChanged();
}

QList<double> WaveformItem::bars(const QByteArray &peaks, int bucketMs, double durationMs, int count)
{
    QList<double> out;
    if (peaks.isEmpty() || bucketMs <= 0 || count <= 0) return out;
    const double span = durationMs > 0 ? durationMs : double(peaks.size()) * bucketMs;
    out.reserve(count);
    for (int bar = 0; bar < count; ++bar) {
        const auto from = qsizetype(std::floor(span * bar / count / bucketMs));
        const auto to = std::max(from + 1, qsizetype(std::ceil(span * (bar + 1) / count / bucketMs)));
        int loudest = 0;
        for (qsizetype at = from; at < std::min(to, peaks.size()); ++at) {
            loudest = std::max(loudest, int(quint8(peaks.at(at))));
        }
        if (loudest == 0) {
            out.append(-1);
            continue;
        }
        // squared, so the loud and the quiet parts stand apart
        const double level = (loudest - 1) / 254.0;
        out.append(level * level);
    }
    return out;
}

void WaveformItem::paint(QPainter *painter)
{
    const double pitch = m_barWidth + m_barGap;
    const int count = int((width() + m_barGap) / pitch);
    const QList<double> heights = bars(m_peaks, m_bucketMs, m_durationMs, count);
    if (heights.isEmpty()) return;
    painter->setRenderHint(QPainter::Antialiasing);
    painter->setPen(Qt::NoPen);
    const double middle = height() / 2;
    const double radius = m_barWidth / 2;
    for (int bar = 0; bar < heights.size(); ++bar) {
        const double x = bar * pitch;
        if (heights.at(bar) < 0) {
            // not heard yet: the line it will fill
            QColor faint = m_color;
            faint.setAlphaF(m_color.alphaF() * 0.35);
            painter->setBrush(faint);
            painter->drawRoundedRect(QRectF(x, middle - 1, m_barWidth, 2), 1, 1);
            continue;
        }
        const double tall = std::max(m_barWidth, heights.at(bar) * height());
        painter->setBrush(m_color);
        painter->drawRoundedRect(QRectF(x, middle - tall / 2, m_barWidth, tall), radius, radius);
    }
}

} // namespace swiftify
