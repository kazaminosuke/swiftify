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

#include "app/Settings.h"
#include "app/ErrorCenter.h"
#include "app/Logging.h"
#include "app/Paths.h"
#include "app/Translations.h"

#include <QDesktopServices>
#include <QQmlEngine>
#include <QRegularExpression>
#include <QUrl>

#include <algorithm>
#include <cmath>
#include <initializer_list>

namespace swiftify {

namespace {

constexpr int kWidestSidebar = 270;

Settings *s_instance = nullptr;

QString oneOf(const QString &value, std::initializer_list<QString> allowed, const QString &fallback)
{
    return std::find(allowed.begin(), allowed.end(), value) != allowed.end() ? value : fallback;
}

QString interfaceLanguage(const QString &value)
{
    return oneOf(value, {QStringLiteral("system"), QStringLiteral("en"), QStringLiteral("ru"),
                         QStringLiteral("de"), QStringLiteral("ja")}, QStringLiteral("system"));
}

int quality(int kbps, int fallback)
{
    return kbps == 96 || kbps == 160 || kbps == 320 ? kbps : fallback;
}

/// `value` within [low, high], or `fallback` when it is not a number.
/// std::clamp returns NaN unchanged, and QSettings reads "nan" as a double.
double bounded(double value, double low, double high, double fallback)
{
    return std::isnan(value) ? fallback : std::clamp(value, low, high);
}

template <typename T>
T stored(const QSettings &store, const char *key, const T &fallback)
{
    const QVariant value = store.value(QLatin1StringView(key));
    return value.isValid() && value.canConvert<T>() ? value.value<T>() : fallback;
}

} // namespace

namespace {

/// lyrics sources that were left as they came follow what those asked by
/// default, and their order, have become since they were saved
void adoptNewLyricsSources(QSettings &store, QStringList &order, QStringList &enabled)
{
    const QString key = QStringLiteral("externalLyricsSources");
    constexpr int current = 2;
    if (store.value(key).toInt() >= current) return;
    store.setValue(key, current);
    const QStringList before {QStringLiteral("petitlyrics"), QStringLiteral("lyricsplus"), QStringLiteral("lrclib"),
                              QStringLiteral("netease"), QStringLiteral("qqmusic"), QStringLiteral("kugou")};
    const QStringList now = Settings::defaultExternalLyricsProviders();
    const auto isOneOfThem = [&](const QString &id) { return now.contains(id); };
    if (order.first(std::min(order.size(), before.size())) == before) {
        order.removeIf(isOneOfThem);
        order = now + order;
        store.setValue(QStringLiteral("externalLyricsOrder"), order);
    }
    if (std::all_of(before.cbegin(), before.cend(), [&](const QString &id) { return enabled.contains(id); })) {
        for (const QString &id : now) {
            if (!enabled.contains(id)) enabled.append(id);
        }
        store.setValue(QStringLiteral("externalLyricsEnabledProviders"), enabled);
    }
}

} // namespace

Settings::Settings(QObject *parent)
    : QObject(parent)
    , m_store(QSettings::IniFormat, QSettings::UserScope, QStringLiteral("Swiftify"),
              QStringLiteral("Swiftify"))
{
    load();
    if (!s_instance) {
        s_instance = this;
    }
}

Settings::Settings(const QString &path, QObject *parent)
    : QObject(parent)
    , m_store(path, QSettings::IniFormat)
{
    load();
    // a test's settings are the ones its views read, never the real file
    if (!s_instance) {
        s_instance = this;
    }
}

Settings::~Settings()
{
    m_store.sync();
    if (s_instance == this) {
        s_instance = nullptr;
    }
}

Settings *Settings::instance()
{
    return s_instance;
}

Settings *Settings::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

QVariant Settings::value(const QString &key, const QVariant &fallback) const
{
    return m_store.value(key, fallback);
}

void Settings::setValue(const QString &key, const QVariant &value)
{
    m_store.setValue(key, value);
}

void Settings::remove(const QString &key)
{
    m_store.remove(key);
}

bool Settings::contains(const QString &key) const
{
    return m_store.contains(key);
}

void Settings::sync()
{
    m_store.sync();
}

void Settings::load()
{
    m_visualizersEnabled = stored<bool>(m_store, "visualizersEnabled", m_visualizersEnabled);
    m_playerBarVisualizer = stored<bool>(m_store, "playerBarVisualizer", m_playerBarVisualizer);
    m_trackListVisualizer = stored<bool>(m_store, "trackListVisualizer", m_trackListVisualizer);
    m_immersiveVisualizer = stored<bool>(m_store, "immersiveVisualizer", m_immersiveVisualizer);
    m_circularVisualizer = stored<bool>(m_store, "circularVisualizer", m_circularVisualizer);
    m_continuousVisualizer = stored<bool>(m_store, "continuousVisualizer", m_continuousVisualizer);
    m_roundArtwork = stored<bool>(m_store, "roundArtwork", m_roundArtwork);
    {
        const QString raw = stored<QString>(m_store, "circularVisualizerShape", m_visualizerShape);
        m_visualizerShape = oneOf(raw, {QStringLiteral("bars"), QStringLiteral("wave")}, QStringLiteral("bars"));
    }
    {
        const double raw = stored<double>(m_store, "visualizerSensitivity", m_visualizerSensitivity);
        m_visualizerSensitivity = bounded(raw, 0.6, 1.8, m_visualizerSensitivity);
    }
    {
        const int raw = stored<int>(m_store, "streamingQuality", m_streamingQuality);
        m_streamingQuality = quality(raw, 160);
        const int cache = stored<int>(m_store, "songCacheMegabytes", m_songCacheMegabytes);
        m_songCacheMegabytes = cache == 500 || cache == 2000 ? cache : 1000;
    }
    m_normalizeVolume = stored<bool>(m_store, "normalizeVolume", m_normalizeVolume);
    m_skipSilence = stored<bool>(m_store, "skipSilence", m_skipSilence);
    {
        // one setting for both before 2026-12-11
        const bool both = stored<bool>(m_store, "songAnalysis", true);
        m_waveform = stored<bool>(m_store, "waveform", both);
        m_tempoAnalysis = stored<bool>(m_store, "tempoAnalysis", both);
    }
    m_artistInfo = stored<bool>(m_store, "artistInfo", m_artistInfo);
    m_artistInfoAsked = stored<bool>(m_store, "artistInfoAsked", m_artistInfoAsked);
    m_externalLyricsEnabled = stored<bool>(m_store, "externalLyricsEnabled", m_externalLyricsEnabled);
    m_smoothLyrics = stored<bool>(m_store, "smoothLyrics", m_smoothLyrics);
    m_lyricsTextScale = bounded(stored<double>(m_store, "lyricsTextScale", m_lyricsTextScale), 0.7, 1.6, 1);
    m_wordLyrics = stored<bool>(m_store, "wordLyrics", m_wordLyrics);
    m_externalLyricsForFiles = stored<bool>(m_store, "externalLyricsForFiles", m_externalLyricsForFiles);
    m_externalLyricsSecondary = stored<bool>(m_store, "externalLyricsSecondary", m_externalLyricsSecondary);
    {
        const QStringList all = allExternalLyricsProviders();
        QStringList savedOrder = m_store.value(QStringLiteral("externalLyricsOrder")).toStringList();
        QStringList savedEnabled = m_store.value(QStringLiteral("externalLyricsEnabledProviders")).toStringList();
        adoptNewLyricsSources(m_store, savedOrder, savedEnabled);
        QStringList order;
        for (const QString &id : std::as_const(savedOrder)) {
            if (all.contains(id) && !order.contains(id)) order.append(id);
        }
        for (const QString &id : all) {
            if (!order.contains(id)) order.append(id);
        }
        m_externalLyricsOrder = order;

        if (m_store.contains(QStringLiteral("externalLyricsEnabledProviders"))) {
            QStringList enabled;
            for (const QString &id : std::as_const(savedEnabled)) {
                if (all.contains(id) && !enabled.contains(id)) enabled.append(id);
            }
            m_externalLyricsEnabledProviders = enabled;
        } else if (!m_externalLyricsSecondary) {
            m_externalLyricsEnabledProviders = {QStringLiteral("lrclib")};
        } else {
            m_externalLyricsEnabledProviders = defaultExternalLyricsProviders();
        }
    }
    {
        const QString quality = stored<QString>(m_store, "youtubeAudioQuality", m_youtubeAudioQuality);
        if (quality == QLatin1StringView("aac") || quality == QLatin1StringView("low")) m_youtubeAudioQuality = quality;
    }
    {
        const QString device = stored<QString>(m_store, "audioOutputDevice", QString());
        if (device.size() <= 512 && !device.contains(QChar(0))) m_audioOutputDevice = device;
    }
    m_saveSearchHistory = stored<bool>(m_store, "saveSearchHistory", m_saveSearchHistory);
    m_crossfadeEnabled = stored<bool>(m_store, "crossfadeEnabled", m_crossfadeEnabled);
    m_crossfadeDurationSeconds = std::clamp(
        stored<int>(m_store, "crossfadeDurationSeconds", m_crossfadeDurationSeconds), 1, 12);
    m_crossfadeWithinAlbums = stored<bool>(m_store, "crossfadeWithinAlbums", m_crossfadeWithinAlbums);
    m_automix = stored<bool>(m_store, "automix", m_automix);
    m_shuffleMode = stored<QString>(m_store, "shuffleMode", m_shuffleMode);
    m_historyPausedUntil = stored<qint64>(m_store, "historyPausedUntil", m_historyPausedUntil);
    m_youtubeHistory = stored<bool>(m_store, "youtubeHistory", m_youtubeHistory);
    m_replayGainUntaggedDb = (std::isfinite(stored<double>(m_store, "replayGainUntaggedDb", m_replayGainUntaggedDb)) ? std::clamp(stored<double>(m_store, "replayGainUntaggedDb", m_replayGainUntaggedDb), -15.0, 15.0) : 0.0);
    m_replayGainPreampDb = (std::isfinite(stored<double>(m_store, "replayGainPreampDb", m_replayGainPreampDb)) ? std::clamp(stored<double>(m_store, "replayGainPreampDb", m_replayGainPreampDb), -15.0, 15.0) : 0.0);
    m_replayGainMode = oneOf(stored<QString>(m_store, "replayGainMode", m_replayGainMode), {QStringLiteral("auto"), QStringLiteral("album"), QStringLiteral("track")}, QStringLiteral("auto"));
    m_resumeLongSongs = stored<bool>(m_store, "resumeLongSongs", m_resumeLongSongs);
    m_songNotifications = stored<bool>(m_store, "songNotifications", m_songNotifications);
    m_lyricsGlobalOffsetMs = std::clamp(stored<int>(m_store, "lyricsGlobalOffsetMs", m_lyricsGlobalOffsetMs), -2000, 2000);
    m_livingBackdrop = stored<bool>(m_store, "livingBackdrop", m_livingBackdrop);
    {
        const double raw = stored<double>(m_store, "backdropBlur", m_backdropBlur);
        m_backdropBlur = bounded(raw, 0.0, 60.0, m_backdropBlur);
    }
    {
        const double raw = stored<double>(m_store, "backdropReactivity", m_backdropReactivity);
        m_backdropReactivity = bounded(raw, 0.0, 3.0, m_backdropReactivity);
    }
    m_debuggingEnabled = stored<bool>(m_store, "debuggingEnabled", m_debuggingEnabled);
    m_loggingEnabled = stored<bool>(m_store, "loggingEnabled", m_loggingEnabled);
    m_pinnedPlaylistsExpanded = stored<bool>(m_store, "pinnedPlaylistsExpanded", m_pinnedPlaylistsExpanded);
    m_allPlaylistsExpanded = stored<bool>(m_store, "allPlaylistsExpanded", m_allPlaylistsExpanded);
    {
        const QString raw = stored<QString>(m_store, "immersivePlayerPanel", m_immersivePlayerPanel);
        m_immersivePlayerPanel = oneOf(raw, {QStringLiteral("artwork"), QStringLiteral("lyrics"), QStringLiteral("queue"), QStringLiteral("sleep"), QStringLiteral("audio")}, QStringLiteral("lyrics"));
    }
    {
        const QString raw = stored<QString>(m_store, "sleepTimerFade", m_sleepTimerFade);
        m_sleepTimerFade = oneOf(raw, {QStringLiteral("none"), QStringLiteral("finalSeconds"), QStringLiteral("entire")}, QStringLiteral("finalSeconds"));
    }
    m_reduceMotion = stored<bool>(m_store, "reduceMotion", m_reduceMotion);
    m_performanceMode = stored<bool>(m_store, "performanceMode", m_performanceMode);
    m_noShapes = stored<bool>(m_store, "noShapes", m_noShapes);
    {
        // an unknown theme falls back to the app's own colours in Theme
        const QString raw = stored<QString>(m_store, "themeSource", m_themeSource).trimmed();
        if (!raw.isEmpty()) {
            m_themeSource = raw;
        }
    }
    {
        const QString raw = stored<QString>(m_store, "themeMode", m_themeMode);
        m_themeMode = oneOf(raw, {QStringLiteral("system"), QStringLiteral("light"), QStringLiteral("dark")}, QStringLiteral("system"));
    }
    {
        const QString raw = stored<QString>(m_store, "matugenColorsPath", m_matugenColorsPath);
        m_matugenColorsPath = raw.trimmed();
    }
    m_showWindowControls = stored<bool>(m_store, "showWindowControls", m_showWindowControls);
    m_windowControlsOnRight = stored<bool>(m_store, "windowControlsOnRight", m_windowControlsOnRight);
    m_sidebarWidth = std::clamp(stored<int>(m_store, "sidebarWidth", m_sidebarWidth), 0, kWidestSidebar);
    m_lyricsPanelWidth = std::clamp(stored<int>(m_store, "lyricsPanelWidth", m_lyricsPanelWidth),
                                  minimumLyricsPanelWidth(), maximumLyricsPanelWidth());
    if (const QString source = stored<QString>(m_store, "statsSource", m_statsSource);
        source == QLatin1StringView("statsfm") || source == QLatin1StringView("local")) {
        m_statsSource = source;
    }
    m_statsFmUsername = stored<QString>(m_store, "statsFmUsername", m_statsFmUsername).trimmed();
    m_trackListening = stored<bool>(m_store, "trackListening", m_trackListening);
    m_nativeTitleBar = stored<bool>(m_store, "nativeTitleBar", m_nativeTitleBar);
    m_trayIcon = stored<bool>(m_store, "trayIcon", m_trayIcon);
    m_zoom = bounded(stored<double>(m_store, "zoom", m_zoom), 0.5, 2.0, m_zoom);
    m_discordEnabled = stored<bool>(m_store, "discordEnabled", false);
    const QString id = stored<QString>(m_store, "discordApplicationId", {}).trimmed();
    if (QRegularExpression(QStringLiteral("^[0-9]{17,20}$")).match(id).hasMatch()) {
        m_discordApplicationId = id;
    }
    const QString configuredLanguage = interfaceLanguage(stored<QString>(m_store, "language", m_language));
    if (!Translations::isLanguageEnabled(configuredLanguage)) {
        m_language = QStringLiteral("en");
        m_store.setValue(QStringLiteral("language"), m_language);
        m_revertedDisabledLanguage = true;
        if (auto *errors = ErrorCenter::instance()) {
            errors->show(Translations::disabledLanguageErrorMessage());
            m_revertedDisabledLanguage = false;
        }
    } else {
        m_language = configuredLanguage;
    }

}

void Settings::setVisualizersEnabled(bool value)
{
    if (m_visualizersEnabled == value) {
        return;
    }
    m_visualizersEnabled = value;
    m_store.setValue(QStringLiteral("visualizersEnabled"), value);
    emit visualizersEnabledChanged();
}

void Settings::setPlayerBarVisualizer(bool value)
{
    if (m_playerBarVisualizer == value) {
        return;
    }
    m_playerBarVisualizer = value;
    m_store.setValue(QStringLiteral("playerBarVisualizer"), value);
    emit playerBarVisualizerChanged();
}

void Settings::setTrackListVisualizer(bool value)
{
    if (m_trackListVisualizer == value) {
        return;
    }
    m_trackListVisualizer = value;
    m_store.setValue(QStringLiteral("trackListVisualizer"), value);
    emit trackListVisualizerChanged();
}

void Settings::setImmersiveVisualizer(bool value)
{
    if (m_immersiveVisualizer == value) {
        return;
    }
    m_immersiveVisualizer = value;
    m_store.setValue(QStringLiteral("immersiveVisualizer"), value);
    emit immersiveVisualizerChanged();
}

void Settings::setCircularVisualizer(bool value)
{
    if (m_circularVisualizer == value) {
        return;
    }
    m_circularVisualizer = value;
    m_store.setValue(QStringLiteral("circularVisualizer"), value);
    emit circularVisualizerChanged();
}

void Settings::setContinuousVisualizer(bool value)
{
    if (m_continuousVisualizer == value) {
        return;
    }
    m_continuousVisualizer = value;
    m_store.setValue(QStringLiteral("continuousVisualizer"), value);
    emit continuousVisualizerChanged();
}

void Settings::setRoundArtwork(bool value)
{
    if (m_roundArtwork == value) {
        return;
    }
    m_roundArtwork = value;
    m_store.setValue(QStringLiteral("roundArtwork"), value);
    emit roundArtworkChanged();
}

void Settings::setVisualizerShape(const QString &raw)
{
    const QString value = oneOf(raw, {QStringLiteral("bars"), QStringLiteral("wave")}, QStringLiteral("bars"));
    if (m_visualizerShape == value) {
        return;
    }
    m_visualizerShape = value;
    m_store.setValue(QStringLiteral("circularVisualizerShape"), value);
    emit visualizerShapeChanged();
}

void Settings::setVisualizerSensitivity(double raw)
{
    const double value = bounded(raw, 0.6, 1.8, m_visualizerSensitivity);
    if (m_visualizerSensitivity == value) {
        return;
    }
    m_visualizerSensitivity = value;
    m_store.setValue(QStringLiteral("visualizerSensitivity"), value);
    emit visualizerSensitivityChanged();
}

void Settings::setStreamingQuality(int raw)
{
    const int value = quality(raw, 160);
    if (m_streamingQuality == value) {
        return;
    }
    m_streamingQuality = value;
    m_store.setValue(QStringLiteral("streamingQuality"), value);
    emit streamingQualityChanged();
}

void Settings::setNormalizeVolume(bool value)
{
    if (m_normalizeVolume == value) {
        return;
    }
    m_normalizeVolume = value;
    m_store.setValue(QStringLiteral("normalizeVolume"), value);
    emit normalizeVolumeChanged();
}

void Settings::setSkipSilence(bool value)
{
    if (m_skipSilence == value) {
        return;
    }
    m_skipSilence = value;
    m_store.setValue(QStringLiteral("skipSilence"), value);
    emit skipSilenceChanged();
}

void Settings::setWaveform(bool value)
{
    if (m_waveform == value) {
        return;
    }
    m_waveform = value;
    m_store.setValue(QStringLiteral("waveform"), value);
    emit waveformChanged();
}

void Settings::setTempoAnalysis(bool value)
{
    if (m_tempoAnalysis == value) {
        return;
    }
    m_tempoAnalysis = value;
    m_store.setValue(QStringLiteral("tempoAnalysis"), value);
    emit tempoAnalysisChanged();
}

void Settings::setArtistInfo(bool value)
{
    if (m_artistInfo == value) {
        return;
    }
    m_artistInfo = value;
    m_store.setValue(QStringLiteral("artistInfo"), value);
    emit artistInfoChanged();
}

void Settings::setArtistInfoAsked(bool value)
{
    if (m_artistInfoAsked == value) {
        return;
    }
    m_artistInfoAsked = value;
    m_store.setValue(QStringLiteral("artistInfoAsked"), value);
    emit artistInfoAskedChanged();
}

void Settings::setExternalLyricsEnabled(bool value)
{
    if (m_externalLyricsEnabled == value) {
        return;
    }
    m_externalLyricsEnabled = value;
    m_store.setValue(QStringLiteral("externalLyricsEnabled"), value);
    emit externalLyricsEnabledChanged();
}

QStringList Settings::allExternalLyricsProviders()
{
    // those that had lines nearest to where they are sung come first, of
    // those that are asked unless told otherwise
    return defaultExternalLyricsProviders() + QStringList {
        QStringLiteral("paxsenix"),
        QStringLiteral("binilyrics"),
        QStringLiteral("lrcred"),
        QStringLiteral("betterlyrics"),
        QStringLiteral("unison"),
        QStringLiteral("youtube_captions"),
        QStringLiteral("followlyrics"),
    };
}

QStringList Settings::defaultExternalLyricsProviders()
{
    return {
        QStringLiteral("lyricsplus"),
        QStringLiteral("amll"),
        QStringLiteral("petitlyrics"),
        QStringLiteral("kugou"),
        QStringLiteral("netease"),
        QStringLiteral("lrclib"),
        QStringLiteral("qqmusic"),
        QStringLiteral("vocadb"),
    };
}

void Settings::setLyricsTextScale(qreal raw)
{
    const qreal value = bounded(raw, 0.7, 1.6, m_lyricsTextScale);
    if (qFuzzyCompare(m_lyricsTextScale, value)) return;
    m_lyricsTextScale = value;
    m_store.setValue(QStringLiteral("lyricsTextScale"), value);
    emit lyricsTextScaleChanged();
}

void Settings::setSmoothLyrics(bool value)
{
    if (m_smoothLyrics == value) return;
    m_smoothLyrics = value;
    m_store.setValue(QStringLiteral("smoothLyrics"), value);
    emit smoothLyricsChanged();
}

void Settings::setWordLyrics(bool value)
{
    if (m_wordLyrics == value) return;
    m_wordLyrics = value;
    m_store.setValue(QStringLiteral("wordLyrics"), value);
    emit wordLyricsChanged();
}

void Settings::setExternalLyricsForFiles(bool value)
{
    if (m_externalLyricsForFiles == value) return;
    m_externalLyricsForFiles = value;
    m_store.setValue(QStringLiteral("externalLyricsForFiles"), value);
    emit externalLyricsForFilesChanged();
}

void Settings::setExternalLyricsSecondary(bool value)
{
    if (m_externalLyricsSecondary == value) return;
    m_externalLyricsSecondary = value;
    m_store.setValue(QStringLiteral("externalLyricsSecondary"), value);
    if (!value) {
        m_externalLyricsEnabledProviders = {QStringLiteral("lrclib")};
    } else {
        m_externalLyricsEnabledProviders = defaultExternalLyricsProviders();
    }
    m_store.setValue(QStringLiteral("externalLyricsEnabledProviders"), m_externalLyricsEnabledProviders);
    emit externalLyricsSecondaryChanged();
    emit externalLyricsProvidersChanged();
}

void Settings::setExternalLyricsOrder(const QStringList &raw)
{
    const QStringList all = allExternalLyricsProviders();
    QStringList normalized;
    for (const QString &id : raw) {
        if (all.contains(id) && !normalized.contains(id)) normalized.append(id);
    }
    for (const QString &id : all) {
        if (!normalized.contains(id)) normalized.append(id);
    }
    if (m_externalLyricsOrder == normalized) return;
    m_externalLyricsOrder = normalized;
    m_store.setValue(QStringLiteral("externalLyricsOrder"), m_externalLyricsOrder);
    emit externalLyricsProvidersChanged();
}

void Settings::setExternalLyricsEnabledProviders(const QStringList &raw)
{
    const QStringList all = allExternalLyricsProviders();
    QStringList normalized;
    for (const QString &id : raw) {
        if (all.contains(id) && !normalized.contains(id)) normalized.append(id);
    }
    if (m_externalLyricsEnabledProviders == normalized) return;
    m_externalLyricsEnabledProviders = normalized;
    m_store.setValue(QStringLiteral("externalLyricsEnabledProviders"), m_externalLyricsEnabledProviders);
    emit externalLyricsProvidersChanged();
}

bool Settings::isExternalLyricsProviderEnabled(const QString &id) const
{
    return m_externalLyricsEnabledProviders.contains(id);
}

void Settings::setExternalLyricsProviderEnabled(const QString &id, bool enabled)
{
    if (!allExternalLyricsProviders().contains(id)) return;
    QStringList next = m_externalLyricsEnabledProviders;
    if (enabled) {
        if (!next.contains(id)) next.append(id);
    } else {
        next.removeAll(id);
    }
    setExternalLyricsEnabledProviders(next);
}

void Settings::moveExternalLyricsProvider(const QString &id, int direction)
{
    if (direction != -1 && direction != 1) return;
    const qsizetype index = m_externalLyricsOrder.indexOf(id);
    if (index < 0) return;
    const qsizetype target = index + direction;
    if (target < 0 || target >= m_externalLyricsOrder.size()) return;
    m_externalLyricsOrder.move(index, target);
    m_store.setValue(QStringLiteral("externalLyricsOrder"), m_externalLyricsOrder);
    emit externalLyricsProvidersChanged();
}

void Settings::resetExternalLyricsProviders()
{
    const QStringList defaultOrder = allExternalLyricsProviders();
    const QStringList defaultEnabled = defaultExternalLyricsProviders();
    if (m_externalLyricsOrder == defaultOrder && m_externalLyricsEnabledProviders == defaultEnabled) return;
    m_externalLyricsOrder = defaultOrder;
    m_externalLyricsEnabledProviders = defaultEnabled;
    m_store.setValue(QStringLiteral("externalLyricsOrder"), m_externalLyricsOrder);
    m_store.setValue(QStringLiteral("externalLyricsEnabledProviders"), m_externalLyricsEnabledProviders);
    emit externalLyricsProvidersChanged();
}

QStringList Settings::activeExternalLyricsProviders() const
{
    QStringList active;
    for (const QString &id : m_externalLyricsOrder) {
        if (m_externalLyricsEnabledProviders.contains(id)) active.append(id);
    }
    return active;
}

void Settings::setYoutubeAudioQuality(const QString &value)
{
    const QString quality = value == QLatin1StringView("aac") || value == QLatin1StringView("low")
        ? value : QStringLiteral("auto");
    if (m_youtubeAudioQuality == quality) return;
    m_youtubeAudioQuality = quality;
    m_store.setValue(QStringLiteral("youtubeAudioQuality"), quality);
    emit youtubeAudioQualityChanged();
}

void Settings::setAudioOutputDevice(const QString &value)
{
    if (m_audioOutputDevice == value || value.size() > 512 || value.contains(QChar(0))) return;
    m_audioOutputDevice = value;
    m_store.setValue(QStringLiteral("audioOutputDevice"), value);
    emit audioOutputDeviceChanged();
}

void Settings::setSaveSearchHistory(bool value)
{
    if (m_saveSearchHistory == value) return;
    m_saveSearchHistory = value;
    m_store.setValue(QStringLiteral("saveSearchHistory"), value);
    if (!value) m_store.remove(QStringLiteral("recentSearches"));
    emit saveSearchHistoryChanged();
}

QStringList Settings::recentSearches() const
{
    QStringList terms;
    for (const QString &term : m_store.value(QStringLiteral("recentSearches")).toStringList()) {
        const QString clean = term.simplified();
        if (!clean.isEmpty() && clean.size() <= 256 && !terms.contains(clean)) terms.append(clean);
        if (terms.size() == 20) break;
    }
    return terms;
}

void Settings::setRecentSearches(const QStringList &terms)
{
    if (terms.isEmpty()) m_store.remove(QStringLiteral("recentSearches"));
    else m_store.setValue(QStringLiteral("recentSearches"), terms.mid(0, 20));
}

void Settings::setSongCacheMegabytes(int megabytes)
{
    const int value = megabytes == 500 || megabytes == 2000 ? megabytes : 1000;
    if (m_songCacheMegabytes == value) {
        return;
    }
    m_songCacheMegabytes = value;
    m_store.setValue(QStringLiteral("songCacheMegabytes"), value);
    emit songCacheMegabytesChanged();
}

void Settings::setCrossfadeEnabled(bool value)
{
    if (m_crossfadeEnabled == value) {
        return;
    }
    m_crossfadeEnabled = value;
    m_store.setValue(QStringLiteral("crossfadeEnabled"), value);
    emit crossfadeEnabledChanged();
}

void Settings::setCrossfadeDurationSeconds(int raw)
{
    const int value = std::clamp(raw, 1, 12);
    if (m_crossfadeDurationSeconds == value) {
        return;
    }
    m_crossfadeDurationSeconds = value;
    m_store.setValue(QStringLiteral("crossfadeDurationSeconds"), value);
    emit crossfadeDurationSecondsChanged();
}

void Settings::setCrossfadeWithinAlbums(bool value)
{
    if (m_crossfadeWithinAlbums == value) {
        return;
    }
    m_crossfadeWithinAlbums = value;
    m_store.setValue(QStringLiteral("crossfadeWithinAlbums"), value);
    emit crossfadeWithinAlbumsChanged();
}

void Settings::setAutomix(bool value)
{
    if (m_automix == value) {
        return;
    }
    m_automix = value;
    m_store.setValue(QStringLiteral("automix"), value);
    emit automixChanged();
}

void Settings::setShuffleMode(const QString &value)
{
    if (m_shuffleMode == value) {
        return;
    }
    m_shuffleMode = value;
    m_store.setValue(QStringLiteral("shuffleMode"), value);
    emit shuffleModeChanged();
}

void Settings::setHistoryPausedUntil(qint64 value)
{
    if (m_historyPausedUntil == value) {
        return;
    }
    m_historyPausedUntil = value;
    m_store.setValue(QStringLiteral("historyPausedUntil"), value);
    emit historyPausedUntilChanged();
}

void Settings::setYoutubeHistory(bool value)
{
    if (m_youtubeHistory == value) {
        return;
    }
    m_youtubeHistory = value;
    m_store.setValue(QStringLiteral("youtubeHistory"), value);
    emit youtubeHistoryChanged();
}

void Settings::setLyricsGlobalOffsetMs(int raw)
{
    const int value = std::clamp(raw, -2000, 2000);
    if (m_lyricsGlobalOffsetMs == value) {
        return;
    }
    m_lyricsGlobalOffsetMs = value;
    m_store.setValue(QStringLiteral("lyricsGlobalOffsetMs"), value);
    emit lyricsGlobalOffsetMsChanged();
}

void Settings::setSongNotifications(bool raw)
{
    const bool value = raw;
    if (m_songNotifications == value) {
        return;
    }
    m_songNotifications = value;
    m_store.setValue(QStringLiteral("songNotifications"), value);
    emit songNotificationsChanged();
}

void Settings::setResumeLongSongs(bool raw)
{
    const bool value = raw;
    if (m_resumeLongSongs == value) {
        return;
    }
    m_resumeLongSongs = value;
    m_store.setValue(QStringLiteral("resumeLongSongs"), value);
    emit resumeLongSongsChanged();
}

void Settings::setReplayGainMode(const QString &raw)
{
    const QString value = oneOf(raw, {QStringLiteral("auto"), QStringLiteral("album"), QStringLiteral("track")}, QStringLiteral("auto"));
    if (m_replayGainMode == value) {
        return;
    }
    m_replayGainMode = value;
    m_store.setValue(QStringLiteral("replayGainMode"), value);
    emit replayGainModeChanged();
}

void Settings::setReplayGainPreampDb(double raw)
{
    const double value = (std::isfinite(raw) ? std::clamp(raw, -15.0, 15.0) : 0.0);
    if (m_replayGainPreampDb == value) {
        return;
    }
    m_replayGainPreampDb = value;
    m_store.setValue(QStringLiteral("replayGainPreampDb"), value);
    emit replayGainPreampDbChanged();
}

void Settings::setReplayGainUntaggedDb(double raw)
{
    const double value = (std::isfinite(raw) ? std::clamp(raw, -15.0, 15.0) : 0.0);
    if (m_replayGainUntaggedDb == value) {
        return;
    }
    m_replayGainUntaggedDb = value;
    m_store.setValue(QStringLiteral("replayGainUntaggedDb"), value);
    emit replayGainUntaggedDbChanged();
}

void Settings::setLivingBackdrop(bool value)
{
    if (m_livingBackdrop == value) {
        return;
    }
    m_livingBackdrop = value;
    m_store.setValue(QStringLiteral("livingBackdrop"), value);
    emit livingBackdropChanged();
}

void Settings::setBackdropBlur(double raw)
{
    const double value = bounded(raw, 0.0, 60.0, m_backdropBlur);
    if (m_backdropBlur == value) {
        return;
    }
    m_backdropBlur = value;
    m_store.setValue(QStringLiteral("backdropBlur"), value);
    emit backdropBlurChanged();
}

void Settings::setBackdropReactivity(double raw)
{
    const double value = bounded(raw, 0.0, 3.0, m_backdropReactivity);
    if (m_backdropReactivity == value) {
        return;
    }
    m_backdropReactivity = value;
    m_store.setValue(QStringLiteral("backdropReactivity"), value);
    emit backdropReactivityChanged();
}

void Settings::setDebuggingEnabled(bool value)
{
    if (m_debuggingEnabled == value) {
        return;
    }
    m_debuggingEnabled = value;
    m_store.setValue(QStringLiteral("debuggingEnabled"), value);
    emit debuggingEnabledChanged();
}

void Settings::setPinnedPlaylistsExpanded(bool value)
{
    if (m_pinnedPlaylistsExpanded == value) {
        return;
    }
    m_pinnedPlaylistsExpanded = value;
    m_store.setValue(QStringLiteral("pinnedPlaylistsExpanded"), value);
    emit pinnedPlaylistsExpandedChanged();
}

void Settings::setAllPlaylistsExpanded(bool value)
{
    if (m_allPlaylistsExpanded == value) {
        return;
    }
    m_allPlaylistsExpanded = value;
    m_store.setValue(QStringLiteral("allPlaylistsExpanded"), value);
    emit allPlaylistsExpandedChanged();
}

void Settings::setImmersivePlayerPanel(const QString &raw)
{
    const QString value = oneOf(raw, {QStringLiteral("artwork"), QStringLiteral("lyrics"), QStringLiteral("queue"), QStringLiteral("sleep"), QStringLiteral("audio")}, QStringLiteral("lyrics"));
    if (m_immersivePlayerPanel == value) {
        return;
    }
    m_immersivePlayerPanel = value;
    m_store.setValue(QStringLiteral("immersivePlayerPanel"), value);
    emit immersivePlayerPanelChanged();
}

void Settings::setSleepTimerFade(const QString &raw)
{
    const QString value = oneOf(raw, {QStringLiteral("none"), QStringLiteral("finalSeconds"), QStringLiteral("entire")}, QStringLiteral("finalSeconds"));
    if (m_sleepTimerFade == value) {
        return;
    }
    m_sleepTimerFade = value;
    m_store.setValue(QStringLiteral("sleepTimerFade"), value);
    emit sleepTimerFadeChanged();
}

void Settings::setReduceMotion(bool value)
{
    if (m_reduceMotion == value) {
        return;
    }
    m_reduceMotion = value;
    m_store.setValue(QStringLiteral("reduceMotion"), value);
    emit reduceMotionChanged();
}

void Settings::setPerformanceMode(bool value)
{
    if (m_performanceMode == value) {
        return;
    }
    m_performanceMode = value;
    m_store.setValue(QStringLiteral("performanceMode"), value);
    emit performanceModeChanged();
}

void Settings::setNoShapes(bool value)
{
    if (m_noShapes == value) {
        return;
    }
    m_noShapes = value;
    m_store.setValue(QStringLiteral("noShapes"), value);
    emit noShapesChanged();
}

void Settings::setThemeSource(const QString &raw)
{
    const QString value = raw.trimmed();
    if (value.isEmpty() || m_themeSource == value) {
        return;
    }
    m_themeSource = value;
    m_store.setValue(QStringLiteral("themeSource"), value);
    emit themeSourceChanged();
}

void Settings::setThemeMode(const QString &raw)
{
    const QString value = oneOf(raw, {QStringLiteral("system"), QStringLiteral("light"), QStringLiteral("dark")}, QStringLiteral("system"));
    if (m_themeMode == value) {
        return;
    }
    m_themeMode = value;
    m_store.setValue(QStringLiteral("themeMode"), value);
    emit themeModeChanged();
}

void Settings::setMatugenColorsPath(const QString &raw)
{
    const QString value = raw.trimmed();
    if (m_matugenColorsPath == value) {
        return;
    }
    m_matugenColorsPath = value;
    m_store.setValue(QStringLiteral("matugenColorsPath"), value);
    emit matugenColorsPathChanged();
}

void Settings::setShowWindowControls(bool value)
{
    if (m_showWindowControls == value) {
        return;
    }
    m_showWindowControls = value;
    m_store.setValue(QStringLiteral("showWindowControls"), value);
    emit showWindowControlsChanged();
}

void Settings::setWindowControlsOnRight(bool value)
{
    if (m_windowControlsOnRight == value) {
        return;
    }
    m_windowControlsOnRight = value;
    m_store.setValue(QStringLiteral("windowControlsOnRight"), value);
    emit windowControlsOnRightChanged();
}

void Settings::setStatsSource(const QString &value)
{
    if (m_statsSource == value || (value != QLatin1StringView("statsfm") && value != QLatin1StringView("local"))) {
        return;
    }
    m_statsSource = value;
    m_store.setValue(QStringLiteral("statsSource"), value);
    emit statsSourceChanged();
}

void Settings::setStatsFmUsername(const QString &value)
{
    const QString trimmed = value.trimmed();
    if (m_statsFmUsername == trimmed) {
        return;
    }
    m_statsFmUsername = trimmed;
    m_store.setValue(QStringLiteral("statsFmUsername"), trimmed);
    emit statsFmUsernameChanged();
}

void Settings::setTrackListening(bool value)
{
    if (m_trackListening == value) {
        return;
    }
    m_trackListening = value;
    m_store.setValue(QStringLiteral("trackListening"), value);
    emit trackListeningChanged();
}

void Settings::setNativeTitleBar(bool value)
{
    if (m_nativeTitleBar == value) {
        return;
    }
    m_nativeTitleBar = value;
    m_store.setValue(QStringLiteral("nativeTitleBar"), value);
    emit nativeTitleBarChanged();
}

void Settings::setTrayIcon(bool value)
{
    if (m_trayIcon == value) {
        return;
    }
    m_trayIcon = value;
    m_store.setValue(QStringLiteral("trayIcon"), value);
    emit trayIconChanged();
}

void Settings::setZoom(double raw)
{
    const double value = bounded(raw, 0.5, 2.0, m_zoom);
    if (qFuzzyCompare(m_zoom, value)) {
        return;
    }
    m_zoom = value;
    m_store.setValue(QStringLiteral("zoom"), value);
    emit zoomChanged();
}

void Settings::setSidebarWidth(int raw)
{
    const int width = std::clamp(raw, 0, kWidestSidebar);
    if (m_sidebarWidth == width) return;
    m_sidebarWidth = width;
    m_store.setValue(QStringLiteral("sidebarWidth"), width);
    emit sidebarWidthChanged();
}

void Settings::setLyricsPanelWidth(int raw)
{
    const int width = std::clamp(raw, minimumLyricsPanelWidth(), maximumLyricsPanelWidth());
    if (m_lyricsPanelWidth == width) {
        return;
    }
    m_lyricsPanelWidth = width;
    m_store.setValue(QStringLiteral("lyricsPanelWidth"), width);
    emit lyricsPanelWidthChanged();
}


void Settings::setDiscordEnabled(bool value)
{
    if (m_discordEnabled == value) return;
    m_discordEnabled = value;
    m_store.setValue(QStringLiteral("discordEnabled"), value);
    emit discordEnabledChanged();
}

void Settings::setDiscordApplicationId(const QString &raw)
{
    const QString value = raw.trimmed();
    if (!value.isEmpty() && !QRegularExpression(QStringLiteral("^[0-9]{17,20}$")).match(value).hasMatch()) return;
    if (m_discordApplicationId == value) return;
    m_discordApplicationId = value;
    m_store.setValue(QStringLiteral("discordApplicationId"), value);
    emit discordApplicationIdChanged();
}
void Settings::setLanguage(const QString &raw)
{
    QString value = interfaceLanguage(raw);
    if (!Translations::isLanguageEnabled(value)) {
        value = QStringLiteral("en");
    }
    if (m_language == value) return;
    m_language = value;
    m_store.setValue(QStringLiteral("language"), value);
    emit languageChanged();
}

bool Settings::isRussianEnabled() const
{
    return Translations::isLanguageEnabled(QStringLiteral("ru"));
}

bool Settings::isGermanEnabled() const
{
    return Translations::isLanguageEnabled(QStringLiteral("de"));
}

QString Settings::disabledLanguageMessage() const
{
    return Translations::disabledLanguageMessage();
}

bool Settings::isLanguageEnabled(const QString &language) const
{
    return Translations::isLanguageEnabled(language);
}

void Settings::enforceEnabledLanguage()
{
    const bool reverted = !Translations::isLanguageEnabled(m_language);
    if (reverted) {
        m_language = QStringLiteral("en");
        m_store.setValue(QStringLiteral("language"), m_language);
        m_revertedDisabledLanguage = true;
        if (auto *errors = ErrorCenter::instance()) {
            errors->show(Translations::disabledLanguageErrorMessage());
            m_revertedDisabledLanguage = false;
        }
    }
    emit languageAvailabilityChanged();
    if (reverted) {
        emit languageChanged();
    }
}

bool Settings::takeRevertedDisabledLanguage()
{
    const bool reverted = m_revertedDisabledLanguage;
    m_revertedDisabledLanguage = false;
    return reverted;
}

void Settings::setLoggingEnabled(bool value)
{
    if (m_loggingEnabled == value) {
        return;
    }
    m_loggingEnabled = value;
    m_store.setValue(QStringLiteral("loggingEnabled"), value);
    if (value) {
        logging::applyEnvironmentVariables();
    }
    emit loggingEnabledChanged();
}

bool Settings::isLoggingActive() const
{
    return logging::isActive();
}

QString Settings::logDirectory() const
{
    return paths::logDirectory();
}

QString Settings::logFilePath() const
{
    return paths::logFilePath();
}

void Settings::openLogsFolder() const
{
    QDesktopServices::openUrl(QUrl::fromLocalFile(paths::logDirectory()));
}

void Settings::openLogFile() const
{
    QDesktopServices::openUrl(QUrl::fromLocalFile(paths::logFilePath()));
}

} // namespace swiftify
