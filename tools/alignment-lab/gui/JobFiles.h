// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QtTypes>

namespace swiftify::alignment {

inline constexpr char InputName[] = "input.json";
inline constexpr char ResultName[] = "result.ttml";
inline constexpr qsizetype MaxLyrics = 64 * 1024;
inline constexpr qsizetype MaxInput = 512 * 1024;
inline constexpr qsizetype MaxResult = 512 * 1024;

} // namespace swiftify::alignment
