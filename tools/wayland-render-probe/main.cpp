// SPDX-License-Identifier: GPL-3.0-or-later

#include "WindowRenderTrace.h"

#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickView>
#include <QTimer>

#include <cstdlib>
#include <memory>

namespace {

// Exercise an explicit unmap/remap. Moving a mapped Wayland window to another
// workspace remains a separate compositor test.
void checkRemap(QQuickView &view)
{
    enum class Phase { FirstFrame, Hidden, Remapped, Updated };
    const auto phase = std::make_shared<Phase>(Phase::FirstFrame);
    QObject::connect(&view, &QQuickWindow::frameSwapped, &view,
                     [&view, phase] {
        if (!view.isExposed()) {
            return;
        }
        switch (*phase) {
        case Phase::FirstFrame:
            *phase = Phase::Hidden;
            view.hide();
            QTimer::singleShot(100, &view, [&view, phase] {
                if (view.isVisible() || view.isExposed()) {
                    qCritical("Hidden window stayed exposed");
                    QCoreApplication::exit(EXIT_FAILURE);
                    return;
                }
                *phase = Phase::Remapped;
                view.show();
            });
            break;
        case Phase::Hidden:
            break;
        case Phase::Remapped:
            *phase = Phase::Updated;
            view.rootObject()->setProperty("changes", 1);
            break;
        case Phase::Updated:
            qInfo("PASS: first frame, unmap, remap, and updated frame");
            QCoreApplication::quit();
            break;
        }
    }, Qt::QueuedConnection);
    QTimer::singleShot(6000, &view, [] {
        qCritical("Timed out waiting for a frame during remap");
        QCoreApplication::exit(EXIT_FAILURE);
    });
}

} // namespace

int main(int argc, char *argv[])
{
    QGuiApplication app(argc, argv);
    QGuiApplication::setDesktopFileName(QStringLiteral("swiftify-render-probe"));
    QGuiApplication::setQuitOnLastWindowClosed(false);
    QQuickView view;
    view.setTitle(QStringLiteral("Swiftify render probe"));
    view.setResizeMode(QQuickView::SizeRootObjectToView);
    view.setSource(QUrl(QStringLiteral("qrc:/Probe.qml")));
    if (view.status() != QQuickView::Ready) {
        return EXIT_FAILURE;
    }
    swiftify::traceWindowRendering(&view);
    if (app.arguments().contains(QStringLiteral("--check-remap"))) {
        checkRemap(view);
    }
    view.show();
    return app.exec();
}
