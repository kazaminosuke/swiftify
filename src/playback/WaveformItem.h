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

#include <QByteArray>
#include <QColor>
#include <QQuickPaintedItem>
#include <QtQmlIntegration/qqmlintegration.h>

namespace swiftify {

/// a song's waveform as bars, mirrored about the middle: a bar's height is
/// the loudest of the 50 ms steps under it. Steps not heard yet show as a
/// thin line
class WaveformItem : public QQuickPaintedItem {
    Q_OBJECT
    QML_NAMED_ELEMENT(WaveformView)

    Q_PROPERTY(QByteArray peaks READ peaks WRITE setPeaks NOTIFY appearanceChanged FINAL)
    Q_PROPERTY(int bucketMs READ bucketMs WRITE setBucketMs NOTIFY appearanceChanged FINAL)
    /// the song's length; the waveform's own when 0
    Q_PROPERTY(double durationMs READ durationMs WRITE setDurationMs NOTIFY appearanceChanged FINAL)
    Q_PROPERTY(QColor color READ color WRITE setColor NOTIFY appearanceChanged FINAL)
    Q_PROPERTY(double barWidth READ barWidth WRITE setBarWidth NOTIFY appearanceChanged FINAL)
    Q_PROPERTY(double barGap READ barGap WRITE setBarGap NOTIFY appearanceChanged FINAL)

public:
    explicit WaveformItem(QQuickItem *parent = nullptr);

    QByteArray peaks() const { return m_peaks; }
    void setPeaks(const QByteArray &peaks);
    int bucketMs() const { return m_bucketMs; }
    void setBucketMs(int bucketMs);
    double durationMs() const { return m_durationMs; }
    void setDurationMs(double durationMs);
    QColor color() const { return m_color; }
    void setColor(const QColor &color);
    double barWidth() const { return m_barWidth; }
    void setBarWidth(double width);
    double barGap() const { return m_barGap; }
    void setBarGap(double gap);

    /// each bar's height from 0 to 1, or -1 where nothing under it is heard yet
    static QList<double> bars(const QByteArray &peaks, int bucketMs, double durationMs, int count);

    void paint(QPainter *painter) override;

signals:
    void appearanceChanged();

private:
    QByteArray m_peaks;
    int m_bucketMs = 50;
    double m_durationMs = 0;
    QColor m_color = Qt::white;
    double m_barWidth = 2.5;
    double m_barGap = 1.5;
};

} // namespace swiftify
