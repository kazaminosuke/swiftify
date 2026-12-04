// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <cstddef>
#include <cstdint>
#include <string>

struct wl_proxy;
class QQuickWindow;

namespace swiftify::wayland {

// An opt-in workaround for Hyprland leaving xdg_toplevel.suspended on a window
// that is shown (docs/wayland-workspace-rendering.md). Qt 6.12 stops drawing a
// suspended window until a configure without the state arrives. Chosen with
// SWIFTIFY_WAYLAND_SUSPENDED; unset, nothing is changed:
//   log     records each xdg_toplevel.configure's states, changing nothing
//   strip   hands Qt each configure without suspended, and records both
//   xdg-v5  offers Qt xdg_wm_base at version 5, before suspended existed
// The last two leave Qt to pause on frame callbacks alone, as it did before
// Qt 6.7 and still does on compositors that never send the state.
enum class SuspendedMode { Off, Log, Strip, XdgShellV5 };

struct SuspendedSetting {
    SuspendedMode mode = SuspendedMode::Off;
    bool recognized = true;
};

SuspendedSetting parseSuspendedSetting(const char *value);
// read from the environment once
SuspendedSetting suspendedSetting();

// the libwayland functions the hook goes through (WaylandListenerHook.cpp)
struct ProxyFunctions {
    int (*addListener)(wl_proxy *proxy, void (**implementation)(void), void *data) = nullptr;
    const char *(*proxyClass)(wl_proxy *proxy) = nullptr;
    uint32_t (*proxyVersion)(wl_proxy *proxy) = nullptr;
};

// wl_proxy_add_listener for the mode: an xdg_toplevel's listener is wrapped
// unless the mode is off, and a wl_registry's for xdg-v5. Any other proxy, or
// one the wrapper does not know, is registered as it came.
int addListener(const ProxyFunctions &functions, SuspendedMode mode, wl_proxy *proxy,
                void (**implementation)(void), void *data);

// xdg-shell's values (stable/xdg-shell/xdg-shell.xml)
constexpr uint32_t kSuspendedState = 9;
// xdg_toplevel's events are configure, close, configure_bounds (4) and
// wm_capabilities (5); versions 6 and 7 add none. A newer one is left alone.
constexpr uint32_t kNewestKnownToplevelVersion = 7;
// suspended is new in version 6
constexpr uint32_t kVersionBeforeSuspended = 5;

// the states without suspended, in their order; out holds count entries
std::size_t copyWithoutSuspended(const uint32_t *states, std::size_t count, uint32_t *out);
// the version Qt is offered for a global in xdg-v5
uint32_t offeredVersion(const char *interface, uint32_t advertised);
// "maximized activated tiled_left ... suspended"
std::string describeStates(const uint32_t *states, std::size_t count);

struct SuspendedCounters {
    int toplevelsWrapped = 0;
    int registriesWrapped = 0;
    int listenersLeft = 0;
    int configures = 0;
    int suspendedReceived = 0;
    int suspendedRemoved = 0;
    int versionsLowered = 0;
};
SuspendedCounters suspendedCounters();

// logs the setting when it is on, or unrecognised
void reportSuspendedSetting();
// warns once the window has drawn if the setting is on and no xdg_toplevel
// came through the hook
void watchSuspendedHook(QQuickWindow *window);

// tests only: forget the wrapped listeners and counters
void resetSuspendedStateForTesting();

} // namespace swiftify::wayland
