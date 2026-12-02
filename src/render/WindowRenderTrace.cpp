// SPDX-License-Identifier: GPL-3.0-or-later

#include "WindowRenderTrace.h"

#include <QDateTime>
#include <QDebug>
#include <QEvent>
#include <QGuiApplication>
#include <QLoggingCategory>
#include <QPlatformSurfaceEvent>
#include <QQuickWindow>
#include <QScreen>
#include <QVariant>

#include <atomic>
#include <memory>

namespace swiftify {

namespace {

Q_LOGGING_CATEGORY(renderTrace, "swiftify.render.trace")

struct FrameCounts {
    std::atomic<quint64> updateRequests = 0;
    std::atomic<quint64> synchronized = 0;
    std::atomic<quint64> rendered = 0;
    std::atomic<quint64> swapped = 0;
    std::atomic<qint64> lastSwapMs = 0;
    std::atomic_bool reportNextSwap = true;

    void report(const char *event, const QQuickWindow *window = nullptr) const
    {
        if (!renderTrace().isInfoEnabled()) {
            return;
        }
        auto line = QMessageLogger(__FILE__, __LINE__, Q_FUNC_INFO, renderTrace().categoryName()).info().nospace();
        line << event
            << " epoch_ms=" << QDateTime::currentMSecsSinceEpoch()
            << " update=" << updateRequests.load(std::memory_order_relaxed)
            << " sync=" << synchronized.load(std::memory_order_relaxed)
            << " render=" << rendered.load(std::memory_order_relaxed)
            << " swap=" << swapped.load(std::memory_order_relaxed)
            << " last_swap_epoch_ms=" << lastSwapMs.load(std::memory_order_relaxed);
        if (window) {
            // Read window properties only on the GUI thread. The last three
            // properties belong to Swiftify's QML, not to QQuickWindow.
            line << " geometry=" << window->geometry()
                << " visible=" << window->isVisible() << " exposed=" << window->isExposed()
                << " active=" << window->isActive() << " visibility=" << window->visibility()
                << " screen=" << (window->screen() ? window->screen()->name() : QString())
                << " dpr=" << window->devicePixelRatio()
                << " onScreen=" << window->property("onScreen")
                << " zoom=" << window->property("zoom")
                << " immersiveReveal=" << window->property("immersiveReveal");
        }
    }
};

class WindowRenderTrace final : public QObject {
public:
    explicit WindowRenderTrace(QQuickWindow *window)
        : QObject(window), m_window(window)
    {
        // Qt can emit these from a render thread. Only the counters are shared
        // with the GUI thread. The connections keep them alive through teardown.
        connect(window, &QQuickWindow::beforeSynchronizing, window, [frames = m_frames] {
            frames->synchronized.fetch_add(1, std::memory_order_relaxed);
        }, Qt::DirectConnection);
        connect(window, &QQuickWindow::afterRendering, window, [frames = m_frames] {
            frames->rendered.fetch_add(1, std::memory_order_relaxed);
        }, Qt::DirectConnection);
        connect(window, &QQuickWindow::frameSwapped, window, [frames = m_frames] {
            frames->swapped.fetch_add(1, std::memory_order_relaxed);
            frames->lastSwapMs.store(QDateTime::currentMSecsSinceEpoch(), std::memory_order_relaxed);
            if (frames->reportNextSwap.exchange(false, std::memory_order_relaxed)) {
                frames->report("first-swap-after-window-event");
            }
        }, Qt::DirectConnection);
        connect(window, &QQuickWindow::sceneGraphInitialized, window, [frames = m_frames] {
            frames->report("scene-graph-initialized");
        }, Qt::DirectConnection);
        connect(window, &QQuickWindow::sceneGraphInvalidated, window, [frames = m_frames] {
            frames->report("scene-graph-invalidated");
        }, Qt::DirectConnection);

        window->installEventFilter(this);
        connect(window, &QWindow::screenChanged, this, [this] { windowEvent("screen-changed"); });
        connect(window, &QWindow::visibilityChanged, this, [this] { windowEvent("visibility-changed"); });
        qCInfo(renderTrace) << "Qt" << qVersion() << "QPA" << QGuiApplication::platformName();
        windowEvent("attached");
    }

private:
    bool eventFilter(QObject *, QEvent *event) override
    {
        switch (event->type()) {
        case QEvent::PlatformSurface:
            windowEvent(static_cast<QPlatformSurfaceEvent *>(event)->surfaceEventType()
                        == QPlatformSurfaceEvent::SurfaceCreated ? "surface-created" : "surface-destroying");
            break;
        case QEvent::Expose: windowEvent("expose"); break;
        case QEvent::Move: windowEvent("move"); break;
        case QEvent::Resize: windowEvent("resize"); break;
        case QEvent::UpdateRequest:
            m_frames->updateRequests.fetch_add(1, std::memory_order_relaxed);
            break;
        case QEvent::WindowActivate: windowEvent("activate"); break;
        case QEvent::WindowDeactivate: windowEvent("deactivate"); break;
        case QEvent::MouseButtonPress: windowEvent("mouse-press"); break;
        case QEvent::KeyPress: windowEvent("key-press"); break;
        default: break;
        }
        return false;
    }

    void windowEvent(const char *event) const
    {
        m_frames->reportNextSwap.store(true, std::memory_order_relaxed);
        m_frames->report(event, m_window);
    }

    QQuickWindow *const m_window;
    const std::shared_ptr<FrameCounts> m_frames = std::make_shared<FrameCounts>();
};

} // namespace

void traceWindowRendering(QQuickWindow *window)
{
    new WindowRenderTrace(window);
}

} // namespace swiftify
