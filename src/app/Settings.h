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

#pragma once

#include <QDateTime>
#include <QObject>
#include <QSettings>
#include <QString>
#include <QStringList>
#include <QVariant>
#include <QtQml/qqmlregistration.h>

class QQmlEngine;
class QJSEngine;

namespace swiftify {

/// the app's preferences, under the macos app's key names and defaults
/// (AppDesign.swift) so the two read the same way. stores that keep their own
/// data (volume, pins, search history, the equalizer) use value() and setValue().
class Settings : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(bool visualizersEnabled READ visualizersEnabled WRITE setVisualizersEnabled NOTIFY visualizersEnabledChanged FINAL)
    Q_PROPERTY(bool playerBarVisualizer READ playerBarVisualizer WRITE setPlayerBarVisualizer NOTIFY playerBarVisualizerChanged FINAL)
    Q_PROPERTY(bool trackListVisualizer READ trackListVisualizer WRITE setTrackListVisualizer NOTIFY trackListVisualizerChanged FINAL)
    Q_PROPERTY(bool immersiveVisualizer READ immersiveVisualizer WRITE setImmersiveVisualizer NOTIFY immersiveVisualizerChanged FINAL)
    Q_PROPERTY(bool circularVisualizer READ circularVisualizer WRITE setCircularVisualizer NOTIFY circularVisualizerChanged FINAL)
    Q_PROPERTY(bool continuousVisualizer READ continuousVisualizer WRITE setContinuousVisualizer NOTIFY continuousVisualizerChanged FINAL)
    /// the players' covers round, with their squiggle edge, while visualizers
    /// are off; with them on, the circular style rounds them
    Q_PROPERTY(bool roundArtwork READ roundArtwork WRITE setRoundArtwork NOTIFY roundArtworkChanged FINAL)
    Q_PROPERTY(QString visualizerShape READ visualizerShape WRITE setVisualizerShape NOTIFY visualizerShapeChanged FINAL)
    Q_PROPERTY(double visualizerSensitivity READ visualizerSensitivity WRITE setVisualizerSensitivity NOTIFY visualizerSensitivityChanged FINAL)
    Q_PROPERTY(int streamingQuality READ streamingQuality WRITE setStreamingQuality NOTIFY streamingQualityChanged FINAL)
    Q_PROPERTY(bool normalizeVolume READ normalizeVolume WRITE setNormalizeVolume NOTIFY normalizeVolumeChanged FINAL)
    Q_PROPERTY(bool skipSilence READ skipSilence WRITE setSkipSilence NOTIFY skipSilenceChanged FINAL)
    /// the song's waveform over the progress line
    Q_PROPERTY(bool waveform READ waveform WRITE setWaveform NOTIFY waveformChanged FINAL)
    /// working out the song's tempo
    Q_PROPERTY(bool tempoAnalysis READ tempoAnalysis WRITE setTempoAnalysis NOTIFY tempoAnalysisChanged FINAL)
    Q_PROPERTY(bool artistInfo READ artistInfo WRITE setArtistInfo NOTIFY artistInfoChanged FINAL)
    Q_PROPERTY(bool artistInfoAsked READ artistInfoAsked WRITE setArtistInfoAsked NOTIFY artistInfoAskedChanged FINAL)
    Q_PROPERTY(bool externalLyricsEnabled READ externalLyricsEnabled WRITE setExternalLyricsEnabled NOTIFY externalLyricsEnabledChanged FINAL)
    /// how large lyrics are, beside their usual size
    Q_PROPERTY(qreal lyricsTextScale READ lyricsTextScale WRITE setLyricsTextScale NOTIFY lyricsTextScaleChanged FINAL)
    Q_PROPERTY(bool smoothLyrics READ smoothLyrics WRITE setSmoothLyrics NOTIFY smoothLyricsChanged FINAL)
    /// compatibility toggle for legacy callers/tests
    /// other sources are asked for lyrics timed by the word when YouTube
    /// Music's are only timed by the line
    Q_PROPERTY(bool wordLyrics READ wordLyrics WRITE setWordLyrics NOTIFY wordLyricsChanged FINAL)
    /// and for those of files with none beside them
    Q_PROPERTY(bool externalLyricsForFiles READ externalLyricsForFiles WRITE setExternalLyricsForFiles NOTIFY externalLyricsForFilesChanged FINAL)
    Q_PROPERTY(bool externalLyricsSecondary READ externalLyricsSecondary WRITE setExternalLyricsSecondary NOTIFY externalLyricsSecondaryChanged FINAL)
    Q_PROPERTY(QStringList externalLyricsOrder READ externalLyricsOrder WRITE setExternalLyricsOrder NOTIFY externalLyricsProvidersChanged FINAL)
    Q_PROPERTY(QStringList externalLyricsEnabledProviders READ externalLyricsEnabledProviders WRITE setExternalLyricsEnabledProviders NOTIFY externalLyricsProvidersChanged FINAL)
    /// "auto" (Opus 774 first), "aac" (AAC first) or "low" (smallest offered Opus/AAC)
    Q_PROPERTY(QString youtubeAudioQuality READ youtubeAudioQuality WRITE setYoutubeAudioQuality NOTIFY youtubeAudioQualityChanged FINAL)
    /// the PulseAudio/PipeWire sink name playback is moved to, empty for the system default
    Q_PROPERTY(QString audioOutputDevice READ audioOutputDevice WRITE setAudioOutputDevice NOTIFY audioOutputDeviceChanged FINAL)
    Q_PROPERTY(bool saveSearchHistory READ saveSearchHistory WRITE setSaveSearchHistory NOTIFY saveSearchHistoryChanged FINAL)
    Q_PROPERTY(bool crossfadeEnabled READ crossfadeEnabled WRITE setCrossfadeEnabled NOTIFY crossfadeEnabledChanged FINAL)
    Q_PROPERTY(int crossfadeDurationSeconds READ crossfadeDurationSeconds WRITE setCrossfadeDurationSeconds NOTIFY crossfadeDurationSecondsChanged FINAL)
    Q_PROPERTY(bool crossfadeWithinAlbums READ crossfadeWithinAlbums WRITE setCrossfadeWithinAlbums NOTIFY crossfadeWithinAlbumsChanged FINAL)
    /// songs that crossfade meet on the beat
    Q_PROPERTY(bool automix READ automix WRITE setAutomix NOTIFY automixChanged FINAL)
    Q_PROPERTY(QString shuffleMode READ shuffleMode WRITE setShuffleMode NOTIFY shuffleModeChanged FINAL)
    Q_PROPERTY(qint64 historyPausedUntil READ historyPausedUntil WRITE setHistoryPausedUntil NOTIFY historyPausedUntilChanged FINAL)
    Q_PROPERTY(bool youtubeHistory READ youtubeHistory WRITE setYoutubeHistory NOTIFY youtubeHistoryChanged FINAL)
    /// what a music file without replaygain tags plays at, from -15 to 15 dB
    Q_PROPERTY(double replayGainUntaggedDb READ replayGainUntaggedDb WRITE setReplayGainUntaggedDb NOTIFY replayGainUntaggedDbChanged FINAL)
    /// added to a file's replaygain tag, from -15 to 15 dB (never past its peak)
    Q_PROPERTY(double replayGainPreampDb READ replayGainPreampDb WRITE setReplayGainPreampDb NOTIFY replayGainPreampDbChanged FINAL)
    /// which replaygain value music files play at: "auto" (the album's
    /// while a whole album plays in order, the track's otherwise), "album" or "track"
    Q_PROPERTY(QString replayGainMode READ replayGainMode WRITE setReplayGainMode NOTIFY replayGainModeChanged FINAL)
    /// a song of 15 minutes or more played again starts where it was left
    Q_PROPERTY(bool resumeLongSongs READ resumeLongSongs WRITE setResumeLongSongs NOTIFY resumeLongSongsChanged FINAL)
    /// a desktop notification names each song as it starts, while the
    /// window is in the background
    Q_PROPERTY(bool songNotifications READ songNotifications WRITE setSongNotifications NOTIFY songNotificationsChanged FINAL)
    /// added to every song's lyrics offset, for what the output delays
    /// (bluetooth headphones), from -2000 to 2000 ms; positive shows lyrics later
    Q_PROPERTY(int lyricsGlobalOffsetMs READ lyricsGlobalOffsetMs WRITE setLyricsGlobalOffsetMs NOTIFY lyricsGlobalOffsetMsChanged FINAL)
    /// how much of the songs streamed is kept, so playing one again needs no
    /// download: 500, 1000 or 2000 megabytes
    Q_PROPERTY(int songCacheMegabytes READ songCacheMegabytes WRITE setSongCacheMegabytes NOTIFY songCacheMegabytesChanged FINAL)
    Q_PROPERTY(bool livingBackdrop READ livingBackdrop WRITE setLivingBackdrop NOTIFY livingBackdropChanged FINAL)
    Q_PROPERTY(double backdropBlur READ backdropBlur WRITE setBackdropBlur NOTIFY backdropBlurChanged FINAL)
    Q_PROPERTY(double backdropReactivity READ backdropReactivity WRITE setBackdropReactivity NOTIFY backdropReactivityChanged FINAL)
    Q_PROPERTY(bool debuggingEnabled READ debuggingEnabled WRITE setDebuggingEnabled NOTIFY debuggingEnabledChanged FINAL)
    Q_PROPERTY(bool pinnedPlaylistsExpanded READ pinnedPlaylistsExpanded WRITE setPinnedPlaylistsExpanded NOTIFY pinnedPlaylistsExpandedChanged FINAL)
    Q_PROPERTY(bool allPlaylistsExpanded READ allPlaylistsExpanded WRITE setAllPlaylistsExpanded NOTIFY allPlaylistsExpandedChanged FINAL)
    Q_PROPERTY(QString immersivePlayerPanel READ immersivePlayerPanel WRITE setImmersivePlayerPanel NOTIFY immersivePlayerPanelChanged FINAL)
    Q_PROPERTY(QString sleepTimerFade READ sleepTimerFade WRITE setSleepTimerFade NOTIFY sleepTimerFadeChanged FINAL)
    Q_PROPERTY(bool reduceMotion READ reduceMotion WRITE setReduceMotion NOTIFY reduceMotionChanged FINAL)
    Q_PROPERTY(bool performanceMode READ performanceMode WRITE setPerformanceMode NOTIFY performanceModeChanged FINAL)
    /// no shapes behind the pages or the immersive player, and every other
    /// shape a plain circle, but for the favourite songs' heart
    Q_PROPERTY(bool noShapes READ noShapes WRITE setNoShapes NOTIFY noShapesChanged FINAL)
    /// "system" (a Matugen scheme), "builtin", or a theme id
    Q_PROPERTY(QString themeSource READ themeSource WRITE setThemeSource NOTIFY themeSourceChanged FINAL)
    /// "system", "light" or "dark"; selects a variant when Matugen provides both
    Q_PROPERTY(QString themeMode READ themeMode WRITE setThemeMode NOTIFY themeModeChanged FINAL)
    Q_PROPERTY(QString matugenColorsPath READ matugenColorsPath WRITE setMatugenColorsPath NOTIFY matugenColorsPathChanged FINAL)
    Q_PROPERTY(bool showWindowControls READ showWindowControls WRITE setShowWindowControls NOTIFY showWindowControlsChanged FINAL)
    Q_PROPERTY(bool windowControlsOnRight READ windowControlsOnRight WRITE setWindowControlsOnRight NOTIFY windowControlsOnRightChanged FINAL)
    /// the sidebar's, its icons alone at the narrowest
    Q_PROPERTY(int sidebarWidth READ sidebarWidth WRITE setSidebarWidth NOTIFY sidebarWidthChanged FINAL)
    Q_PROPERTY(int lyricsPanelWidth READ lyricsPanelWidth WRITE setLyricsPanelWidth NOTIFY lyricsPanelWidthChanged FINAL)
    Q_PROPERTY(int minimumLyricsPanelWidth READ minimumLyricsPanelWidth CONSTANT FINAL)
    Q_PROPERTY(int maximumLyricsPanelWidth READ maximumLyricsPanelWidth CONSTANT FINAL)
    /// where the stats page reads from: "statsfm" or "local"
    Q_PROPERTY(QString statsSource READ statsSource WRITE setStatsSource NOTIFY statsSourceChanged FINAL)
    Q_PROPERTY(QString statsFmUsername READ statsFmUsername WRITE setStatsFmUsername NOTIFY statsFmUsernameChanged FINAL)
    /// whether songs played here are kept for the local stats
    Q_PROPERTY(bool trackListening READ trackListening WRITE setTrackListening NOTIFY trackListeningChanged FINAL)
    Q_PROPERTY(bool nativeTitleBar READ nativeTitleBar WRITE setNativeTitleBar NOTIFY nativeTitleBarChanged FINAL)
    Q_PROPERTY(bool trayIcon READ trayIcon WRITE setTrayIcon NOTIFY trayIconChanged FINAL)
    /// the whole window's zoom, as ctrl + and ctrl - set it
    Q_PROPERTY(double zoom READ zoom WRITE setZoom NOTIFY zoomChanged FINAL)
    Q_PROPERTY(bool discordEnabled READ discordEnabled WRITE setDiscordEnabled NOTIFY discordEnabledChanged FINAL)
    Q_PROPERTY(QString discordApplicationId READ discordApplicationId WRITE setDiscordApplicationId NOTIFY discordApplicationIdChanged FINAL)
    Q_PROPERTY(bool loggingEnabled READ isLoggingEnabled WRITE setLoggingEnabled NOTIFY loggingEnabledChanged FINAL)
    Q_PROPERTY(bool loggingActive READ isLoggingActive CONSTANT FINAL)
    Q_PROPERTY(QString logDirectory READ logDirectory CONSTANT FINAL)
    Q_PROPERTY(QString logFilePath READ logFilePath CONSTANT FINAL)
    Q_PROPERTY(QString language READ language WRITE setLanguage NOTIFY languageChanged FINAL)
    Q_PROPERTY(bool russianEnabled READ isRussianEnabled NOTIFY languageAvailabilityChanged FINAL)
    Q_PROPERTY(bool germanEnabled READ isGermanEnabled NOTIFY languageAvailabilityChanged FINAL)
    Q_PROPERTY(QString disabledLanguageMessage READ disabledLanguageMessage CONSTANT FINAL)

public:
    /// the default file, ~/.config/Swiftify/Swiftify.conf. no default argument:
    /// qml builds a singleton with a default constructor in preference to
    /// create(), and would end up with an instance of its own
    explicit Settings(QObject *parent);
    /// a specific file, for tests
    explicit Settings(const QString &path, QObject *parent = nullptr);
    ~Settings() override;

    static Settings *instance();
    static Settings *create(QQmlEngine *, QJSEngine *);

    QVariant value(const QString &key, const QVariant &fallback = {}) const;
    void setValue(const QString &key, const QVariant &value);
    void remove(const QString &key);
    bool contains(const QString &key) const;
    void sync();

    /// every audio visualizer in the app
    bool visualizersEnabled() const { return m_visualizersEnabled; }
    void setVisualizersEnabled(bool value);
    bool playerBarVisualizer() const { return m_playerBarVisualizer; }
    void setPlayerBarVisualizer(bool value);
    bool trackListVisualizer() const { return m_trackListVisualizer; }
    void setTrackListVisualizer(bool value);
    bool immersiveVisualizer() const { return m_immersiveVisualizer; }
    void setImmersiveVisualizer(bool value);
    bool anyVisualizerEnabled() const
    {
        return m_visualizersEnabled && (m_playerBarVisualizer || m_trackListVisualizer || m_immersiveVisualizer);
    }
    /// ring around round artwork instead of a band of bars
    bool circularVisualizer() const { return m_circularVisualizer; }
    void setCircularVisualizer(bool value);
    /// the immersive band as one row from bass to treble instead of mirrored
    bool continuousVisualizer() const { return m_continuousVisualizer; }
    void setContinuousVisualizer(bool value);
    bool roundArtwork() const { return m_roundArtwork; }
    void setRoundArtwork(bool value);
    /// bars or wave. stored under its first name, from when it applied to the ring alone
    QString visualizerShape() const { return m_visualizerShape; }
    void setVisualizerShape(const QString &value);
    double visualizerSensitivity() const { return m_visualizerSensitivity; }
    void setVisualizerSensitivity(double value);
    /// kbps: 96, 160 or 320
    int streamingQuality() const { return m_streamingQuality; }
    int songCacheMegabytes() const { return m_songCacheMegabytes; }
    void setSongCacheMegabytes(int megabytes);
    void setStreamingQuality(int value);
    bool normalizeVolume() const { return m_normalizeVolume; }
    void setNormalizeVolume(bool value);
    bool skipSilence() const { return m_skipSilence; }
    void setSkipSilence(bool value);
    bool waveform() const { return m_waveform; }
    void setWaveform(bool value);
    bool tempoAnalysis() const { return m_tempoAnalysis; }
    void setTempoAnalysis(bool value);
    bool artistInfo() const { return m_artistInfo; }
    void setArtistInfo(bool value);
    bool artistInfoAsked() const { return m_artistInfoAsked; }
    void setArtistInfoAsked(bool value);
    bool externalLyricsEnabled() const { return m_externalLyricsEnabled; }
    void setExternalLyricsEnabled(bool value);
    qreal lyricsTextScale() const { return m_lyricsTextScale; }
    void setLyricsTextScale(qreal value);
    bool smoothLyrics() const { return m_smoothLyrics; }
    void setSmoothLyrics(bool value);
    bool wordLyrics() const { return m_wordLyrics; }
    void setWordLyrics(bool value);
    bool externalLyricsForFiles() const { return m_externalLyricsForFiles; }
    void setExternalLyricsForFiles(bool value);
    bool externalLyricsSecondary() const { return m_externalLyricsSecondary; }
    void setExternalLyricsSecondary(bool value);
    QStringList externalLyricsOrder() const { return m_externalLyricsOrder; }
    void setExternalLyricsOrder(const QStringList &order);
    QStringList externalLyricsEnabledProviders() const { return m_externalLyricsEnabledProviders; }
    void setExternalLyricsEnabledProviders(const QStringList &providers);
    Q_INVOKABLE bool isExternalLyricsProviderEnabled(const QString &id) const;
    Q_INVOKABLE void setExternalLyricsProviderEnabled(const QString &id, bool enabled);
    Q_INVOKABLE void moveExternalLyricsProvider(const QString &id, int direction);
    Q_INVOKABLE void resetExternalLyricsProviders();
    QStringList activeExternalLyricsProviders() const;
    static QStringList allExternalLyricsProviders();
    static QStringList defaultExternalLyricsProviders();
    QString youtubeAudioQuality() const { return m_youtubeAudioQuality; }
    void setYoutubeAudioQuality(const QString &value);
    QString audioOutputDevice() const { return m_audioOutputDevice; }
    void setAudioOutputDevice(const QString &value);
    bool saveSearchHistory() const { return m_saveSearchHistory; }
    void setSaveSearchHistory(bool value);
    /// typed searches, newest first (LibraryStore keeps them while saveSearchHistory is on)
    QStringList recentSearches() const;
    void setRecentSearches(const QStringList &terms);
    bool crossfadeEnabled() const { return m_crossfadeEnabled; }
    void setCrossfadeEnabled(bool value);
    int crossfadeDurationSeconds() const { return m_crossfadeDurationSeconds; }
    void setCrossfadeDurationSeconds(int value);
    bool crossfadeWithinAlbums() const { return m_crossfadeWithinAlbums; }
    void setCrossfadeWithinAlbums(bool value);
    bool automix() const { return m_automix; }
    void setAutomix(bool value);
    QString shuffleMode() const { return m_shuffleMode; }
    void setShuffleMode(const QString &value);
    /// when listening and search history resume, in ms since the epoch:
    /// 0 when they are not paused, -1 until turned back on
    qint64 historyPausedUntil() const { return m_historyPausedUntil; }
    /// nothing played or searched is kept or sent to YouTube Music
    bool historyPaused() const
    {
        return m_historyPausedUntil < 0 || m_historyPausedUntil > QDateTime::currentMSecsSinceEpoch();
    }
    void setHistoryPausedUntil(qint64 value);
    bool youtubeHistory() const { return m_youtubeHistory; }
    void setYoutubeHistory(bool value);
    double replayGainUntaggedDb() const { return m_replayGainUntaggedDb; }
    void setReplayGainUntaggedDb(double value);
    double replayGainPreampDb() const { return m_replayGainPreampDb; }
    void setReplayGainPreampDb(double value);
    QString replayGainMode() const { return m_replayGainMode; }
    void setReplayGainMode(const QString &value);
    bool resumeLongSongs() const { return m_resumeLongSongs; }
    void setResumeLongSongs(bool value);
    bool songNotifications() const { return m_songNotifications; }
    void setSongNotifications(bool value);
    int lyricsGlobalOffsetMs() const { return m_lyricsGlobalOffsetMs; }
    void setLyricsGlobalOffsetMs(int value);
    /// animate the immersive background with the music
    bool livingBackdrop() const { return m_livingBackdrop; }
    void setLivingBackdrop(bool value);
    double backdropBlur() const { return m_backdropBlur; }
    void setBackdropBlur(double value);
    double backdropReactivity() const { return m_backdropReactivity; }
    void setBackdropReactivity(double value);
    /// adds a seconds field to the sleep timer
    bool debuggingEnabled() const { return m_debuggingEnabled; }
    void setDebuggingEnabled(bool value);
    bool pinnedPlaylistsExpanded() const { return m_pinnedPlaylistsExpanded; }
    void setPinnedPlaylistsExpanded(bool value);
    bool allPlaylistsExpanded() const { return m_allPlaylistsExpanded; }
    void setAllPlaylistsExpanded(bool value);
    QString immersivePlayerPanel() const { return m_immersivePlayerPanel; }
    void setImmersivePlayerPanel(const QString &value);
    QString sleepTimerFade() const { return m_sleepTimerFade; }
    void setSleepTimerFade(const QString &value);
    /// linux only. seeded from the desktop's animation setting on first launch
    bool reduceMotion() const { return m_reduceMotion; }
    void setReduceMotion(bool value);
    /// as little drawn as can be: nothing moves, fades or turns that does not
    /// have to, beyond reduced motion's fades
    bool performanceMode() const { return m_performanceMode; }
    void setPerformanceMode(bool value);
    bool noShapes() const { return m_noShapes; }
    void setNoShapes(bool value);
    /// system follows a discovered or explicitly selected Matugen scheme
    QString themeSource() const { return m_themeSource; }
    void setThemeSource(const QString &value);
    QString themeMode() const { return m_themeMode; }
    void setThemeMode(const QString &value);
    /// empty discovers Matugen JSON in common config/cache locations
    QString matugenColorsPath() const { return m_matugenColorsPath; }
    void setMatugenColorsPath(const QString &value);
    /// linux only. minimise, maximise and close in the top bar
    bool showWindowControls() const { return m_showWindowControls; }
    void setShowWindowControls(bool value);
    bool windowControlsOnRight() const { return m_windowControlsOnRight; }
    QString statsSource() const { return m_statsSource; }
    void setStatsSource(const QString &value);
    QString statsFmUsername() const { return m_statsFmUsername; }
    void setStatsFmUsername(const QString &value);
    bool trackListening() const { return m_trackListening; }
    void setTrackListening(bool value);
    void setWindowControlsOnRight(bool value);
    int sidebarWidth() const { return m_sidebarWidth; }
    void setSidebarWidth(int value);
    int lyricsPanelWidth() const { return m_lyricsPanelWidth; }
    void setLyricsPanelWidth(int value);
    constexpr int minimumLyricsPanelWidth() const { return 256; }
    constexpr int maximumLyricsPanelWidth() const { return 640; }
    bool nativeTitleBar() const { return m_nativeTitleBar; }
    void setNativeTitleBar(bool value);
    /// linux only
    bool trayIcon() const { return m_trayIcon; }
    void setTrayIcon(bool value);
    double zoom() const { return m_zoom; }
    void setZoom(double value);
    bool discordEnabled() const { return m_discordEnabled; }
    void setDiscordEnabled(bool value);
    QString discordApplicationId() const { return m_discordApplicationId; }
    void setDiscordApplicationId(const QString &value);
    QString language() const { return m_language; }
    void setLanguage(const QString &value);
    bool isLoggingEnabled() const { return m_loggingEnabled; }
    void setLoggingEnabled(bool value);
    bool isLoggingActive() const;
    QString logDirectory() const;
    QString logFilePath() const;
    Q_INVOKABLE void openLogsFolder() const;
    Q_INVOKABLE void openLogFile() const;
    bool isRussianEnabled() const;
    bool isGermanEnabled() const;
    QString disabledLanguageMessage() const;
    Q_INVOKABLE bool isLanguageEnabled(const QString &language) const;
    void enforceEnabledLanguage();
    bool takeRevertedDisabledLanguage();

signals:
    void visualizersEnabledChanged();
    void playerBarVisualizerChanged();
    void trackListVisualizerChanged();
    void immersiveVisualizerChanged();
    void circularVisualizerChanged();
    void continuousVisualizerChanged();
    void roundArtworkChanged();
    void visualizerShapeChanged();
    void visualizerSensitivityChanged();
    void streamingQualityChanged();
    void normalizeVolumeChanged();
    void skipSilenceChanged();
    void waveformChanged();
    void tempoAnalysisChanged();
    void artistInfoChanged();
    void artistInfoAskedChanged();
    void externalLyricsEnabledChanged();
    void lyricsTextScaleChanged();
    void smoothLyricsChanged();
    void wordLyricsChanged();
    void externalLyricsForFilesChanged();
    void externalLyricsSecondaryChanged();
    void externalLyricsProvidersChanged();
    void youtubeAudioQualityChanged();
    void audioOutputDeviceChanged();
    void saveSearchHistoryChanged();
    void crossfadeEnabledChanged();
    void crossfadeDurationSecondsChanged();
    void crossfadeWithinAlbumsChanged();
    void automixChanged();
    void shuffleModeChanged();
    void historyPausedUntilChanged();
    void youtubeHistoryChanged();
    void replayGainUntaggedDbChanged();
    void replayGainPreampDbChanged();
    void replayGainModeChanged();
    void resumeLongSongsChanged();
    void songNotificationsChanged();
    void lyricsGlobalOffsetMsChanged();
    void songCacheMegabytesChanged();
    void livingBackdropChanged();
    void backdropBlurChanged();
    void backdropReactivityChanged();
    void debuggingEnabledChanged();
    void pinnedPlaylistsExpandedChanged();
    void allPlaylistsExpandedChanged();
    void immersivePlayerPanelChanged();
    void sleepTimerFadeChanged();
    void reduceMotionChanged();
    void performanceModeChanged();
    void noShapesChanged();
    void themeSourceChanged();
    void themeModeChanged();
    void matugenColorsPathChanged();
    void showWindowControlsChanged();
    void windowControlsOnRightChanged();
    void sidebarWidthChanged();
    void lyricsPanelWidthChanged();
    void statsSourceChanged();
    void statsFmUsernameChanged();
    void trackListeningChanged();
    void nativeTitleBarChanged();
    void trayIconChanged();
    void zoomChanged();
    void discordEnabledChanged();
    void discordApplicationIdChanged();
    void loggingEnabledChanged();
    void languageChanged();
    void languageAvailabilityChanged();

private:
    void load();

    QSettings m_store;

    bool m_visualizersEnabled = true;
    bool m_playerBarVisualizer = true;
    bool m_trackListVisualizer = true;
    bool m_immersiveVisualizer = true;
    bool m_circularVisualizer = false;
    bool m_continuousVisualizer = false;
    bool m_roundArtwork = false;
    QString m_visualizerShape = QStringLiteral("bars");
    double m_visualizerSensitivity = 1.0;
    int m_streamingQuality = 160;
    bool m_normalizeVolume = false;
    bool m_skipSilence = false;
    bool m_waveform = true;
    bool m_tempoAnalysis = true;
    bool m_artistInfo = false;
    bool m_artistInfoAsked = false;
    bool m_externalLyricsEnabled = false;
    qreal m_lyricsTextScale = 1;
    bool m_smoothLyrics = true;
    bool m_wordLyrics = true;
    bool m_externalLyricsForFiles = false;
    bool m_externalLyricsSecondary = true;
    QStringList m_externalLyricsOrder;
    QStringList m_externalLyricsEnabledProviders;
    QString m_youtubeAudioQuality = QStringLiteral("auto");
    QString m_audioOutputDevice;
    bool m_saveSearchHistory = true;
    bool m_crossfadeEnabled = false;
    int m_crossfadeDurationSeconds = 5;
    bool m_crossfadeWithinAlbums = false;
    bool m_automix = false;
    QString m_shuffleMode = QStringLiteral("random");
    qint64 m_historyPausedUntil = 0;
    bool m_youtubeHistory = true;
    double m_replayGainUntaggedDb = 0.0;
    double m_replayGainPreampDb = 0.0;
    QString m_replayGainMode = QStringLiteral("auto");
    bool m_resumeLongSongs = true;
    bool m_songNotifications = false;
    int m_lyricsGlobalOffsetMs = 0;
    int m_songCacheMegabytes = 1000;
    bool m_livingBackdrop = true;
    double m_backdropBlur = 16.0;
    double m_backdropReactivity = 0.3;
    bool m_debuggingEnabled = false;
    bool m_pinnedPlaylistsExpanded = false;
    bool m_allPlaylistsExpanded = false;
    QString m_immersivePlayerPanel = QStringLiteral("lyrics");
    QString m_sleepTimerFade = QStringLiteral("finalSeconds");
    bool m_reduceMotion = false;
    bool m_performanceMode = false;
    bool m_noShapes = false;
    QString m_themeSource = QStringLiteral("spotify");
    QString m_themeMode = QStringLiteral("system");
    QString m_matugenColorsPath = QString();
    bool m_showWindowControls = true;
    int m_sidebarWidth = 232;
    int m_lyricsPanelWidth = 320;
    bool m_windowControlsOnRight = false;
    QString m_statsSource = QStringLiteral("local");
    QString m_statsFmUsername;
    bool m_trackListening = true;
#ifdef Q_OS_WIN
    bool m_nativeTitleBar = false;
#else
    bool m_nativeTitleBar = true;
#endif
    bool m_trayIcon = true;
    double m_zoom = 1.0;
    bool m_discordEnabled = false;
    QString m_discordApplicationId;
    QString m_language = QStringLiteral("system");
    bool m_loggingEnabled = false;
    bool m_revertedDisabledLanguage = false;
};

} // namespace swiftify
