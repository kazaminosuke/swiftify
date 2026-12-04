// SPDX-License-Identifier: GPL-3.0-or-later

// Built into the executable only, and exported from it
// (--export-dynamic-symbol=wl_proxy_add_listener): Qt's Wayland plugin, Qt's
// Wayland client library and Mesa import wl_proxy_add_listener, and the
// dynamic linker resolves the import to the executable's definition before
// libwayland-client's. With SWIFTIFY_WAYLAND_SUSPENDED unset, every call goes
// straight on to libwayland-client. See WaylandSuspendedState.h.

#include "WaylandSuspendedState.h"

#include <wayland-client-core.h>

#include <dlfcn.h>

#include <cstdio>
#include <cstdlib>

namespace {

swiftify::wayland::ProxyFunctions resolveProxyFunctions()
{
    swiftify::wayland::ProxyFunctions functions;
    functions.addListener =
        reinterpret_cast<decltype(functions.addListener)>(dlsym(RTLD_NEXT, "wl_proxy_add_listener"));
    functions.proxyClass = reinterpret_cast<decltype(functions.proxyClass)>(dlsym(RTLD_NEXT, "wl_proxy_get_class"));
    functions.proxyVersion =
        reinterpret_cast<decltype(functions.proxyVersion)>(dlsym(RTLD_NEXT, "wl_proxy_get_version"));
    if (!functions.addListener) {
        // only libwayland-client's callers reach here, so it is loaded
        std::fputs("swiftify: libwayland-client's wl_proxy_add_listener was not found\n", stderr);
        std::abort();
    }
    return functions;
}

} // namespace

extern "C" __attribute__((visibility("default"))) int wl_proxy_add_listener(struct wl_proxy *proxy,
                                                                           void (**implementation)(void),
                                                                           void *data)
{
    static const swiftify::wayland::ProxyFunctions functions = resolveProxyFunctions();
    const auto mode = swiftify::wayland::suspendedSetting().mode;
    if (mode == swiftify::wayland::SuspendedMode::Off) {
        return functions.addListener(proxy, implementation, data);
    }
    return swiftify::wayland::addListener(functions, mode, proxy, implementation, data);
}
