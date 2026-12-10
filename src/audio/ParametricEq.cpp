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

#include "audio/ParametricEq.h"

#include <QCoreApplication>
#include <QHash>
#include <QRegularExpression>

#include <algorithm>
#include <cmath>
#include <optional>

namespace swiftify {

namespace {

constexpr qsizetype kMostFilters = 32;

std::optional<ParametricFilter::Kind> kindNamed(const QString &name)
{
    // Equalizer APO's names; the C, Q and plain forms differ only in how a
    // missing Q is filled in, which AutoEq never leaves out
    static const QHash<QString, ParametricFilter::Kind> kinds {
        {QStringLiteral("PK"), ParametricFilter::Peaking},
        {QStringLiteral("PEQ"), ParametricFilter::Peaking},
        {QStringLiteral("LS"), ParametricFilter::LowShelf},
        {QStringLiteral("LSC"), ParametricFilter::LowShelf},
        {QStringLiteral("LSQ"), ParametricFilter::LowShelf},
        {QStringLiteral("HS"), ParametricFilter::HighShelf},
        {QStringLiteral("HSC"), ParametricFilter::HighShelf},
        {QStringLiteral("HSQ"), ParametricFilter::HighShelf},
        {QStringLiteral("LP"), ParametricFilter::LowPass},
        {QStringLiteral("LPQ"), ParametricFilter::LowPass},
        {QStringLiteral("HP"), ParametricFilter::HighPass},
        {QStringLiteral("HPQ"), ParametricFilter::HighPass},
    };
    const auto found = kinds.constFind(name.toUpper());
    if (found == kinds.cend()) return std::nullopt;
    return *found;
}

/// the number after `key` in a filter line, scaled by a k before its unit
std::optional<double> valueAfter(const QStringList &words, const QString &key)
{
    for (qsizetype index = 0; index + 1 < words.size(); ++index) {
        if (words.at(index).compare(key, Qt::CaseInsensitive) != 0) continue;
        bool ok = false;
        double value = QString(words.at(index + 1)).replace(u',', u'.').toDouble(&ok);
        if (!ok || !std::isfinite(value)) return std::nullopt;
        if (index + 2 < words.size() && words.at(index + 2).compare(QLatin1StringView("kHz"), Qt::CaseInsensitive) == 0) {
            value *= 1000;
        }
        return value;
    }
    return std::nullopt;
}

} // namespace

ParametricProfile parseParametricProfile(const QString &text)
{
    ParametricProfile profile;
    static const QRegularExpression space(QStringLiteral("\\s+"));
    bool sawFilter = false;
    for (QString line : text.split(u'\n')) {
        line = line.section(u'#', 0, 0).trimmed();
        if (line.isEmpty()) continue;
        const qsizetype colon = line.indexOf(u':');
        if (colon < 0) continue;
        const QString command = line.left(colon).trimmed();
        const QStringList words = line.mid(colon + 1).trimmed().split(space, Qt::SkipEmptyParts);
        if (command.compare(QLatin1StringView("Preamp"), Qt::CaseInsensitive) == 0) {
            bool ok = false;
            const double preamp = words.value(0).toDouble(&ok);
            if (ok && std::isfinite(preamp)) profile.preampDb = std::clamp(preamp, -30.0, 30.0);
            continue;
        }
        if (!command.startsWith(QLatin1StringView("Filter"), Qt::CaseInsensitive)) continue;
        sawFilter = true;
        if (words.size() < 2 || words.at(0).compare(QLatin1StringView("ON"), Qt::CaseInsensitive) != 0) continue;
        const auto kind = kindNamed(words.at(1));
        const auto frequency = valueAfter(words, QStringLiteral("Fc"));
        if (!kind || !frequency || *frequency < 10 || *frequency > 24'000) continue;
        ParametricFilter filter;
        filter.kind = *kind;
        filter.frequency = *frequency;
        filter.gainDb = std::clamp(valueAfter(words, QStringLiteral("Gain")).value_or(0.0), -30.0, 30.0);
        filter.q = std::clamp(valueAfter(words, QStringLiteral("Q")).value_or(0.707), 0.05, 20.0);
        const bool shapesLevel = filter.kind == ParametricFilter::LowPass || filter.kind == ParametricFilter::HighPass;
        if (!shapesLevel && std::abs(filter.gainDb) < 0.01) continue;
        if (profile.filters.size() == kMostFilters) {
            profile.error = QCoreApplication::translate("ParametricEq", "The profile has more than %1 filters.").arg(kMostFilters);
            return profile;
        }
        profile.filters.append(filter);
    }
    if (profile.filters.isEmpty()) {
        profile.error = sawFilter
            ? QCoreApplication::translate("ParametricEq", "None of the profile's filters can be used.")
            : QCoreApplication::translate("ParametricEq", "This is not a parametric equalizer profile.");
    }
    return profile;
}

} // namespace swiftify
