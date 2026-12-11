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

#include "render/LyricTextItem.h"

#include <QQuickWindow>
#include <QSGGeometry>
#include <QSGNode>
#include <QSGTextNode>
#include <QFontInfo>
#include <QFontMetricsF>
#include <QTextOption>

#include <algorithm>
#include <cmath>
#include <utility>

namespace swiftify {

namespace {

class SweepClip : public QSGOpacityNode {
public:
    SweepClip()
    {
        auto *geometry = new QSGGeometry(QSGGeometry::defaultAttributes_Point2D(), 4);
        geometry->setDrawingMode(QSGGeometry::DrawTriangleStrip);
        clip->setGeometry(geometry);
        clip->setFlag(QSGNode::OwnsGeometry);
        clip->setIsRectangular(true);
        appendChildNode(clip);
    }

    void reveal(const QRectF &rect, qreal opacity = 1)
    {
        setOpacity(rect.isEmpty() ? 0 : opacity);
        if (rect.isEmpty() || rect == clip->clipRect()) return;
        clip->setClipRect(rect);
        QSGGeometry::updateRectGeometry(clip->geometry(), rect);
        clip->markDirty(QSGNode::DirtyGeometry);
    }

    QSGClipNode *clip = new QSGClipNode;
};

/// the sweep's edge is this many steps from bright to not
constexpr int EdgeSteps = 7;

struct TextNodes : QSGNode {
    explicit TextNodes(quint64 generation) : revision(generation) {}
    quint64 revision;
    /// for each row what is sung of it, then the steps of the edge
    QList<SweepClip *> sweeps;
};

} // namespace

LyricTextItem::LyricTextItem(QQuickItem *parent) : QQuickItem(parent)
{
    setFlag(ItemHasContents);
    m_layout.setCacheEnabled(true);
    QTextOption option;
    option.setWrapMode(QTextOption::WrapAtWordBoundaryOrAnywhere);
    m_layout.setTextOption(option);
}

void LyricTextItem::setText(const QString &text)
{
    if (m_text == text) return;
    m_text = text;
    relayout();
    emit textChanged();
}

void LyricTextItem::setFont(const QFont &font)
{
    if (m_font == font) return;
    m_font = font;
    relayout();
    emit fontChanged();
}

void LyricTextItem::setColor(const QColor &color)
{
    if (m_color == color) return;
    m_color = color;
    invalidateNodes();
    emit colorsChanged();
}

void LyricTextItem::setUpcomingColor(const QColor &color)
{
    if (m_upcoming == color) return;
    m_upcoming = color;
    if (!m_runs.isEmpty()) invalidateNodes();
    emit colorsChanged();
}

void LyricTextItem::setModel(LyricsModel *model)
{
    if (m_model == model) return;
    if (m_model) disconnect(m_model, nullptr, this, nullptr);
    m_model = model;
    if (model) {
        connect(model, &LyricsModel::modelReset, this, &LyricTextItem::updateTimings);
        connect(model, &QObject::destroyed, this, &LyricTextItem::updateTimings);
    }
    updateTimings();
    emit modelChanged();
}

void LyricTextItem::setTimedRow(int row)
{
    if (m_timedRow == row) return;
    m_timedRow = row;
    updateTimings();
    emit timedRowChanged();
}

void LyricTextItem::setBackground(bool background)
{
    if (m_background == background) return;
    m_background = background;
    updateTimings();
    emit backgroundChanged();
}

void LyricTextItem::setHorizontalAlignment(Qt::Alignment alignment)
{
    alignment &= Qt::AlignHorizontal_Mask;
    if (m_alignment == alignment) return;
    m_alignment = alignment;
    relayout();
    emit horizontalAlignmentChanged();
}

void LyricTextItem::setPositionMs(qreal positionMs)
{
    if (!std::isfinite(positionMs) || m_positionMs == positionMs) return;
    const qreal previous = sungAdvance();
    m_positionMs = positionMs;
    if (std::abs(previous - sungAdvance()) >= 0.001) update();
    emit positionChanged();
}

void LyricTextItem::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    QQuickItem::geometryChange(newGeometry, oldGeometry);
    if (newGeometry.width() != oldGeometry.width()) relayout();
}

void LyricTextItem::setRuby(const QVariantList &ruby)
{
    if (m_ruby == ruby) return;
    m_ruby = ruby;
    relayout();
    emit rubyChanged();
}

/// how tall the kana are beside the words they are over
static constexpr qreal RubyScale = 0.44;

void LyricTextItem::relayout()
{
    m_layout.clearLayout();
    m_kana.clear();
    m_layout.setFont(m_font);
    QTextOption option = m_layout.textOption();
    option.setAlignment(m_alignment);
    m_layout.setTextOption(option);
    m_layout.setText(QString(m_text).replace(u'\n', QChar::LineSeparator));
    m_rows.clear();
    qreal height = 0;
    qreal advance = 0;
    QFont small = m_font;
    if (m_font.pixelSize() > 0) small.setPixelSize(std::max(1, qRound(m_font.pixelSize() * RubyScale)));
    else small.setPointSizeF(std::max(1.0, m_font.pointSizeF() * RubyScale));
    // every row makes the room, so that the rows of a line stay even
    const qreal over = m_ruby.size() >= 3 ? std::ceil(QFontMetricsF(small).height() * 0.9) : 0;
    if (!m_text.isEmpty() && width() > 0) {
        m_layout.beginLayout();
        for (QTextLine line = m_layout.createLine(); line.isValid(); line = m_layout.createLine()) {
            line.setLineWidth(width());
            height += over;
            line.setPosition(QPointF(0, height));
            const qreal rowAdvance = line.horizontalAdvance();
            const qreal rowHeight = std::ceil(line.height());
            // the aligned start of the row's glyphs
            const qreal rowX = line.naturalTextRect().x();
            m_rows.append({line.textStart() + line.textLength(), advance, rowAdvance, rowX, height, rowHeight});
            advance += rowAdvance;
            height += rowHeight;
        }
        m_layout.endLayout();
    }
    if (over > 0) layRuby(small, over);
    setImplicitHeight(height);
    updateTimings();
    emit layoutChanged();
}

void LyricTextItem::layRuby(const QFont &font, qreal over)
{
    for (qsizetype index = 0; index + 2 < m_ruby.size(); index += 3) {
        const int at = m_ruby.at(index).toInt();
        const int end = at + m_ruby.at(index + 1).toInt();
        const QString kana = m_ruby.at(index + 2).toString();
        if (at < 0 || end <= at || end > m_text.size() || kana.isEmpty()) continue;
        // a word broken over two rows has its kana where it begins
        const auto line = m_layout.lineForTextPosition(at);
        if (!line.isValid()) continue;
        const qreal from = line.cursorToX(at);
        const qreal to = line.cursorToX(std::min(end, line.textStart() + line.textLength()));
        auto layout = std::make_shared<QTextLayout>(kana, font);
        layout->beginLayout();
        auto row = layout->createLine();
        row.setLineWidth(1 << 20);
        layout->endLayout();
        const qreal wide = row.naturalTextWidth();
        const qreal x = std::clamp((from + to - wide) / 2, qreal(0), std::max(qreal(0), width() - wide));
        m_kana.append({std::move(layout), QPointF(x, line.y() - over + 1)});
    }
}

qreal LyricTextItem::advanceAt(int cursor) const
{
    const auto row = std::lower_bound(m_rows.cbegin(), m_rows.cend(), cursor,
        [](const VisualRow &line, int offset) { return line.textEnd < offset; });
    if (row == m_rows.cend()) return 0;
    if (cursor == row->textEnd) return row->advanceBefore + row->advance;
    const auto line = m_layout.lineAt(int(row - m_rows.cbegin()));
    return row->advanceBefore + std::clamp(line.cursorToX(cursor) - row->x, qreal(0), row->advance);
}

void LyricTextItem::updateTimings()
{
    m_runs.clear();
    const auto *line = m_model ? m_model->lineAt(m_timedRow) : nullptr;
    const QString *cuedText = line ? (m_background ? &line->background : &line->words) : nullptr;
    if (line && *cuedText == m_text && !m_rows.isEmpty()) {
        for (const auto &word : m_background ? line->backgroundTimings : line->timings) {
            if (word.endTimeMs <= word.startTimeMs || word.offset < 0 || word.length <= 0
                || word.offset + word.length > m_text.size()) continue;
            const qreal from = advanceAt(int(word.offset));
            const qreal to = advanceAt(int(word.offset + word.length));
            if (to <= from) continue;
            if (!m_runs.isEmpty() && m_runs.last().beginMs == word.startTimeMs
                && m_runs.last().endMs == word.endTimeMs) {
                m_runs.last().to = std::max(m_runs.last().to, to);
            } else {
                m_runs.append({word.startTimeMs, word.endTimeMs, from, to});
            }
        }
    }
    invalidateNodes();
}

void LyricTextItem::invalidateNodes()
{
    ++m_revision;
    update();
}

qreal LyricTextItem::sungAdvance() const
{
    const auto next = std::upper_bound(m_runs.cbegin(), m_runs.cend(), m_positionMs,
        [](qreal position, const Run &run) { return position < run.beginMs; });
    if (next == m_runs.cbegin()) return 0;
    const auto &current = *std::prev(next);
    const qreal progress = std::clamp((m_positionMs - current.beginMs) / (current.endMs - current.beginMs),
                                      qreal(0), qreal(1));
    return std::lerp(current.from, current.to, progress);
}

QSGNode *LyricTextItem::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    auto *nodes = static_cast<TextNodes *>(oldNode);
    if (m_rows.isEmpty()) {
        delete nodes;
        return nullptr;
    }
    const bool timed = !m_runs.isEmpty();
    if (!nodes || nodes->revision != m_revision) {
        delete nodes;
        auto *base = window()->createTextNode();
        if (!base) return nullptr;
        nodes = new TextNodes(m_revision);
        base->setColor(timed ? m_upcoming : m_color);
        base->addTextLayout({}, &m_layout);
        for (const auto &kana : std::as_const(m_kana)) base->addTextLayout(kana.at, kana.layout.get());
        nodes->appendChildNode(base);
        if (timed) {
            for (int index = 0; index < m_rows.size(); ++index) {
                // the kana over the row are sung with it
                const qreal above = index > 0 ? m_rows.at(index - 1).y + m_rows.at(index - 1).height : 0;
                for (int step = 0; step <= EdgeSteps; ++step) {
                    auto *sweep = new SweepClip;
                    auto *bright = window()->createTextNode();
                    bright->setColor(m_color);
                    bright->addTextLayout({}, &m_layout, -1, -1, index, 1);
                    for (const auto &kana : std::as_const(m_kana)) {
                        if (kana.at.y() >= above - 1 && kana.at.y() < m_rows.at(index).y) bright->addTextLayout(kana.at, kana.layout.get());
                    }
                    sweep->clip->appendChildNode(bright);
                    nodes->appendChildNode(sweep);
                    nodes->sweeps.append(sweep);
                }
            }
        }
    }
    const qreal sung = sungAdvance();
    const qreal softness = QFontInfo(m_font).pixelSize() * 0.8;
    for (qsizetype index = 0; index * (EdgeSteps + 1) < nodes->sweeps.size(); ++index) {
        auto *const *sweep = nodes->sweeps.constData() + index * (EdgeSteps + 1);
        const auto &row = m_rows.at(index);
        const qreal sungHere = std::clamp(sung - row.advanceBefore, qreal(0), row.advance);
        const qreal top = index > 0 ? m_rows.at(index - 1).y + m_rows.at(index - 1).height : 0;
        const qreal height = row.y + row.height - top;
        // the edge is soft, drawing in to nothing at either end of the row
        const qreal edge = std::min({softness, 2 * sungHere, 2 * (row.advance - sungHere)});
        const qreal from = row.x + sungHere - edge / 2;
        // Include glyph overhang at the outer edges of a fully sung row.
        const qreal bright = sungHere >= row.advance ? width() - row.x + 2 : sungHere - edge / 2;
        (*sweep)->reveal(sungHere > 0 ? QRectF(row.x - 2, top, bright + 2, height) : QRectF{});
        for (int step = 0; step < EdgeSteps; ++step) {
            const bool shown = sungHere > 0 && sungHere < row.advance && edge > 0.5;
            sweep[step + 1]->reveal(shown ? QRectF(from + edge * step / EdgeSteps, top, edge / EdgeSteps, height) : QRectF{},
                         1 - (step + 0.5) / EdgeSteps);
        }
    }
    return nodes;
}

} // namespace swiftify
