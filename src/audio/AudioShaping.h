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

#include "audio/ParametricEq.h"

#include <QList>
#include <optional>
#include <QObject>
#include <QStringList>
#include <QtQml/qqmlregistration.h>

class QQmlEngine;
class QJSEngine;

namespace swiftify {

class PlaybackCore;
class Settings;
class SpotifySession;

/// a named equalizer curve, built in or saved (EqualizerPreset.swift)
struct EqualizerPreset {
    QString name;
    QList<double> gains;

    bool matches(const QList<double> &other) const;
    static const QList<EqualizerPreset> &builtIn();
};

/// the equalizer, and tempo and pitch (AudioShaping.swift). the panel binds
/// here; the core is only ever handed the result.
class AudioShaping : public QObject {
    Q_OBJECT
    QML_NAMED_ELEMENT(Sound)
    QML_SINGLETON

    Q_PROPERTY(QList<qreal> frequencies READ frequencies CONSTANT FINAL)
    Q_PROPERTY(QStringList bandLabels READ bandLabels CONSTANT FINAL)
    Q_PROPERTY(QList<qreal> gains READ gains NOTIFY gainsChanged FINAL)
    Q_PROPERTY(double preampGain READ preampGain WRITE setPreampGain NOTIFY preampGainChanged FINAL)
    Q_PROPERTY(bool equalizerEnabled READ isEqualizerEnabled WRITE setEqualizerEnabled NOTIFY equalizerEnabledChanged FINAL)
    Q_PROPERTY(double tempo READ tempo WRITE setTempo NOTIFY shapingChanged FINAL)
    Q_PROPERTY(double pitch READ pitch WRITE setPitch NOTIFY shapingChanged FINAL)
    Q_PROPERTY(bool preservesPitch READ preservesPitch WRITE setPreservesPitch NOTIFY shapingChanged FINAL)
    Q_PROPERTY(QStringList presetNames READ presetNames NOTIFY presetsChanged FINAL)
    Q_PROPERTY(QString activePresetName READ activePresetName NOTIFY gainsChanged FINAL)
    Q_PROPERTY(bool flat READ isFlat NOTIFY gainsChanged FINAL)
    Q_PROPERTY(bool neutral READ isNeutral NOTIFY neutralChanged FINAL)
    /// -1 only the left side, 1 only the right
    Q_PROPERTY(double balance READ balance WRITE setBalance NOTIFY channelMixChanged FINAL)
    Q_PROPERTY(bool mono READ isMono WRITE setMono NOTIFY channelMixChanged FINAL)
    Q_PROPERTY(bool swapChannels READ swapsChannels WRITE setSwapChannels NOTIFY channelMixChanged FINAL)
    /// karaoke takes the voice out of songs, or `vocalReduction` (0 to 1) of it
    Q_PROPERTY(bool karaoke READ isKaraoke WRITE setKaraoke NOTIFY karaokeChanged FINAL)
    Q_PROPERTY(double vocalReduction READ vocalReduction WRITE setVocalReduction NOTIFY karaokeChanged FINAL)
    /// headphone crossfeed: 0 off, 1 default, 2 Chu Moy, 3 Jan Meier (libbs2b)
    Q_PROPERTY(int crossfeed READ crossfeed WRITE setCrossfeed NOTIFY channelMixChanged FINAL)
    /// the imported parametric profile's file name, empty without one
    Q_PROPERTY(QString parametricName READ parametricName NOTIFY parametricChanged FINAL)
    Q_PROPERTY(int parametricFilterCount READ parametricFilterCount NOTIFY parametricChanged FINAL)
    Q_PROPERTY(bool parametricEnabled READ isParametricEnabled WRITE setParametricEnabled NOTIFY parametricChanged FINAL)
    /// the speed or the equalizer comes from the playing album's or
    /// playlist's playback profile: the controls then change the profile
    Q_PROPERTY(bool tempoFromProfile READ tempoFromProfile NOTIFY layerChanged FINAL)
    Q_PROPERTY(bool equalizerFromProfile READ equalizerFromProfile NOTIFY layerChanged FINAL)

public:
    static constexpr double kMaximumGain = 12.0;
    static constexpr double kMinimumTempo = 0.5;
    static constexpr double kMaximumTempo = 2.0;
    static constexpr double kMaximumPitch = 12.0;

    AudioShaping(PlaybackCore *core, Settings *settings, SpotifySession *session, QObject *parent = nullptr);
    ~AudioShaping() override;

    static AudioShaping *instance();
    static AudioShaping *create(QQmlEngine *, QJSEngine *);

    QList<qreal> frequencies() const { return m_frequencies; }
    QStringList bandLabels() const;
    QList<qreal> gains() const { return m_layerGains ? *m_layerGains : m_gains; }
    /// the user's own curve, under any profile's
    QList<qreal> ownGains() const { return m_gains; }
    double preampGain() const { return m_preampGain; }
    void setPreampGain(double gain);
    bool isEqualizerEnabled() const { return m_layerGains || m_equalizerEnabled; }
    void setEqualizerEnabled(bool enabled);
    double tempo() const { return m_layerTempo.value_or(m_tempo); }
    void setTempo(double tempo);
    double pitch() const { return m_pitch; }
    void setPitch(double pitch);
    bool preservesPitch() const { return m_preservesPitch; }
    void setPreservesPitch(bool preserves);
    QStringList presetNames() const;
    QString activePresetName() const;
    bool isFlat() const;
    bool isNeutral() const;
    double balance() const { return m_balance; }
    void setBalance(double balance);
    bool isMono() const { return m_mono; }
    void setMono(bool mono);
    bool swapsChannels() const { return m_swapChannels; }
    void setSwapChannels(bool swap);
    bool isKaraoke() const { return m_karaoke; }
    void setKaraoke(bool karaoke);
    double vocalReduction() const { return m_vocalReduction; }
    void setVocalReduction(double strength);
    int crossfeed() const { return m_crossfeed; }
    void setCrossfeed(int level);
    QString parametricName() const { return m_parametricName; }
    int parametricFilterCount() const { return int(m_parametric.filters.size()); }
    bool isParametricEnabled() const { return m_parametricEnabled; }
    void setParametricEnabled(bool enabled);

    /// reads an Equalizer APO / AutoEq parametric profile and plays through
    /// it; an empty string when it was taken, else what was wrong with it
    Q_INVOKABLE QString importParametricEq(const QUrl &file);
    Q_INVOKABLE void clearParametricEq();

    bool tempoFromProfile() const { return m_layerTempo.has_value(); }
    bool equalizerFromProfile() const { return m_layerGains.has_value(); }
    std::optional<double> layerTempo() const { return m_layerTempo; }
    std::optional<QList<double>> layerGains() const { return m_layerGains; }
    /// a playback profile's speed and curve over the user's own, which stay
    /// as they were kept; nullopt follows the user's
    void setLayer(std::optional<double> tempo, std::optional<QList<double>> gains);

    Q_INVOKABLE void setGain(int band, double gain);
    Q_INVOKABLE void applyPreset(const QString &name);
    /// a preset's curve, empty for no such preset
    Q_INVOKABLE QList<qreal> presetGains(const QString &name) const;
    /// saving over a name replaces it, the way saving a file does
    Q_INVOKABLE void savePreset(const QString &name);
    Q_INVOKABLE void deletePreset(const QString &name);
    /// built-ins cannot be deleted
    Q_INVOKABLE bool isSavedPreset(const QString &name) const;
    Q_INVOKABLE void reset();
    /// hands everything to the core again, for a fresh one
    void apply();

signals:
    void gainsChanged();
    void preampGainChanged();
    void equalizerEnabledChanged();
    void shapingChanged();
    void presetsChanged();
    void neutralChanged();
    void channelMixChanged();
    void karaokeChanged();
    void parametricChanged();
    void layerChanged();
    /// a control the profile holds was moved: the profile keeps the change
    void layerEdited();

private:
    void setGains(const QList<double> &gains);
    void applyPreamp();
    void applyEqualizer();
    void applyShaping();
    void applyChannelMix();
    void applyKaraoke();
    void applyParametric();
    void storeChannelMix();
    void storePresets();
    QList<EqualizerPreset> allPresets() const;

    PlaybackCore *m_core;
    Settings *m_settings;
    QList<qreal> m_frequencies;
    QList<double> m_gains;
    double m_preampGain = 0.0;
    bool m_equalizerEnabled = true;
    double m_tempo = 1;
    double m_pitch = 0;
    bool m_preservesPitch = true;
    double m_balance = 0;
    bool m_mono = false;
    bool m_swapChannels = false;
    int m_crossfeed = 0;
    bool m_karaoke = false;
    double m_vocalReduction = 1;
    ParametricProfile m_parametric;
    QString m_parametricName;
    bool m_parametricEnabled = true;
    QList<EqualizerPreset> m_savedPresets;
    std::optional<double> m_layerTempo;
    std::optional<QList<double>> m_layerGains;
};

} // namespace swiftify
