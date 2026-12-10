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

#include <QList>
#include <QString>

namespace swiftify {

/// a filter of a parametric profile, as Equalizer APO and AutoEq write them
struct ParametricFilter {
    enum Kind { Peaking = 0, LowShelf = 1, HighShelf = 2, LowPass = 3, HighPass = 4 };
    Kind kind = Peaking;
    double frequency = 1000;
    double gainDb = 0;
    double q = 0.707;

    bool operator==(const ParametricFilter &) const = default;
};

struct ParametricProfile {
    double preampDb = 0;
    QList<ParametricFilter> filters;
    /// empty when the text read as a profile
    QString error;
};

/// reads the parametric part of an Equalizer APO configuration, which is
/// what AutoEq's ParametricEQ.txt is: a Preamp line and Filter lines of
/// PK, LS(C), HS(C), LP and HP filters with Fc, Gain and Q. filters that
/// are OFF, comments and other commands are passed over
ParametricProfile parseParametricProfile(const QString &text);

} // namespace swiftify
