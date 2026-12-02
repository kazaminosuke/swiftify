// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

class QQuickWindow;

namespace swiftify {

// Observe Qt's rendering lifecycle without requesting extra frames.
void traceWindowRendering(QQuickWindow *window);

} // namespace swiftify
