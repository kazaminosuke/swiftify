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

#include "ai/AiHelper.h"
#include "ai/AiModels.h"
#include "ai/LyricsTools.h"
#include "app/AppController.h"
#include "app/ErrorCenter.h"
#include "app/Fonts.h"
#include "app/Logging.h"
#include "app/Paths.h"
#include "app/Settings.h"
#include "system/DiscordPresence.h"
#include "app/Translations.h"
#include "artwork/ArtworkCache.h"
#include "audio/AudioShaping.h"
#include "playback/PlaybackProfiles.h"
#include "library/ArtistInfo.h"
#include "stats/HistoryPause.h"
#include "playback/SongAnalysis.h"
#include "core/RustCore.h"
#include "library/LibraryStore.h"
#include "library/LyricsSearch.h"
#include "library/SmartPlaylists.h"
#include "library/LocalLibrary.h"
#include "motion/ScrollMomentum.h"
#include "playback/LyricsEditor.h"
#include "playback/LyricsFinder.h"
#include "playback/PlaybackController.h"
#include "render/SpectrumSource.h"
#include "stats/PlayHistory.h"
#include "stats/StatsStore.h"
#include "spotify/CredentialStore.h"
#include "youtube/YouTubeMusicSession.h"
#include "spotify/SpotifySession.h"
#include "system/SingleInstance.h"
#include "theme/PlayerStyle.h"
#include "theme/Theme.h"

#ifdef SWIFTIFY_HAS_SOLOIST
#include "soloist/SoloistCore.h"
#endif
#if defined(SWIFTIFY_HAS_DBUS) && defined(Q_OS_LINUX)
#include "system/dbus/Mpris.h"
#include "system/dbus/SongNotifier.h"
#include "system/dbus/SleepMonitor.h"
#endif
#if defined(SWIFTIFY_DESKTOP_INTEGRATION) && defined(SWIFTIFY_HAS_DBUS) && defined(Q_OS_LINUX)
#include "system/linux/AudioDeviceMonitor.h"
#endif
#ifdef Q_OS_LINUX
#include "render/WindowRenderTrace.h"
#endif
#ifdef Q_OS_MACOS
#include "system/macos/MacWindow.h"
#include "system/macos/NowPlaying.h"
#endif
#ifdef Q_OS_WIN
#include "system/windows/WindowsIntegration.h"
#endif

#if defined(Q_OS_LINUX) || defined(Q_OS_WIN)
#include <QApplication>
#else
#include <QGuiApplication>
#endif
#include <QEvent>
#include <QIcon>
#include <QPlatformSurfaceEvent>
#include <QSet>
#include <QWindow>
#include <QNetworkAccessManager>
#include <QQmlApplicationEngine>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSocketNotifier>
#include <QtQml/qqmlextensionplugin.h>

#include <cstdio>
#include <cstdlib>

#ifdef Q_OS_UNIX
#include <csignal>
#include <sys/socket.h>
#include <unistd.h>
#endif

#ifdef Q_OS_MACOS
#include <mach-o/dyld.h>
#include <unistd.h>

#include <climits>
#include <cstdint>
#include <cstdlib>
#endif

Q_IMPORT_QML_PLUGIN(SwiftifyPlugin)

using namespace swiftify;

namespace {

#ifdef Q_OS_UNIX
int s_quitSignals[2] = {-1, -1};

void forwardQuitSignal(int)
{
    const char byte = 1;
    [[maybe_unused]] const ssize_t written = ::write(s_quitSignals[1], &byte, 1);
}

/// a terminate (a kill, the session ending) quits as the menu does, rather
/// than stopping dead: what is still being kept gets written first, a spotify
/// login just rotated above all. a second one stops it at once
void quitGracefullyOnSignals(QCoreApplication &application)
{
    if (::socketpair(AF_UNIX, SOCK_STREAM, 0, s_quitSignals) != 0) {
        return;
    }
    auto *notifier = new QSocketNotifier(s_quitSignals[0], QSocketNotifier::Read, &application);
    QObject::connect(notifier, &QSocketNotifier::activated, &application, [notifier] {
        notifier->setEnabled(false);
        char byte = 0;
        [[maybe_unused]] const ssize_t read = ::read(s_quitSignals[0], &byte, 1);
        for (const int signal : {SIGTERM, SIGHUP, SIGINT}) {
            std::signal(signal, SIG_DFL);
        }
        QCoreApplication::quit();
    });
    struct sigaction action {};
    action.sa_handler = forwardQuitSignal;
    sigemptyset(&action.sa_mask);
    action.sa_flags = SA_RESTART;
    for (const int signal : {SIGTERM, SIGHUP, SIGINT}) {
        sigaction(signal, &action, nullptr);
    }
}
#endif

/// how the scene graph keeps what it draws, set before anything is drawn.
/// a variable already in the environment wins, for measuring
void tuneSceneGraph()
{
    const auto fallback = [](const char *name, const char *value) {
        if (!qEnvironmentVariableIsSet(name)) {
            qputenv(name, value);
        }
    };
    // the shared texture small images are packed into is sized from the
    // window, rounded up to a power of two: 4096 by 2048, 32 MB of video
    // memory, for a retina window the main one's size. the only images the
    // app shows in any number are covers, drawn through a shader that cannot
    // read from it, so qt copied each small one back out into a texture of
    // its own and kept the shared one (4 MB at 1024 square) besides: nothing
    // goes in it, and it is kept small should anything ever do
    fallback("QSG_ATLAS_WIDTH", "64");
    fallback("QSG_ATLAS_HEIGHT", "64");
    fallback("QSG_ATLAS_SIZE_LIMIT", "1");
    // a decoded image is let go of once it is on the gpu, rather than kept
    // in memory beside its texture for as long as it shows: every cover on
    // screen was held twice. a window that draws an image another window
    // already drew loads its own (ArtworkImage.cache)
    fallback("QSG_TRANSIENT_IMAGES", "1");
    // icons are drawn into their atlas by a painter (MaterialSymbol), which
    // draws a glyph over 64 pixels by filling its outline rather than by the
    // platform's rasteriser, as qt's own text does at any size: a big
    // outlined icon came out a tenth lighter than it did as text
    fallback("QT_MAX_CACHED_GLYPH_SIZE", "512");
}

#ifdef Q_OS_MACOS
/// macos's allocator keeps what a process frees for its next allocations,
/// spread over fronts for each thread and cluster of cores: a third of the
/// heap's pages held nothing live, and counted against the app all the same.
/// asked as the process starts to favour space (MallocSpaceEfficient), it
/// holds a fraction of that, and the window draws no slower. it reads the
/// variable only then: the bundle sets it for a launch from the finder or
/// the dock (LSEnvironment), and a launch without it starts over with it
void startCompact(char *argv[])
{
    if (std::getenv("MallocSpaceEfficient") != nullptr) {
        return;
    }
    setenv("MallocSpaceEfficient", "1", 1);
    char path[PATH_MAX];
    uint32_t size = sizeof(path);
    if (_NSGetExecutablePath(path, &size) == 0) {
        execv(path, argv);
    }
    // it could not start over; it carries on as it is
}

/// every window's metal layer keeps two drawables, and its view reports a
/// colour space that keeps its profile at hand (MacWindow.h). set as its
/// surface is made, and again when it is first shown, as the layer and the
/// frame may come only then
class WindowTuner : public QObject {
public:
    using QObject::QObject;

protected:
    bool eventFilter(QObject *object, QEvent *event) override
    {
        const bool created = event->type() == QEvent::PlatformSurface
            && static_cast<QPlatformSurfaceEvent *>(event)->surfaceEventType() == QPlatformSurfaceEvent::SurfaceCreated;
        if (created || event->type() == QEvent::Expose) {
            if (auto *window = qobject_cast<QWindow *>(object)) {
                tune(window, m_drawables, macos::limitDrawables);
                tune(window, m_colorSpaces, macos::holdColorSpace);
            }
        }
        return false;
    }

private:
    void tune(QWindow *window, QSet<QWindow *> &done, bool (*step)(QWindow *))
    {
        if (done.contains(window) || !step(window)) {
            return;
        }
        done.insert(window);
        connect(window, &QObject::destroyed, this, [&done, window] { done.remove(window); });
    }

    QSet<QWindow *> m_drawables;
    QSet<QWindow *> m_colorSpaces;
};
#endif

#ifdef Q_OS_LINUX
/// alsa audio streams routing through pipewire or pulseaudio default to generic
/// labels like "PipeWire ALSA [swiftify]" or "PulseAudio ALSA [swiftify]".
/// these variables tell their alsa plugins to present the stream as Swiftify
/// with its application icon and music media role in pavucontrol and mixers
void setupAudioEnvironment()
{
    if (!qEnvironmentVariableIsSet("PIPEWIRE_ALSA")) {
        qputenv("PIPEWIRE_ALSA",
                "{ application.name=\"Swiftify\" application.icon-name=\"swiftify\" node.name=\"Swiftify\" "
                "node.description=\"Swiftify\" media.name=\"Playback\" media.role=\"music\" }");
    }
    if (!qEnvironmentVariableIsSet("PULSE_PROP")) {
        qputenv("PULSE_PROP", "application.name=Swiftify application.icon_name=swiftify media.role=music");
    }
}
#endif


} // namespace

int main(int argc, char *argv[])
{
    // before anything of the app's is read or started
    for (int index = 1; index < argc; ++index) {
        if (qstrcmp(argv[index], "--version") == 0) {
            std::puts("Swiftify " SWIFTIFY_VERSION);
            return EXIT_SUCCESS;
        }
    }
#ifdef Q_OS_MACOS
    startCompact(argv);
#endif
#ifdef Q_OS_WIN
    WindowsIntegration::initializeProcess();
#endif
    logging::setupLogging();
#ifdef Q_OS_LINUX
    setupAudioEnvironment();
#endif
    tuneSceneGraph();
    QGuiApplication::setApplicationName(QStringLiteral("Swiftify"));
    QGuiApplication::setApplicationVersion(QStringLiteral(SWIFTIFY_VERSION));
    // the wayland app id, which hyprland window rules and the .desktop file match.
    QGuiApplication::setDesktopFileName(QStringLiteral("swiftify"));
    // the tray menu can fall back to widgets on linux
#if defined(Q_OS_LINUX) || defined(Q_OS_WIN)
    QApplication application(argc, argv);
#else
    QGuiApplication application(argc, argv);
#endif
    const QStringList arguments = QCoreApplication::arguments();
    const QString command = SingleInstance::commandFrom(arguments);
#ifdef Q_OS_WIN
    application.setQuitOnLastWindowClosed(false);
#endif
#ifdef Q_OS_UNIX
    quitGracefullyOnSignals(application);
#endif
#ifndef Q_OS_MACOS
    // x11 shows this; wayland goes by the desktop entry, macos by the bundle
    QGuiApplication::setWindowIcon(QIcon(QStringLiteral(":/qt/qml/Swiftify/resources/swiftify-icon.png")));
#endif

    // the plain style: every control swiftify shows is drawn by its own components.
    QQuickStyle::setStyle(QStringLiteral("Basic"));
    fonts::loadIconFont();
    fonts::loadInterfaceFont();

    const bool spotifyRequested = arguments.contains(QStringLiteral("--enable-spotify"))
        || arguments.contains(QStringLiteral("--spotify"))
        || qEnvironmentVariableIntValue("SWIFTIFY_ENABLE_SPOTIFY") == 1;
    const bool spotifyDisabled = arguments.contains(QStringLiteral("--disable-spotify"));
    const bool localOnly = arguments.contains(QStringLiteral("--local-only"));
#ifdef SWIFTIFY_HAS_SPOTIFY
    const bool spotifyEnabled = spotifyRequested && !spotifyDisabled && !localOnly;
#else
    const bool spotifyEnabled = false;
#endif
    const bool youtubeMusic = !spotifyEnabled && !localOnly;
    SingleInstance instance(spotifyEnabled, nullptr, youtubeMusic);
    const auto startup = instance.start(arguments, spotifyRequested || spotifyDisabled || localOnly);
    if (startup == SingleInstance::Start::Forwarded) return EXIT_SUCCESS;
    if (startup == SingleInstance::Start::Failed) {
        qWarning("Could not contact the running Swiftify instance or start this mode.");
        return EXIT_FAILURE;
    }
#ifdef Q_OS_MACOS
    WindowTuner windowTuner;
    application.installEventFilter(&windowTuner);
#endif
#ifdef Q_OS_LINUX
    // a trackpad swipe glides on after the fingers lift, as macos does itself
    ScrollMomentum scrollMomentum;
    application.installEventFilter(&scrollMomentum);
#endif

    Settings settings(nullptr);
    Translations translations(&settings);
    Theme theme(&settings);

    ErrorCenter errors(nullptr);
    QNetworkAccessManager network;
    RustCore rustCore;
    YouTubeMusicSession youtubeSession(rustCore);
#ifdef SWIFTIFY_HAS_SOLOIST
    // spotify's songs through soloist when it is installed and has a key, with
    // the rust core keeping the login, lyrics and local files
    std::unique_ptr<SoloistCore> soloistCore;
    if (spotifyEnabled) {
        if (auto soloist = SoloistCore::detect()) {
            soloistCore = std::make_unique<SoloistCore>(&rustCore, std::move(*soloist));
        }
    }
    PlaybackCore &core = soloistCore ? static_cast<PlaybackCore &>(*soloistCore) : rustCore;
#else
    PlaybackCore &core = rustCore;
#endif
    core.setYoutubeLocale(translations.effectiveLanguage());
    QObject::connect(&translations, &Translations::languageChanged, &core,
                     [&] { core.setYoutubeLocale(translations.effectiveLanguage()); });
    // what playback connects with: the streaming quality, and how much of
    // what it streams is kept so a song played again needs no download
    const auto applyStreaming = [&] {
        if (!spotifyEnabled) return;
        core.setStreamQuality(settings.streamingQuality());
        core.setAudioCache(paths::cacheDirectory() + QStringLiteral("/songs"),
                           qint64(settings.songCacheMegabytes()) * 1000 * 1000);
    };
    applyStreaming();
    QObject::connect(&settings, &Settings::streamingQualityChanged, &core, applyStreaming);
    QObject::connect(&settings, &Settings::songCacheMegabytesChanged, &core, applyStreaming);
    // ReplayGain is shared with local playback, including local-only builds.
    const auto applyNormalization = [&] { core.setVolumeNormalization(settings.normalizeVolume()); };
    applyNormalization();
    QObject::connect(&settings, &Settings::normalizeVolumeChanged, &core, applyNormalization);
    std::unique_ptr<CredentialStore> credentials;
#ifdef SWIFTIFY_HAS_SPOTIFY
    if (spotifyEnabled) credentials = std::make_unique<KeychainCredentialStore>();
#endif
    SpotifySession session(&core, credentials.get(), &network, &errors, nullptr, spotifyEnabled);
    PlaybackController player(&core, &session, &settings, &errors, nullptr, youtubeMusic);
    DiscordPresence discord(&player, &settings);
    LibraryStore library(&session, &settings, &errors, nullptr, youtubeMusic);
    library.attachPlayer(&player);
    if (youtubeMusic) {
        if (youtubeSession.connected()) player.setYoutubeSignedIn(true);
        QObject::connect(&youtubeSession, &YouTubeMusicSession::sessionReplaced, &library, [&](bool explicitChange) {
            library.setYoutubeSignedIn(youtubeSession.connected(), explicitChange);
        });
        QObject::connect(&youtubeSession, &YouTubeMusicSession::sessionReplaced, &player, [&](bool explicitChange) {
            player.setYoutubeSignedIn(youtubeSession.connected());
            player.youtubeSessionChanged(explicitChange);
        });
    }
    AudioShaping sound(&core, &settings, &session);
    // a playlist's or album's own speed, curve, crossfade and silence
    // skipping, and the skipping the settings choose otherwise
    PlaybackProfiles profiles(&settings, &sound, &player, &core);
    // the artist page's About section, from Wikimedia when it is turned on
    ArtistInfo artistInfo(&settings, &network, paths::cacheDirectory() + QStringLiteral("/artist-info"));
    artistInfo.setLanguage(translations.effectiveLanguage());
    QObject::connect(&translations, &Translations::languageChanged, &artistInfo, [&] {
        artistInfo.setLanguage(translations.effectiveLanguage());
        artistInfo.refresh();
    });
    LocalLibrary localFiles(&settings);
    library.attachLocalFiles(&localFiles);
    if (youtubeMusic) library.showHome();
    else if (!spotifyEnabled) library.showLocalFiles();
    // a song whose tags were edited shows as it is now wherever it is queued
    QObject::connect(&localFiles, &LocalLibrary::scanned, &player,
                     [&] { player.refreshSongDetails(localFiles.allSongs()); });
    AppController app(nullptr);
    const auto remoteArtwork = spotifyEnabled ? ArtworkCache::Remote::Playback
        : youtubeMusic ? ArtworkCache::Remote::YouTube : ArtworkCache::Remote::Disabled;
    ArtworkCache artwork(&network, nullptr, remoteArtwork);
    PlayerStyle playerStyle(&player, &theme, &artwork);
    SpectrumSource spectrum(&core, &player);
    PlayHistory listeningHistory(PlayHistory::defaultPath());
    PlayTracker listeningTracker(&player, &listeningHistory);
    HistoryPause historyPause(&settings);
    SongAnalysis songAnalysis(&player, &core, &settings, paths::cacheDirectory() + QStringLiteral("/waveforms"));
    player.setLyricsDirectory(paths::cacheDirectory() + QStringLiteral("/lyrics"));
    LyricsFinder lyricsFinder(&player, &core, &settings);
    LyricsSearch lyricsSearch(&player, &localFiles, &listeningHistory,
                              paths::cacheDirectory() + QStringLiteral("/lyrics"));
    // what models run on this computer do for the lyrics, when asked to
    AiModels aiModels(&settings, paths::dataDirectory() + QStringLiteral("/models"));
    AiHelper aiHelper(AiHelper::find());
    LyricsTools lyricsTools(&player, &core, &settings, &aiModels, &aiHelper,
                            paths::cacheDirectory() + QStringLiteral("/translations"));
    LyricsEditor lyricsEditor(&player, &lyricsTools);
    lyricsTools.setAppLanguage(translations.effectiveLanguage());
    QObject::connect(&translations, &Translations::languageChanged, &lyricsTools,
                     [&] { lyricsTools.setAppLanguage(translations.effectiveLanguage()); });
    // the Favourites shuffle leans on what was heard most, and lately
    player.setPlayCounts([&listeningHistory] { return listeningHistory.songPlays(); });
    StatsStore stats(&settings, &session, &network, &listeningHistory, &listeningTracker);
    SmartPlaylists smartPlaylists(&listeningHistory, &localFiles,
                                  paths::dataDirectory() + QStringLiteral("/smart-playlists.json"),
                                  paths::cacheDirectory() + QStringLiteral("/waveforms"),
                                  [&session](const Song &song) { return song.isYoutubeMusic() || session.isEnabled(); });
    library.attachSmartPlaylists(&smartPlaylists);

    QObject::connect(&instance, &SingleInstance::commandReceived, &app, &AppController::handleCommand);

// qt finds d-bus on macos too, but mpris and logind only exist on linux
#if defined(SWIFTIFY_HAS_DBUS) && defined(Q_OS_LINUX)
    Mpris mpris(&player, &sound);
    QObject::connect(&mpris, &Mpris::raiseRequested, &app, &AppController::raiseRequested);
    QObject::connect(&mpris, &Mpris::quitRequested, &app, &AppController::quit);
    SleepMonitor sleepMonitor(&player);
    SongNotifier songNotifier(&player, &settings, &artwork);
#endif
#ifdef Q_OS_MACOS
    // the media keys, headphone buttons and control centre's now playing
    NowPlaying nowPlaying(&player, &artwork);
#endif
#if defined(SWIFTIFY_DESKTOP_INTEGRATION) && defined(SWIFTIFY_HAS_DBUS) && defined(Q_OS_LINUX)
    AudioDeviceMonitor devices;
    QObject::connect(&devices, &AudioDeviceMonitor::outputLost, &player, &PlaybackController::invalidateAudioOutput);
    QObject::connect(&devices, &AudioDeviceMonitor::outputArrived, &mpris, &Mpris::noteOutputArrived);
    devices.setPreferredSink(settings.audioOutputDevice());
    QObject::connect(&settings, &Settings::audioOutputDeviceChanged, &devices,
                     [&] { devices.setPreferredSink(settings.audioOutputDevice()); });
#endif

    QQmlApplicationEngine engine;
    QObject::connect(&translations, &Translations::languageChanged, &engine, &QQmlEngine::retranslate);
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreationFailed, &application,
                     [] { QCoreApplication::exit(EXIT_FAILURE); }, Qt::QueuedConnection);
#ifdef Q_OS_LINUX
    if (qEnvironmentVariableIntValue("SWIFTIFY_TRACE_RENDERING") > 0) {
        QObject::connect(&engine, &QQmlApplicationEngine::objectCreated, &engine,
                         [](QObject *object) {
            if (auto *window = qobject_cast<QQuickWindow *>(object)) {
                traceWindowRendering(window);
            }
        });
    }
#endif
#ifdef Q_OS_WIN
    WindowsIntegration windowsIntegration(&player, &theme);
    engine.setInitialProperties({{QStringLiteral("visible"), false}});
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreated, &windowsIntegration,
                     [&windowsIntegration](QObject *object, const QUrl &) {
        if (auto *window = qobject_cast<QWindow *>(object)) {
            windowsIntegration.setWindow(window);
            window->show();
        }
    });
#endif
    engine.addImageProvider(QStringLiteral("art"), new ArtworkImageProvider);
    engine.loadFromModule("Swiftify", "Main");
    // the first launch carries out its own command too, once the window exists
    if (command != QLatin1StringView("raise")) {
        app.handleCommand(command);
    }

    session.restoreSavedSessions();
    if (youtubeMusic) youtubeSession.restore();
    return application.exec();
}
