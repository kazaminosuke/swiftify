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

#include "playback/PlaybackProfiles.h"

#include "app/Settings.h"
#include "audio/AudioShaping.h"
#include "core/PlaybackCore.h"
#include "playback/PlaybackController.h"
#include "spotify/SpotifyError.h"

#include <QJSEngine>
#include <QJsonArray>
#include <QJsonDocument>

#include <algorithm>
#include <cmath>

namespace swiftify {

namespace {

const QString kProfilesKey = QStringLiteral("playbackProfiles");
/// more than anyone keeps; a bound on what a damaged file can make
constexpr int kMaximumProfiles = 2'000;

PlaybackProfiles *s_instance = nullptr;

QString key(const char *name)
{
    return QString::fromLatin1(name);
}

/// a profile cleaned of anything out of range: what the file says is not
/// trusted further than the controls could have set it
QJsonObject sanitized(const QJsonObject &raw)
{
    QJsonObject clean;
    const QString name = raw.value(key("name")).toString().left(200);
    if (!name.isEmpty()) clean.insert(key("name"), name);
    const double tempo = raw.value(key("tempo")).toDouble(qQNaN());
    if (std::isfinite(tempo)) {
        clean.insert(key("tempo"), std::clamp(tempo, AudioShaping::kMinimumTempo, AudioShaping::kMaximumTempo));
    }
    const QJsonArray gains = raw.value(key("gains")).toArray();
    if (!gains.isEmpty() && gains.size() <= 32) {
        QJsonArray bounded;
        for (const QJsonValue &gain : gains) {
            const double value = gain.toDouble(0);
            bounded.append(std::isfinite(value) ? std::clamp(value, -AudioShaping::kMaximumGain, AudioShaping::kMaximumGain) : 0.0);
        }
        clean.insert(key("gains"), bounded);
    }
    const int crossfade = raw.value(key("crossfade")).toInt(-1);
    if (crossfade >= 0) clean.insert(key("crossfade"), std::min(crossfade, 12));
    const int skip = raw.value(key("skipSilence")).toInt(-1);
    if (skip == 0 || skip == 1) clean.insert(key("skipSilence"), skip);
    return clean;
}

/// keeps something besides its name
bool chooses(const QJsonObject &profile)
{
    return profile.contains(key("tempo")) || profile.contains(key("gains")) || profile.contains(key("crossfade"))
        || profile.contains(key("skipSilence"));
}

} // namespace

PlaybackProfiles::PlaybackProfiles(Settings *settings, AudioShaping *sound, PlaybackController *player,
                                   PlaybackCore *core, QObject *parent)
    : QObject(parent)
    , m_settings(settings)
    , m_sound(sound)
    , m_player(player)
    , m_core(core)
{
    s_instance = this;
    load();
    connect(m_player, &PlaybackController::playingCollectionChanged, this, &PlaybackProfiles::follow);
    connect(m_sound, &AudioShaping::layerEdited, this, &PlaybackProfiles::keepEdit);
    connect(m_settings, &Settings::skipSilenceChanged, this, [this] {
        follow();
        emit activeChanged();
    });
    follow();
}

PlaybackProfiles::~PlaybackProfiles()
{
    if (s_instance == this) s_instance = nullptr;
}

PlaybackProfiles *PlaybackProfiles::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    return s_instance;
}

void PlaybackProfiles::load()
{
    const QJsonObject stored = QJsonDocument::fromJson(m_settings->value(kProfilesKey).toByteArray()).object();
    for (auto it = stored.begin(); it != stored.end() && m_profiles.size() < kMaximumProfiles; ++it) {
        const QJsonObject profile = sanitized(it.value().toObject());
        if (!it.key().isEmpty() && chooses(profile)) m_profiles.insert(it.key(), profile);
    }
}

void PlaybackProfiles::store()
{
    if (m_profiles.isEmpty()) {
        m_settings->remove(kProfilesKey);
    } else {
        m_settings->setValue(kProfilesKey, QJsonDocument(m_profiles).toJson(QJsonDocument::Compact));
    }
    emit profilesChanged();
}

QString PlaybackProfiles::activeName() const
{
    const QString name = m_profiles.value(m_active).toObject().value(key("name")).toString();
    return name.isEmpty() ? m_player->playingCollectionName() : name;
}

bool PlaybackProfiles::skipsSilence() const
{
    const int choice = m_profiles.value(m_active).toObject().value(key("skipSilence")).toInt(-1);
    return choice < 0 ? m_settings->skipSilence() : choice == 1;
}

bool PlaybackProfiles::skipSilenceFromProfile() const
{
    return m_profiles.value(m_active).toObject().contains(key("skipSilence"));
}

bool PlaybackProfiles::crossfadeFromProfile() const
{
    return m_profiles.value(m_active).toObject().contains(key("crossfade"));
}

bool PlaybackProfiles::crossfades() const
{
    return m_player->crossfadeEnabled();
}

QVariantMap PlaybackProfiles::profile(const QString &collection) const
{
    QVariantMap values = m_profiles.value(collection).toObject().toVariantMap();
    values.insert(key("crossfade"), values.value(key("crossfade"), -1));
    values.insert(key("skipSilence"), values.value(key("skipSilence"), -1));
    return values;
}

bool PlaybackProfiles::hasProfile(const QString &collection) const
{
    return m_profiles.contains(collection);
}

void PlaybackProfiles::setProfile(const QString &collection, const QString &name, const QVariantMap &values)
{
    if (collection.isEmpty()) return;
    QJsonObject raw = QJsonObject::fromVariantMap(values);
    raw.insert(key("name"), name);
    const QJsonObject profile = sanitized(raw);
    if (!chooses(profile)) {
        clearProfile(collection);
        return;
    }
    if (m_profiles.value(collection).toObject() == profile) return;
    if (!m_profiles.contains(collection) && m_profiles.size() >= kMaximumProfiles) return;
    m_profiles.insert(collection, profile);
    store();
    if (collection == m_player->playingCollection()) {
        m_active.clear();
        follow();
    }
}

void PlaybackProfiles::clearProfile(const QString &collection)
{
    if (!m_profiles.contains(collection)) return;
    m_profiles.remove(collection);
    store();
    if (collection == m_active) follow();
}

void PlaybackProfiles::follow()
{
    const QString playing = m_player->playingCollection();
    const QJsonObject profile = m_profiles.value(playing).toObject();
    const bool had = !m_active.isEmpty();
    m_active = profile.isEmpty() ? QString() : playing;

    std::optional<double> tempo;
    if (profile.contains(key("tempo"))) tempo = profile.value(key("tempo")).toDouble();
    std::optional<QList<double>> gains;
    if (profile.contains(key("gains"))) {
        QList<double> curve;
        for (const QJsonValue &gain : profile.value(key("gains")).toArray()) curve.append(gain.toDouble());
        gains = curve;
    }
    m_sound->setLayer(tempo, gains);
    m_player->setCrossfadeOverride(profile.value(key("crossfade")).toInt(-1));
    try {
        m_core->setSkipSilence(skipsSilence());
    } catch (const SpotifyError &) {
    }
    if (had || !m_active.isEmpty()) emit activeChanged();
}

void PlaybackProfiles::keepEdit()
{
    if (m_active.isEmpty()) return;
    QJsonObject profile = m_profiles.value(m_active).toObject();
    if (const std::optional<double> tempo = m_sound->layerTempo()) profile.insert(key("tempo"), *tempo);
    if (const std::optional<QList<double>> gains = m_sound->layerGains()) {
        QJsonArray curve;
        for (double gain : *gains) curve.append(gain);
        profile.insert(key("gains"), curve);
    }
    m_profiles.insert(m_active, profile);
    store();
}

} // namespace swiftify
