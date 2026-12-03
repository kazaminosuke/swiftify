// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QByteArray>
#include <QIODevice>

#include <optional>

namespace swiftify {

/// The rest of `device` when it holds at most `maxBytes`, or nothing when it
/// holds more or changes while being read.
///
/// QIODevice::read(n) sizes its buffer for n before reading, and QByteArray
/// rounds that up and keeps it, so `read(limit + 1)` holds about twice the
/// limit even for a few bytes of data. This reads only what the device says
/// it has: the remaining size of a file, or what a finished reply buffered.
inline std::optional<QByteArray> readBounded(QIODevice &device, qint64 maxBytes)
{
    const qint64 available = device.isSequential() ? device.bytesAvailable() : device.size() - device.pos();
    if (available < 0 || available > maxBytes) return std::nullopt;
    QByteArray data = device.read(available);
    if (data.size() != available || !device.atEnd()) return std::nullopt;
    return data;
}

} // namespace swiftify
