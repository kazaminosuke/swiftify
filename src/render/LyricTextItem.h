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

#include "playback/Lyrics.h"

#include <QColor>
#include <QFont>
#include <QPointer>
#include <QQuickItem>
#include <QTextLayout>
#include <QVariantList>

#include <memory>

namespace swiftify {

/// Shapes text once. The active line can reveal the same glyphs behind
/// per-row clips, including when a timed run crosses a wrap boundary.
class LyricTextItem : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT

    Q_PROPERTY(QString text READ text WRITE setText NOTIFY textChanged FINAL)
    Q_PROPERTY(QFont font READ font WRITE setFont NOTIFY fontChanged FINAL)
    Q_PROPERTY(QColor color READ color WRITE setColor NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QColor upcomingColor READ upcomingColor WRITE setUpcomingColor NOTIFY colorsChanged FINAL)
    Q_PROPERTY(swiftify::LyricsModel *model READ model WRITE setModel NOTIFY modelChanged FINAL)
    Q_PROPERTY(int timedRow READ timedRow WRITE setTimedRow NOTIFY timedRowChanged FINAL)
    Q_PROPERTY(qreal positionMs READ positionMs WRITE setPositionMs NOTIFY positionChanged FINAL)
    Q_PROPERTY(int lineCount READ lineCount NOTIFY layoutChanged FINAL)
    /// sweep the row's backing vocal instead of its lead vocal
    Q_PROPERTY(bool background READ background WRITE setBackground NOTIFY backgroundChanged FINAL)
    /// kana over the kanji: at, length (in UTF-16 units) and kana by turns
    Q_PROPERTY(QVariantList ruby READ ruby WRITE setRuby NOTIFY rubyChanged FINAL)
    Q_PROPERTY(Qt::Alignment horizontalAlignment READ horizontalAlignment WRITE setHorizontalAlignment
                   NOTIFY horizontalAlignmentChanged FINAL)

public:
    explicit LyricTextItem(QQuickItem *parent = nullptr);

    QString text() const { return m_text; }
    void setText(const QString &text);
    QFont font() const { return m_font; }
    void setFont(const QFont &font);
    QColor color() const { return m_color; }
    void setColor(const QColor &color);
    QColor upcomingColor() const { return m_upcoming; }
    void setUpcomingColor(const QColor &color);
    LyricsModel *model() const { return m_model; }
    void setModel(LyricsModel *model);
    int timedRow() const { return m_timedRow; }
    void setTimedRow(int row);
    qreal positionMs() const { return m_positionMs; }
    void setPositionMs(qreal positionMs);
    int lineCount() const { return m_layout.lineCount(); }
    bool background() const { return m_background; }
    void setBackground(bool background);
    QVariantList ruby() const { return m_ruby; }
    void setRuby(const QVariantList &ruby);
    Qt::Alignment horizontalAlignment() const { return m_alignment; }
    void setHorizontalAlignment(Qt::Alignment alignment);

signals:
    void textChanged();
    void fontChanged();
    void colorsChanged();
    void modelChanged();
    void timedRowChanged();
    void positionChanged();
    void layoutChanged();
    void backgroundChanged();
    void horizontalAlignmentChanged();
    void rubyChanged();

protected:
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *) override;

private:
    void relayout();
    void layRuby(const QFont &font, qreal over);
    void updateTimings();
    void invalidateNodes();
    qreal advanceAt(int cursor) const;
    qreal sungAdvance() const;

    struct VisualRow {
        int textEnd;
        qreal advanceBefore;
        qreal advance;
        qreal x;
        qreal y;
        qreal height;
    };
    struct Run {
        quint32 beginMs;
        quint32 endMs;
        qreal from;
        qreal to;
    };

    QString m_text;
    QFont m_font;
    QColor m_color = Qt::black;
    QColor m_upcoming = Qt::gray;
    QPointer<LyricsModel> m_model;
    QTextLayout m_layout;
    QVariantList m_ruby;
    /// the kana, each laid out by itself, where they go
    struct Kana {
        std::shared_ptr<QTextLayout> layout;
        QPointF at;
    };
    QList<Kana> m_kana;
    QList<VisualRow> m_rows;
    QList<Run> m_runs;
    int m_timedRow = -1;
    qreal m_positionMs = 0;
    bool m_background = false;
    Qt::Alignment m_alignment = Qt::AlignLeft;
    quint64 m_revision = 0;
};

} // namespace swiftify
