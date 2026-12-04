// SPDX-License-Identifier: GPL-3.0-or-later

#include "WaylandSuspendedState.h"

#include <QGuiApplication>
#include <QLoggingCategory>
#include <QQuickWindow>

#include <wayland-util.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <mutex>
#include <utility>
#include <vector>

Q_LOGGING_CATEGORY(lcSuspended, "swiftify.wayland.suspended", QtInfoMsg)

namespace swiftify::wayland {

namespace {

using Implementation = void (**)(void);
using Function = void (*)(void);

using ConfigureFn = void (*)(void *, wl_proxy *, int32_t, int32_t, wl_array *);
using CloseFn = void (*)(void *, wl_proxy *);
using BoundsFn = void (*)(void *, wl_proxy *, int32_t, int32_t);
using CapabilitiesFn = void (*)(void *, wl_proxy *, wl_array *);
using GlobalFn = void (*)(void *, wl_proxy *, uint32_t, const char *, uint32_t);
using GlobalRemoveFn = void (*)(void *, wl_proxy *, uint32_t);

constexpr std::size_t kToplevelEvents = 4;
constexpr std::size_t kRegistryEvents = 2;

// A listener table is static in the code that registers it (Qt's generated
// classes keep one for all their objects), so each table gets one slot and one
// wrapper for the process's life: nothing is kept per object, and nothing has
// to be freed when an object goes. The slot is published by `original`.
template <std::size_t Events>
struct Slot {
    std::atomic<Implementation> original {nullptr};
    SuspendedMode mode = SuspendedMode::Off;
    std::array<Function, Events> wrapper {};
};

constexpr std::size_t kToplevelSlots = 4;
constexpr std::size_t kRegistrySlots = 8;

std::array<Slot<kToplevelEvents>, kToplevelSlots> s_toplevels;
std::array<Slot<kRegistryEvents>, kRegistrySlots> s_registries;
std::mutex s_claimLock;

struct Counters {
    std::atomic<int> toplevelsWrapped {0};
    std::atomic<int> registriesWrapped {0};
    std::atomic<int> listenersLeft {0};
    std::atomic<int> configures {0};
    std::atomic<int> suspendedReceived {0};
    std::atomic<int> suspendedRemoved {0};
    std::atomic<int> versionsLowered {0};
};
Counters s_counters;

template <typename Fn>
Fn originalEvent(Implementation original, std::size_t index)
{
    return reinterpret_cast<Fn>(original[index]);
}

QString proxyName(const wl_proxy *proxy)
{
    return QStringLiteral("0x") + QString::number(reinterpret_cast<quintptr>(proxy), 16);
}

QString sizeName(int32_t width, int32_t height)
{
    return QString::number(width) + QLatin1Char('x') + QString::number(height);
}

void deliverConfigure(const Slot<kToplevelEvents> &slot, void *data, wl_proxy *proxy, int32_t width,
                      int32_t height, wl_array *states)
{
    const Implementation original = slot.original.load(std::memory_order_acquire);
    const auto configure = originalEvent<ConfigureFn>(original, 0);
    const std::size_t count = states ? states->size / sizeof(uint32_t) : 0;
    const auto *received = count ? static_cast<const uint32_t *>(states->data) : nullptr;
    const bool suspended = std::find(received, received + count, kSuspendedState) != received + count;

    s_counters.configures.fetch_add(1, std::memory_order_relaxed);
    if (suspended) {
        s_counters.suspendedReceived.fetch_add(1, std::memory_order_relaxed);
    }
    if (slot.mode != SuspendedMode::Strip || !suspended) {
        qCInfo(lcSuspended).noquote() << "configure" << proxyName(proxy) << sizeName(width, height)
                                      << "received [" << describeStates(received, count).c_str() << "] passed as received";
        configure(data, proxy, width, height, states);
        return;
    }

    // Qt reads the states while it handles the event and keeps none of them
    std::array<uint32_t, 32> local {};
    std::vector<uint32_t> spill;
    uint32_t *kept = local.data();
    if (count > local.size()) {
        spill.resize(count);
        kept = spill.data();
    }
    const std::size_t keptCount = copyWithoutSuspended(received, count, kept);
    wl_array filtered {keptCount * sizeof(uint32_t), keptCount * sizeof(uint32_t), kept};
    s_counters.suspendedRemoved.fetch_add(1, std::memory_order_relaxed);
    qCInfo(lcSuspended).noquote() << "configure" << proxyName(proxy) << sizeName(width, height)
                                  << "received [" << describeStates(received, count).c_str() << "] passed ["
                                  << describeStates(kept, keptCount).c_str() << "]";
    configure(data, proxy, width, height, &filtered);
}

template <std::size_t S>
void toplevelConfigure(void *data, wl_proxy *proxy, int32_t width, int32_t height, wl_array *states)
{
    deliverConfigure(s_toplevels[S], data, proxy, width, height, states);
}

template <std::size_t S>
void toplevelClose(void *data, wl_proxy *proxy)
{
    originalEvent<CloseFn>(s_toplevels[S].original.load(std::memory_order_acquire), 1)(data, proxy);
}

template <std::size_t S>
void toplevelBounds(void *data, wl_proxy *proxy, int32_t width, int32_t height)
{
    originalEvent<BoundsFn>(s_toplevels[S].original.load(std::memory_order_acquire), 2)(data, proxy, width, height);
}

template <std::size_t S>
void toplevelCapabilities(void *data, wl_proxy *proxy, wl_array *capabilities)
{
    originalEvent<CapabilitiesFn>(s_toplevels[S].original.load(std::memory_order_acquire), 3)(data, proxy,
                                                                                           capabilities);
}

template <std::size_t S>
void registryGlobal(void *data, wl_proxy *registry, uint32_t name, const char *interface, uint32_t version)
{
    const uint32_t offered = offeredVersion(interface, version);
    if (offered != version) {
        s_counters.versionsLowered.fetch_add(1, std::memory_order_relaxed);
        qCInfo(lcSuspended).noquote() << interface << "advertised at version" << version << "offered at version"
                                      << offered;
    }
    originalEvent<GlobalFn>(s_registries[S].original.load(std::memory_order_acquire), 0)(data, registry, name,
                                                                                      interface, offered);
}

template <std::size_t S>
void registryGlobalRemove(void *data, wl_proxy *registry, uint32_t name)
{
    originalEvent<GlobalRemoveFn>(s_registries[S].original.load(std::memory_order_acquire), 1)(data, registry,
                                                                                            name);
}

template <std::size_t... S>
auto toplevelWrappers(std::index_sequence<S...>)
{
    return std::array<std::array<Function, kToplevelEvents>, sizeof...(S)> {{
        std::array<Function, kToplevelEvents> {{
            reinterpret_cast<Function>(&toplevelConfigure<S>),
            reinterpret_cast<Function>(&toplevelClose<S>),
            reinterpret_cast<Function>(&toplevelBounds<S>),
            reinterpret_cast<Function>(&toplevelCapabilities<S>),
        }}...
    }};
}

template <std::size_t... S>
auto registryWrappers(std::index_sequence<S...>)
{
    return std::array<std::array<Function, kRegistryEvents>, sizeof...(S)> {{
        std::array<Function, kRegistryEvents> {{
            reinterpret_cast<Function>(&registryGlobal<S>),
            reinterpret_cast<Function>(&registryGlobalRemove<S>),
        }}...
    }};
}

// the wrapper for a table, from the slot it already has or a free one; null
// when all are taken, and the listener is then registered unwrapped
template <std::size_t Events, std::size_t Count>
Implementation claim(std::array<Slot<Events>, Count> &pool,
                     const std::array<std::array<Function, Events>, Count> &wrappers, Implementation original,
                     SuspendedMode mode)
{
    for (auto &slot : pool) {
        if (slot.original.load(std::memory_order_acquire) == original) {
            return slot.wrapper.data();
        }
    }
    const std::lock_guard lock(s_claimLock);
    for (std::size_t i = 0; i < Count; ++i) {
        auto &slot = pool[i];
        const Implementation taken = slot.original.load(std::memory_order_acquire);
        if (taken == original) {
            return slot.wrapper.data();
        }
        if (!taken) {
            slot.mode = mode;
            slot.wrapper = wrappers[i];
            slot.original.store(original, std::memory_order_release);
            return slot.wrapper.data();
        }
    }
    return nullptr;
}

const char *stateName(uint32_t state)
{
    switch (state) {
    case 1: return "maximized";
    case 2: return "fullscreen";
    case 3: return "resizing";
    case 4: return "activated";
    case 5: return "tiled_left";
    case 6: return "tiled_right";
    case 7: return "tiled_top";
    case 8: return "tiled_bottom";
    case 9: return "suspended";
    case 10: return "constrained_left";
    case 11: return "constrained_right";
    case 12: return "constrained_top";
    case 13: return "constrained_bottom";
    default: return nullptr;
    }
}

const char *modeName(SuspendedMode mode)
{
    switch (mode) {
    case SuspendedMode::Off: return "off";
    case SuspendedMode::Log: return "log";
    case SuspendedMode::Strip: return "strip";
    case SuspendedMode::XdgShellV5: return "xdg-v5";
    }
    return "off";
}

} // namespace

SuspendedSetting parseSuspendedSetting(const char *value)
{
    if (!value || !*value || std::strcmp(value, "off") == 0 || std::strcmp(value, "0") == 0) {
        return {};
    }
    if (std::strcmp(value, "log") == 0) {
        return {SuspendedMode::Log, true};
    }
    if (std::strcmp(value, "strip") == 0) {
        return {SuspendedMode::Strip, true};
    }
    if (std::strcmp(value, "xdg-v5") == 0) {
        return {SuspendedMode::XdgShellV5, true};
    }
    return {SuspendedMode::Off, false};
}

SuspendedSetting suspendedSetting()
{
    static const SuspendedSetting setting = parseSuspendedSetting(std::getenv("SWIFTIFY_WAYLAND_SUSPENDED"));
    return setting;
}

int addListener(const ProxyFunctions &functions, SuspendedMode mode, wl_proxy *proxy, Implementation implementation,
                void *data)
{
    if (mode == SuspendedMode::Off || !proxy || !implementation || !functions.proxyClass) {
        return functions.addListener(proxy, implementation, data);
    }
    const char *kind = functions.proxyClass(proxy);
    if (kind && std::strcmp(kind, "xdg_toplevel") == 0) {
        static const auto wrappers = toplevelWrappers(std::make_index_sequence<kToplevelSlots> {});
        const uint32_t version = functions.proxyVersion ? functions.proxyVersion(proxy) : 0;
        Implementation wrapper = version <= kNewestKnownToplevelVersion
            ? claim(s_toplevels, wrappers, implementation, mode) : nullptr;
        if (!wrapper) {
            s_counters.listenersLeft.fetch_add(1, std::memory_order_relaxed);
            qCWarning(lcSuspended).noquote() << "xdg_toplevel" << proxyName(proxy) << "at version" << version
                                             << "left as it is";
            return functions.addListener(proxy, implementation, data);
        }
        s_counters.toplevelsWrapped.fetch_add(1, std::memory_order_relaxed);
        qCInfo(lcSuspended).noquote() << "xdg_toplevel" << proxyName(proxy) << "at version" << version
                                      << "wrapped for" << modeName(mode);
        return functions.addListener(proxy, wrapper, data);
    }
    if (mode == SuspendedMode::XdgShellV5 && kind && std::strcmp(kind, "wl_registry") == 0) {
        static const auto wrappers = registryWrappers(std::make_index_sequence<kRegistrySlots> {});
        Implementation wrapper = claim(s_registries, wrappers, implementation, mode);
        if (!wrapper) {
            s_counters.listenersLeft.fetch_add(1, std::memory_order_relaxed);
            qCWarning(lcSuspended).noquote() << "wl_registry" << proxyName(proxy) << "left as it is";
            return functions.addListener(proxy, implementation, data);
        }
        s_counters.registriesWrapped.fetch_add(1, std::memory_order_relaxed);
        return functions.addListener(proxy, wrapper, data);
    }
    return functions.addListener(proxy, implementation, data);
}

std::size_t copyWithoutSuspended(const uint32_t *states, std::size_t count, uint32_t *out)
{
    std::size_t kept = 0;
    for (std::size_t i = 0; i < count; ++i) {
        if (states[i] != kSuspendedState) {
            out[kept++] = states[i];
        }
    }
    return kept;
}

uint32_t offeredVersion(const char *interface, uint32_t advertised)
{
    if (interface && std::strcmp(interface, "xdg_wm_base") == 0) {
        return std::min(advertised, kVersionBeforeSuspended);
    }
    return advertised;
}

std::string describeStates(const uint32_t *states, std::size_t count)
{
    std::string text;
    for (std::size_t i = 0; i < count; ++i) {
        if (!text.empty()) {
            text += ' ';
        }
        if (const char *name = stateName(states[i])) {
            text += name;
        } else {
            text += std::to_string(states[i]);
        }
    }
    return text;
}

SuspendedCounters suspendedCounters()
{
    return {
        s_counters.toplevelsWrapped.load(std::memory_order_relaxed),
        s_counters.registriesWrapped.load(std::memory_order_relaxed),
        s_counters.listenersLeft.load(std::memory_order_relaxed),
        s_counters.configures.load(std::memory_order_relaxed),
        s_counters.suspendedReceived.load(std::memory_order_relaxed),
        s_counters.suspendedRemoved.load(std::memory_order_relaxed),
        s_counters.versionsLowered.load(std::memory_order_relaxed),
    };
}

void reportSuspendedSetting()
{
    const SuspendedSetting setting = suspendedSetting();
    if (!setting.recognized) {
        qCWarning(lcSuspended).noquote() << "SWIFTIFY_WAYLAND_SUSPENDED is not off, log, strip or xdg-v5;"
                                         << "leaving Wayland events as they are";
        return;
    }
    if (setting.mode == SuspendedMode::Off) {
        return;
    }
    qCInfo(lcSuspended).noquote() << "SWIFTIFY_WAYLAND_SUSPENDED=" + QString::fromLatin1(modeName(setting.mode))
                                  << "hyprland" << qEnvironmentVariableIsSet("HYPRLAND_INSTANCE_SIGNATURE");
}

void watchSuspendedHook(QQuickWindow *window)
{
    if (!window || suspendedSetting().mode == SuspendedMode::Off) {
        return;
    }
    auto connection = std::make_shared<QMetaObject::Connection>();
    *connection = QObject::connect(window, &QQuickWindow::frameSwapped, window, [connection] {
        QObject::disconnect(*connection);
        if (QGuiApplication::platformName() == QLatin1StringView("wayland")
            && suspendedCounters().toplevelsWrapped == 0) {
            qCWarning(lcSuspended) << "no xdg_toplevel came through the hook; Wayland events are as they were";
        }
    }, Qt::QueuedConnection);
}

void resetSuspendedStateForTesting()
{
    const std::lock_guard lock(s_claimLock);
    for (auto &slot : s_toplevels) {
        slot.original.store(nullptr, std::memory_order_release);
    }
    for (auto &slot : s_registries) {
        slot.original.store(nullptr, std::memory_order_release);
    }
    s_counters.toplevelsWrapped = 0;
    s_counters.registriesWrapped = 0;
    s_counters.listenersLeft = 0;
    s_counters.configures = 0;
    s_counters.suspendedReceived = 0;
    s_counters.suspendedRemoved = 0;
    s_counters.versionsLowered = 0;
}

} // namespace swiftify::wayland
