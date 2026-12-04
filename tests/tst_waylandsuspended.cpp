// SPDX-License-Identifier: GPL-3.0-or-later

#include "system/linux/WaylandSuspendedState.h"

#include <QtTest>

#include <wayland-util.h>

#include <atomic>
#include <cstring>
#include <map>
#include <thread>
#include <vector>

using namespace swiftify::wayland;

namespace {

using Implementation = void (**)(void);
using Function = void (*)(void);

// libwayland as the hook sees it: proxies are opaque, so any address will do
struct FakeProxy {
    const char *kind;
    uint32_t version;
};

wl_proxy *asProxy(FakeProxy &proxy)
{
    return reinterpret_cast<wl_proxy *>(&proxy);
}

struct Registered {
    wl_proxy *proxy = nullptr;
    Implementation implementation = nullptr;
    void *data = nullptr;
};
thread_local Registered t_registered;
int s_addResult = 0;

int fakeAddListener(wl_proxy *proxy, Implementation implementation, void *data)
{
    t_registered = {proxy, implementation, data};
    return s_addResult;
}

const char *fakeClass(wl_proxy *proxy)
{
    return reinterpret_cast<FakeProxy *>(proxy)->kind;
}

uint32_t fakeVersion(wl_proxy *proxy)
{
    return reinterpret_cast<FakeProxy *>(proxy)->version;
}

const ProxyFunctions kFunctions {fakeAddListener, fakeClass, fakeVersion};

// what the original listener received
struct Received {
    QString event;
    void *data = nullptr;
    wl_proxy *proxy = nullptr;
    int32_t width = 0;
    int32_t height = 0;
    wl_array *array = nullptr;
    std::vector<uint32_t> values;
    uint32_t name = 0;
    QByteArray interface;
    uint32_t version = 0;
};
Received s_received;

std::vector<uint32_t> valuesOf(const wl_array *array)
{
    const auto *begin = static_cast<const uint32_t *>(array->data);
    return {begin, begin + array->size / sizeof(uint32_t)};
}

void originalConfigure(void *data, wl_proxy *proxy, int32_t width, int32_t height, wl_array *states)
{
    s_received = {};
    s_received.event = QStringLiteral("configure");
    s_received.data = data;
    s_received.proxy = proxy;
    s_received.width = width;
    s_received.height = height;
    s_received.array = states;
    s_received.values = valuesOf(states);
}

void originalClose(void *data, wl_proxy *proxy)
{
    s_received = {};
    s_received.event = QStringLiteral("close");
    s_received.data = data;
    s_received.proxy = proxy;
}

void originalBounds(void *data, wl_proxy *proxy, int32_t width, int32_t height)
{
    s_received = {};
    s_received.event = QStringLiteral("bounds");
    s_received.data = data;
    s_received.proxy = proxy;
    s_received.width = width;
    s_received.height = height;
}

void originalCapabilities(void *data, wl_proxy *proxy, wl_array *capabilities)
{
    s_received = {};
    s_received.event = QStringLiteral("capabilities");
    s_received.data = data;
    s_received.proxy = proxy;
    s_received.array = capabilities;
    s_received.values = valuesOf(capabilities);
}

void originalGlobal(void *data, wl_proxy *registry, uint32_t name, const char *interface, uint32_t version)
{
    s_received = {};
    s_received.event = QStringLiteral("global");
    s_received.data = data;
    s_received.proxy = registry;
    s_received.name = name;
    s_received.interface = interface;
    s_received.version = version;
}

void originalGlobalRemove(void *data, wl_proxy *registry, uint32_t name)
{
    s_received = {};
    s_received.event = QStringLiteral("global_remove");
    s_received.data = data;
    s_received.proxy = registry;
    s_received.name = name;
}

// as Qt's generated classes keep it: one static table for every object
Function s_toplevelTable[] = {
    reinterpret_cast<Function>(&originalConfigure),
    reinterpret_cast<Function>(&originalClose),
    reinterpret_cast<Function>(&originalBounds),
    reinterpret_cast<Function>(&originalCapabilities),
};
Function s_registryTable[] = {
    reinterpret_cast<Function>(&originalGlobal),
    reinterpret_cast<Function>(&originalGlobalRemove),
};
// four more toplevel tables than the slots hold, and one more
Function s_otherTables[5][4] = {};

template <typename Fn>
Fn eventOf(Implementation table, std::size_t index)
{
    return reinterpret_cast<Fn>(table[index]);
}

using ConfigureFn = void (*)(void *, wl_proxy *, int32_t, int32_t, wl_array *);
using CloseFn = void (*)(void *, wl_proxy *);
using BoundsFn = void (*)(void *, wl_proxy *, int32_t, int32_t);
using CapabilitiesFn = void (*)(void *, wl_proxy *, wl_array *);
using GlobalFn = void (*)(void *, wl_proxy *, uint32_t, const char *, uint32_t);
using GlobalRemoveFn = void (*)(void *, wl_proxy *, uint32_t);

wl_array arrayOf(std::vector<uint32_t> &values)
{
    return {values.size() * sizeof(uint32_t), values.size() * sizeof(uint32_t), values.data()};
}

// tiled on all sides and maximized, as hyprland sends once a window is mapped
const std::vector<uint32_t> kShown {5, 6, 7, 8, 1, 4};

} // namespace

class TestWaylandSuspended : public QObject {
    Q_OBJECT

private slots:
    void initTestCase()
    {
        // every wrap and configure is logged; thousands here
        QLoggingCategory::setFilterRules(QStringLiteral("swiftify.wayland.suspended.info=false"));
    }

    void init()
    {
        resetSuspendedStateForTesting();
        t_registered = {};
        s_received = {};
        s_addResult = 0;
    }

    void parsesTheSetting_data()
    {
        QTest::addColumn<QByteArray>("value");
        QTest::addColumn<bool>("isNull");
        QTest::addColumn<int>("mode");
        QTest::addColumn<bool>("recognized");
        QTest::newRow("unset") << QByteArray() << true << int(SuspendedMode::Off) << true;
        QTest::newRow("empty") << QByteArray("") << false << int(SuspendedMode::Off) << true;
        QTest::newRow("off") << QByteArray("off") << false << int(SuspendedMode::Off) << true;
        QTest::newRow("zero") << QByteArray("0") << false << int(SuspendedMode::Off) << true;
        QTest::newRow("log") << QByteArray("log") << false << int(SuspendedMode::Log) << true;
        QTest::newRow("strip") << QByteArray("strip") << false << int(SuspendedMode::Strip) << true;
        QTest::newRow("xdg-v5") << QByteArray("xdg-v5") << false << int(SuspendedMode::XdgShellV5) << true;
        QTest::newRow("one") << QByteArray("1") << false << int(SuspendedMode::Off) << false;
        QTest::newRow("capitals") << QByteArray("STRIP") << false << int(SuspendedMode::Off) << false;
    }

    void parsesTheSetting()
    {
        QFETCH(QByteArray, value);
        QFETCH(bool, isNull);
        QFETCH(int, mode);
        QFETCH(bool, recognized);
        const SuspendedSetting setting = parseSuspendedSetting(isNull ? nullptr : value.constData());
        QCOMPARE(int(setting.mode), mode);
        QCOMPARE(setting.recognized, recognized);
    }

    void removesOnlySuspended()
    {
        const std::vector<uint32_t> states {5, 6, 9, 7, 8, 1, 4, 9};
        std::vector<uint32_t> kept(states.size());
        kept.resize(copyWithoutSuspended(states.data(), states.size(), kept.data()));
        QCOMPARE(kept, (std::vector<uint32_t> {5, 6, 7, 8, 1, 4}));

        const std::vector<uint32_t> none {9};
        std::vector<uint32_t> empty(1);
        QCOMPARE(copyWithoutSuspended(none.data(), none.size(), empty.data()), std::size_t(0));
        QCOMPARE(copyWithoutSuspended(nullptr, 0, nullptr), std::size_t(0));
    }

    void lowersOnlyXdgWmBase()
    {
        QCOMPARE(offeredVersion("xdg_wm_base", 7), 5u);
        QCOMPARE(offeredVersion("xdg_wm_base", 6), 5u);
        QCOMPARE(offeredVersion("xdg_wm_base", 3), 3u);
        QCOMPARE(offeredVersion("wl_compositor", 6), 6u);
        QCOMPARE(offeredVersion("zxdg_decoration_manager_v1", 7), 7u);
        QCOMPARE(offeredVersion(nullptr, 4), 4u);
    }

    void namesStates()
    {
        const std::vector<uint32_t> states {1, 4, 5, 6, 7, 8, 9, 13, 42};
        QCOMPARE(describeStates(states.data(), states.size()),
                 std::string("maximized activated tiled_left tiled_right tiled_top tiled_bottom suspended "
                             "constrained_bottom 42"));
        QCOMPARE(describeStates(nullptr, 0), std::string());
    }

    void offRegistersAsItCame()
    {
        FakeProxy toplevel {"xdg_toplevel", 6};
        int data = 0;
        s_addResult = -1;
        QCOMPARE(addListener(kFunctions, SuspendedMode::Off, asProxy(toplevel), s_toplevelTable, &data), -1);
        QCOMPARE(t_registered.implementation, Implementation(s_toplevelTable));
        QCOMPARE(t_registered.data, static_cast<void *>(&data));
        QCOMPARE(suspendedCounters().toplevelsWrapped, 0);
    }

    void stripHandsOnConfigureWithoutSuspended()
    {
        FakeProxy toplevel {"xdg_toplevel", 6};
        int data = 0;
        QCOMPARE(addListener(kFunctions, SuspendedMode::Strip, asProxy(toplevel), s_toplevelTable, &data), 0);
        const Implementation wrapper = t_registered.implementation;
        QVERIFY(wrapper != Implementation(s_toplevelTable));
        QCOMPARE(t_registered.proxy, asProxy(toplevel));
        QCOMPARE(t_registered.data, static_cast<void *>(&data));

        std::vector<uint32_t> states = kShown;
        states.push_back(9);
        wl_array array = arrayOf(states);
        eventOf<ConfigureFn>(wrapper, 0)(&data, asProxy(toplevel), 952, 1149, &array);
        QCOMPARE(s_received.event, QStringLiteral("configure"));
        QCOMPARE(s_received.data, static_cast<void *>(&data));
        QCOMPARE(s_received.proxy, asProxy(toplevel));
        QCOMPARE(s_received.width, 952);
        QCOMPARE(s_received.height, 1149);
        QCOMPARE(s_received.values, kShown);
        // the compositor's array is left as it was
        QCOMPARE(valuesOf(&array).size(), kShown.size() + 1);

        // a configure without the state goes on as it came
        std::vector<uint32_t> shown = kShown;
        wl_array plain = arrayOf(shown);
        eventOf<ConfigureFn>(wrapper, 0)(&data, asProxy(toplevel), 945, 1145, &plain);
        QCOMPARE(s_received.array, &plain);
        QCOMPARE(s_received.values, kShown);

        const SuspendedCounters counters = suspendedCounters();
        QCOMPARE(counters.toplevelsWrapped, 1);
        QCOMPARE(counters.configures, 2);
        QCOMPARE(counters.suspendedReceived, 1);
        QCOMPARE(counters.suspendedRemoved, 1);
    }

    void stripHandlesManyStates()
    {
        FakeProxy toplevel {"xdg_toplevel", 7};
        addListener(kFunctions, SuspendedMode::Strip, asProxy(toplevel), s_toplevelTable, nullptr);
        std::vector<uint32_t> states;
        for (int i = 0; i < 40; ++i) {
            states.push_back(i % 2 ? 9 : 5);
        }
        wl_array array = arrayOf(states);
        eventOf<ConfigureFn>(t_registered.implementation, 0)(nullptr, asProxy(toplevel), 1, 1, &array);
        QCOMPARE(s_received.values, std::vector<uint32_t>(20, 5));
    }

    void logChangesNothing()
    {
        FakeProxy toplevel {"xdg_toplevel", 6};
        addListener(kFunctions, SuspendedMode::Log, asProxy(toplevel), s_toplevelTable, nullptr);
        std::vector<uint32_t> states = kShown;
        states.push_back(9);
        wl_array array = arrayOf(states);
        eventOf<ConfigureFn>(t_registered.implementation, 0)(nullptr, asProxy(toplevel), 952, 1149, &array);
        QCOMPARE(s_received.array, &array);
        QCOMPARE(s_received.values, states);
        QCOMPARE(suspendedCounters().suspendedReceived, 1);
        QCOMPARE(suspendedCounters().suspendedRemoved, 0);
    }

    void forwardsTheOtherEvents()
    {
        FakeProxy toplevel {"xdg_toplevel", 6};
        int data = 0;
        addListener(kFunctions, SuspendedMode::Strip, asProxy(toplevel), s_toplevelTable, &data);
        const Implementation wrapper = t_registered.implementation;

        eventOf<CloseFn>(wrapper, 1)(&data, asProxy(toplevel));
        QCOMPARE(s_received.event, QStringLiteral("close"));
        QCOMPARE(s_received.data, static_cast<void *>(&data));

        eventOf<BoundsFn>(wrapper, 2)(&data, asProxy(toplevel), 1904, 1149);
        QCOMPARE(s_received.event, QStringLiteral("bounds"));
        QCOMPARE(s_received.width, 1904);
        QCOMPARE(s_received.height, 1149);

        std::vector<uint32_t> capabilities {1, 2, 3, 4};
        wl_array array = arrayOf(capabilities);
        eventOf<CapabilitiesFn>(wrapper, 3)(&data, asProxy(toplevel), &array);
        QCOMPARE(s_received.event, QStringLiteral("capabilities"));
        QCOMPARE(s_received.array, &array);
        QCOMPARE(s_received.values, capabilities);
    }

    void sharesOneWrapperAcrossWindows()
    {
        FakeProxy first {"xdg_toplevel", 6};
        FakeProxy second {"xdg_toplevel", 6};
        int firstData = 1;
        int secondData = 2;
        addListener(kFunctions, SuspendedMode::Strip, asProxy(first), s_toplevelTable, &firstData);
        const Implementation wrapper = t_registered.implementation;
        addListener(kFunctions, SuspendedMode::Strip, asProxy(second), s_toplevelTable, &secondData);
        QCOMPARE(t_registered.implementation, wrapper);
        QCOMPARE(t_registered.data, static_cast<void *>(&secondData));

        // each object's events still reach it with its own data
        std::vector<uint32_t> states {4, 9};
        wl_array array = arrayOf(states);
        eventOf<ConfigureFn>(wrapper, 0)(&secondData, asProxy(second), 10, 20, &array);
        QCOMPARE(s_received.data, static_cast<void *>(&secondData));
        QCOMPARE(s_received.proxy, asProxy(second));
        QCOMPARE(s_received.values, std::vector<uint32_t> {4});
        QCOMPARE(suspendedCounters().toplevelsWrapped, 2);
    }

    void leavesListenersPastTheSlots()
    {
        FakeProxy toplevel {"xdg_toplevel", 6};
        std::vector<Implementation> wrappers;
        for (auto &table : s_otherTables) {
            addListener(kFunctions, SuspendedMode::Strip, asProxy(toplevel), table, nullptr);
            wrappers.push_back(t_registered.implementation);
        }
        for (int i = 0; i < 4; ++i) {
            QVERIFY(wrappers[i] != Implementation(s_otherTables[i]));
            for (int j = 0; j < i; ++j) {
                QVERIFY(wrappers[i] != wrappers[j]);
            }
        }
        QCOMPARE(wrappers[4], Implementation(s_otherTables[4]));
        QCOMPARE(suspendedCounters().listenersLeft, 1);
    }

    void leavesNewerToplevels()
    {
        FakeProxy toplevel {"xdg_toplevel", kNewestKnownToplevelVersion + 1};
        addListener(kFunctions, SuspendedMode::Strip, asProxy(toplevel), s_toplevelTable, nullptr);
        QCOMPARE(t_registered.implementation, Implementation(s_toplevelTable));
        QCOMPARE(suspendedCounters().listenersLeft, 1);
    }

    void leavesOtherObjects_data()
    {
        QTest::addColumn<int>("mode");
        QTest::newRow("log") << int(SuspendedMode::Log);
        QTest::newRow("strip") << int(SuspendedMode::Strip);
        QTest::newRow("xdg-v5") << int(SuspendedMode::XdgShellV5);
    }

    void leavesOtherObjects()
    {
        QFETCH(int, mode);
        Function table[1] = {};
        for (const char *kind : {"wl_callback", "wl_surface", "xdg_surface", "wl_buffer"}) {
            FakeProxy proxy {kind, 6};
            addListener(kFunctions, SuspendedMode(mode), asProxy(proxy), table, nullptr);
            QCOMPARE(t_registered.implementation, Implementation(table));
        }
        FakeProxy unnamed {nullptr, 1};
        addListener(kFunctions, SuspendedMode(mode), asProxy(unnamed), table, nullptr);
        QCOMPARE(t_registered.implementation, Implementation(table));
    }

    void wrapsRegistriesForXdgV5Only()
    {
        FakeProxy registry {"wl_registry", 1};
        int data = 0;
        addListener(kFunctions, SuspendedMode::Strip, asProxy(registry), s_registryTable, &data);
        QCOMPARE(t_registered.implementation, Implementation(s_registryTable));
        addListener(kFunctions, SuspendedMode::Log, asProxy(registry), s_registryTable, &data);
        QCOMPARE(t_registered.implementation, Implementation(s_registryTable));

        addListener(kFunctions, SuspendedMode::XdgShellV5, asProxy(registry), s_registryTable, &data);
        const Implementation wrapper = t_registered.implementation;
        QVERIFY(wrapper != Implementation(s_registryTable));

        eventOf<GlobalFn>(wrapper, 0)(&data, asProxy(registry), 12, "xdg_wm_base", 7);
        QCOMPARE(s_received.event, QStringLiteral("global"));
        QCOMPARE(s_received.data, static_cast<void *>(&data));
        QCOMPARE(s_received.name, 12u);
        QCOMPARE(s_received.interface, QByteArray("xdg_wm_base"));
        QCOMPARE(s_received.version, 5u);

        eventOf<GlobalFn>(wrapper, 0)(&data, asProxy(registry), 1, "wl_compositor", 6);
        QCOMPARE(s_received.version, 6u);

        eventOf<GlobalRemoveFn>(wrapper, 1)(&data, asProxy(registry), 12);
        QCOMPARE(s_received.event, QStringLiteral("global_remove"));
        QCOMPARE(s_received.name, 12u);

        QCOMPARE(suspendedCounters().registriesWrapped, 1);
        QCOMPARE(suspendedCounters().versionsLowered, 1);
    }

    void claimsOnceAcrossThreads()
    {
        // mesa registers listeners from the render thread while qt does from
        // its own: every thread must get the same wrapper for the same table
        constexpr int kThreads = 8;
        constexpr int kCalls = 500;
        std::vector<Implementation> seen(kThreads);
        std::atomic<bool> mismatch {false};
        std::atomic<bool> go {false};
        std::vector<std::thread> threads;
        for (int t = 0; t < kThreads; ++t) {
            threads.emplace_back([&, t] {
                FakeProxy toplevel {"xdg_toplevel", 6};
                while (!go.load()) {
                }
                for (int i = 0; i < kCalls; ++i) {
                    addListener(kFunctions, SuspendedMode::Strip, asProxy(toplevel), s_toplevelTable, nullptr);
                    if (!seen[t]) {
                        seen[t] = t_registered.implementation;
                    } else if (seen[t] != t_registered.implementation) {
                        mismatch = true;
                    }
                }
            });
        }
        go = true;
        for (auto &thread : threads) {
            thread.join();
        }
        QVERIFY(!mismatch.load());
        for (int t = 1; t < kThreads; ++t) {
            QCOMPARE(seen[t], seen[0]);
        }
        QVERIFY(seen[0] != Implementation(s_toplevelTable));
        QCOMPARE(suspendedCounters().toplevelsWrapped, kThreads * kCalls);
        QCOMPARE(suspendedCounters().listenersLeft, 0);
    }
};

QTEST_GUILESS_MAIN(TestWaylandSuspended)
#include "tst_waylandsuspended.moc"
