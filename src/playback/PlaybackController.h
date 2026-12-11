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

#include "playback/Shuffle.h"
#include "core/Async.h"
#include "library/SongListModel.h"
#include "playback/InteractionState.h"
#include "playback/Lyrics.h"
#include "playback/LyricsStore.h"
#include "spotify/SpotifyTypes.h"

#include <functional>
#include <QCache>
#include <QDateTime>
#include <QDeadlineTimer>
#include <QElapsedTimer>
#include <QObject>
#include <QSet>
#include <QTimer>
#include <QUrl>
#include <QtQml/qqmlregistration.h>

#include <limits>
#include <optional>

class QQmlEngine;
class QJSEngine;

namespace swiftify {

class ErrorCenter;
class PlaybackCore;
struct PlaybackClock;
class Settings;
class SpotifySession;

/// the player: queue, transport, volume, lyrics and the sleep timer. the
/// transport half of PlayerModel.swift, with the same rule underneath it all:
/// nothing but a person pressing play, choosing a song, or a queue that is
/// already playing may start sound.
class PlaybackController : public QObject {
    Q_OBJECT
    QML_NAMED_ELEMENT(Player)
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    QML_SINGLETON

    Q_PROPERTY(swiftify::Song currentSong READ currentSong NOTIFY currentSongChanged FINAL)
    Q_PROPERTY(QUrl currentArtworkUrl READ currentArtworkUrl NOTIFY currentArtworkChanged FINAL)
    Q_PROPERTY(bool hasSong READ hasSong NOTIFY currentSongChanged FINAL)
    /// how long the crossfade into the current song lasts, 0 when it started without one
    Q_PROPERTY(int crossfadeMs READ crossfadeMs NOTIFY currentSongChanged FINAL)
    Q_PROPERTY(bool playing READ isPlaying NOTIFY playingChanged FINAL)
    Q_PROPERTY(bool loading READ isLoading NOTIFY loadingChanged FINAL)
    /// the format the current YouTube Music track streams in, as delivered
    /// ("Opus · 135 kbps · 48 kHz"), empty for other sources
    Q_PROPERTY(QString streamFormat READ streamFormat NOTIFY streamFormatChanged FINAL)
    /// a dropped connection is being retried for the current song
    Q_PROPERTY(bool reconnecting READ isReconnecting NOTIFY streamFormatChanged FINAL)
    /// whole seconds' worth of change only, or a jump back
    Q_PROPERTY(int positionMs READ positionMs NOTIFY positionChanged FINAL)
    Q_PROPERTY(quint32 livePositionMs READ livePositionMs NOTIFY livePositionChanged FINAL)
    Q_PROPERTY(int durationMs READ durationMs NOTIFY durationChanged FINAL)
    Q_PROPERTY(double volume READ volume WRITE setVolume NOTIFY volumeChanged FINAL)
    Q_PROPERTY(bool shuffle READ isShuffleEnabled NOTIFY shuffleChanged FINAL)
    Q_PROPERTY(RepeatMode repeatMode READ repeatMode NOTIFY repeatModeChanged FINAL)
    Q_PROPERTY(bool canSkipBackward READ canSkipBackward NOTIFY queueChanged FINAL)
    Q_PROPERTY(bool canSkipForward READ canSkipForward NOTIFY queueChanged FINAL)
    Q_PROPERTY(swiftify::SongListModel *upNext READ upNext CONSTANT FINAL)
    Q_PROPERTY(swiftify::SongListModel *previouslyPlayed READ previouslyPlayed CONSTANT FINAL)

    Q_PROPERTY(swiftify::LyricsModel *lyrics READ lyrics CONSTANT FINAL)
    Q_PROPERTY(bool hasLyrics READ hasLyrics NOTIFY lyricsChanged FINAL)
    Q_PROPERTY(bool lyricsSynchronized READ lyricsSynchronized NOTIFY lyricsChanged FINAL)
    Q_PROPERTY(QString lyricsProvider READ lyricsProvider NOTIFY lyricsChanged FINAL)
    Q_PROPERTY(bool lyricsOriginalVersion READ lyricsOriginalVersion NOTIFY lyricsChanged FINAL)
    Q_PROPERTY(bool loadingLyrics READ isLoadingLyrics NOTIFY lyricsChanged FINAL)
    /// the song was there when the app started, and its lyrics are looked for
    /// once it plays
    Q_PROPERTY(bool lyricsAwaitPlay READ lyricsAwaitPlay NOTIFY lyricsChanged FINAL)
    Q_PROPERTY(QString lyricsMessage READ lyricsMessage NOTIFY lyricsChanged FINAL)
    Q_PROPERTY(int activeLyricIndex READ activeLyricIndex NOTIFY activeLyricIndexChanged FINAL)
    /// the lines being sung, which are more than one when singers overlap
    Q_PROPERTY(int firstSungLyric READ firstSungLyric NOTIFY sungLyricsChanged FINAL)
    Q_PROPERTY(int lastSungLyric READ lastSungLyric NOTIFY sungLyricsChanged FINAL)
    Q_PROPERTY(int activeLyricWord READ activeLyricWord NOTIFY activeLyricWordChanged FINAL)
    Q_PROPERTY(bool canEditLyrics READ canEditLyrics NOTIFY lyricsChanged FINAL)
    /// the song can take a lyrics file of the person's own
    Q_PROPERTY(bool canAttachLyrics READ canAttachLyrics NOTIFY lyricsChanged FINAL)
    /// the current song shows a lyrics file kept for it on this computer
    Q_PROPERTY(bool hasLocalLyrics READ hasLocalLyrics NOTIFY lyricsChanged FINAL)
    Q_PROPERTY(int lyricsDelayMs READ lyricsDelayMs WRITE setLyricsDelayMs NOTIFY lyricsDelayChanged FINAL)
    /// what lyrics are shown with: the song's own offset and the one for every song
    Q_PROPERTY(int lyricsOffsetMs READ lyricsOffsetMs NOTIFY lyricsDelayChanged FINAL)

    /// the panel beside the music: "lyrics", "queue", "sleep", "sound" or none
    Q_PROPERTY(QString sidePanel READ sidePanel WRITE setSidePanel NOTIFY panelsChanged FINAL)
    Q_PROPERTY(bool showingLyrics READ isShowingLyrics WRITE setShowingLyrics NOTIFY panelsChanged FINAL)
    Q_PROPERTY(bool showingQueue READ isShowingQueue WRITE setShowingQueue NOTIFY panelsChanged FINAL)

    Q_PROPERTY(bool sleepTimerRunning READ isSleepTimerRunning NOTIFY sleepTimerChanged FINAL)
    Q_PROPERTY(QDateTime sleepTimerDeadline READ sleepTimerDeadline NOTIFY sleepTimerChanged FINAL)
    /// the running timer's whole length in seconds, for how much is left
    Q_PROPERTY(double sleepTimerDuration READ sleepTimerDuration NOTIFY sleepTimerChanged FINAL)
    Q_PROPERTY(bool volumeManagedBySleepTimer READ isVolumeManagedBySleepTimer NOTIFY sleepTimerChanged FINAL)
    /// the timer runs until the song playing ends rather than for a set time
    Q_PROPERTY(bool sleepTimerAtSongEnd READ isSleepTimerAtSongEnd NOTIFY sleepTimerChanged FINAL)
    /// how many songs end before it stops, counting the one playing; 0 for a set time
    Q_PROPERTY(int sleepTimerSongsLeft READ sleepTimerSongsLeft NOTIFY sleepTimerChanged FINAL)

    /// A-B repeat: where the section starts, -1 while no mark is set
    Q_PROPERTY(int loopStartMs READ loopStartMs NOTIFY loopChanged FINAL)
    /// A-B repeat: where it ends, -1 until the second mark
    Q_PROPERTY(int loopEndMs READ loopEndMs NOTIFY loopChanged FINAL)
    /// both marks are set and playback returns to the first at the second
    Q_PROPERTY(bool loopActive READ isLoopActive NOTIFY loopChanged FINAL)
    /// the album or playlist the queue was started from ("album:<id>",
    /// "playlist:<id>"), and its name: empty for a song played on its own
    Q_PROPERTY(QString playingCollection READ playingCollection NOTIFY playingCollectionChanged FINAL)
    Q_PROPERTY(QString playingCollectionName READ playingCollectionName NOTIFY playingCollectionChanged FINAL)

    /// the core is analysing audio for the visualizers
    Q_PROPERTY(bool analysisActive READ isAnalysisActive NOTIFY analysisActiveChanged FINAL)
    /// anything would show the loading pulse if a song were loading
    Q_PROPERTY(bool loadingPulseVisible READ isLoadingPulseVisible NOTIFY analysisActiveChanged FINAL)
    /// a window showing visualizers is on screen and not covered
    Q_PROPERTY(bool visualizerPresentationActive READ isVisualizerPresentationActive WRITE setVisualizerPresentationActive NOTIFY analysisActiveChanged FINAL)

public:
    enum class RepeatMode { Off, All, One };
    Q_ENUM(RepeatMode)

    PlaybackController(PlaybackCore *core, SpotifySession *session, Settings *settings, ErrorCenter *errors,
                       QObject *parent = nullptr, bool youtubeMusic = false);
    ~PlaybackController() override;
    void youtubeSessionChanged(bool explicitChange);
    void setYoutubeSignedIn(bool signedIn);
    void setYoutubeHistoryDelayMs(int delayMs);

    static PlaybackController *instance();
    static PlaybackController *create(QQmlEngine *, QJSEngine *);

    Song currentSong() const { return m_currentSong.value_or(Song {}); }
    QUrl currentArtworkUrl() const { return m_currentArtworkUrl; }
    bool hasSong() const { return m_currentSong.has_value(); }
    int crossfadeMs() const { return int(m_crossfadeMs); }
    /// what is left of the crossfade into the current song
    int crossfadeRemainingMs() const;
    bool isPlaying() const { return m_playing; }
    bool isLoading() const { return m_loading; }
    int positionMs() const { return int(m_publishedPositionMs); }
    /// where playback really is, polled four times a second
    quint64 mediaClockRevision() const { return m_clockRevision; }
    quint32 livePositionMs() const { return m_livePositionMs; }
    int durationMs() const { return int(m_durationMs); }
    double volume() const { return m_volume; }
    bool isShuffleEnabled() const { return m_shuffle; }
    RepeatMode repeatMode() const { return m_repeatMode; }
    bool canSkipBackward() const;
    bool canSkipForward() const;
    SongListModel *upNext() const { return m_upNext; }
    SongListModel *previouslyPlayed() const { return m_previouslyPlayed; }
    QList<Song> upNextSongs() const;
    QList<Song> previouslyPlayedSongs() const;
    std::optional<Song> upcomingSong() const;
    std::optional<Song> precedingSong() const;
    /// the queue in play order, shuffled or not, for the media session
    const QList<Song> &activeQueue() const;
    int currentQueueIndex() const;
    quint64 queueRevision() const { return m_queueRevision; }

    LyricsModel *lyrics() const { return m_lyricsModel; }
    bool hasLyrics() const { return m_lyrics.has_value(); }
    bool lyricsSynchronized() const { return m_lyrics && m_lyrics->synchronized; }
    QString lyricsProvider() const { return m_lyrics ? m_lyrics->provider : QString(); }
    bool isLoadingLyrics() const { return m_loadingLyrics; }
    bool lyricsAwaitPlay() const { return m_currentSong && !m_lyrics && !m_loadingLyrics && m_lyricsMessage.isEmpty(); }
    QString lyricsMessage() const { return m_lyricsMessage; }
    int activeLyricIndex() const { return m_activeLyricIndex; }
    int firstSungLyric() const { return m_sungLyrics.first; }
    int lastSungLyric() const { return m_sungLyrics.second; }
    int activeLyricWord() const { return m_activeLyricWord; }
    bool lyricsOriginalVersion() const { return m_lyrics && m_lyrics->originalVersion; }
    Q_INVOKABLE qreal lyricPlayheadMs() const;
    /// the synchronized line sung at `positionMs` of the song, offsets
    /// applied; empty between lines and for unsynchronized lyrics
    Q_INVOKABLE QString lyricLineTextAt(int positionMs) const;
    bool canEditLyrics() const;
    int lyricsDelayMs() const { return m_lyricsDelayMs; }
    int lyricsOffsetMs() const;
    void setLyricsDelayMs(int delayMs);

    QString sidePanel() const { return m_sidePanel; }
    void setSidePanel(const QString &panel);
    bool isShowingLyrics() const { return m_sidePanel == QLatin1StringView("lyrics"); }
    bool isShowingQueue() const { return m_sidePanel == QLatin1StringView("queue"); }
    void setShowingLyrics(bool showing);
    void setShowingQueue(bool showing);

    bool isSleepTimerRunning() const { return m_sleepTimerDeadline.isValid(); }
    QDateTime sleepTimerDeadline() const { return m_sleepTimerDeadline; }
    double sleepTimerDuration() const { return m_sleepTimerDurationSeconds; }
    bool isSleepTimerAtSongEnd() const { return m_sleepAtSongEnd; }
    int sleepTimerSongsLeft() const { return m_sleepAtSongEnd ? m_sleepSongsLeft : 0; }
    bool isVolumeManagedBySleepTimer() const;
    int loopStartMs() const { return m_loopStartMs; }
    int loopEndMs() const { return m_loopEndMs; }
    bool isLoopActive() const { return m_loopStartMs >= 0 && m_loopEndMs > m_loopStartMs; }

    bool isAnalysisActive() const { return m_analysisActive; }
    bool isLoadingPulseVisible() const { return m_visualizersEnabled && m_presentationActive; }
    bool isVisualizerPresentationActive() const { return m_presentationActive; }
    void setVisualizerPresentationActive(bool active);

    // --- actions ---------------------------------------------------------------

    /// plays `song` with `queue` as what follows; a song outside the queue
    /// plays on its own.
    void play(const Song &song, const QList<Song> &queue, bool fromSearch = false);
    /// plays row `index` of a list, with the list as the queue
    Q_INVOKABLE void playFromModel(swiftify::SongListModel *model, int index, bool fromSearch = false);
    /// plays the list from a random song with shuffle on
    Q_INVOKABLE void shufflePlay(swiftify::SongListModel *model);
    /// plays the list from its first song with shuffle off
    Q_INVOKABLE void playInOrder(swiftify::SongListModel *model);
    Q_INVOKABLE void playSong(const swiftify::Song &song);
    /// plays a song from part-way through; the one playing goes there
    void playFrom(const Song &song, int positionMs);
    QString playingCollection() const { return m_playingCollection; }
    QString playingCollectionName() const { return m_playingCollectionName; }
    /// a playback profile's crossfade: -1 follows the settings, 0 is off,
    /// more is its length in seconds
    void setCrossfadeOverride(int seconds);
    /// how often and how lately each song was heard, for the Favourites
    /// shuffle: asked for each time a queue is shuffled
    /// where lyrics that were found are kept; nowhere unless it is set
    void setLyricsDirectory(const QString &directory) { m_lyricsStore.setDirectory(directory); }
    void setPlayCounts(std::function<shuffle::PlayCounts()> source) { m_playCounts = std::move(source); }
    bool crossfadeEnabled() const;
    int crossfadeSeconds() const;
    /// debugging: plays a song whose load never finishes, so the loading
    /// animation of every visualizer can be watched for as long as wanted.
    /// it waits as a real load does, until paused, skipped or replaced
    Q_INVOKABLE void playLoadingTest();
    /// the never-loading song's uri
    static constexpr auto kLoadingTestUri = "swiftify:debug:loading";
    Q_INVOKABLE void playNext(const swiftify::Song &song);
    Q_INVOKABLE void playLast(const swiftify::Song &song);
    Q_INVOKABLE bool canMoveQueuedSong(const swiftify::Song &song, int direction) const;
    Q_INVOKABLE void moveQueuedSong(const swiftify::Song &song, int direction);
    Q_INVOKABLE bool canMoveQueuedSongTo(const swiftify::Song &song, int upcomingIndex) const;
    Q_INVOKABLE void moveQueuedSongTo(const swiftify::Song &song, int upcomingIndex);
    Q_INVOKABLE void removeQueuedSong(const swiftify::Song &song);
    /// Extend the radio queue only while it is still the queue that requested the page.
    void appendRadioTracks(quint64 queueRevision, const QList<Song> &tracks);
    /// songs of one's own whose files now say something else (an edit of
    /// their tags): the ones queued, playing or played take it on, each
    /// staying the occurrence it was
    void refreshSongDetails(const QList<Song> &fresh);
    Q_INVOKABLE void playFromQueue(const swiftify::Song &song);
    Q_INVOKABLE void togglePlayback();
    Q_INVOKABLE void pause();
    /// play from where it is, rebuilding the output or reloading as needed
    Q_INVOKABLE void resume();
    Q_INVOKABLE void skipForward();
    /// restarts the song when more than 3 s in, otherwise goes back one
    Q_INVOKABLE void skipBackward();
    /// always leaves the current song
    Q_INVOKABLE void skipToPreviousSong();
    Q_INVOKABLE void seek(int positionMs);
    Q_INVOKABLE void seekBy(int offsetMs);
    Q_INVOKABLE void setVolume(double volume);
    Q_INVOKABLE void adjustVolume(double delta);
    Q_INVOKABLE void toggleMute();
    Q_INVOKABLE void toggleShuffle();
    Q_INVOKABLE void reshuffle();
    Q_INVOKABLE void cycleRepeatMode();
    Q_INVOKABLE void toggleLyricsPanel();
    Q_INVOKABLE void toggleQueuePanel();
    /// shows a side panel, or puts it away if it is the one shown
    Q_INVOKABLE void toggleSidePanel(const QString &panel);
    Q_INVOKABLE void seekToLyricLine(int index);
    Q_INVOKABLE QVariantMap lyricLineForEditing(int index) const;
    Q_INVOKABLE bool saveLyricLine(int index, QString timeMs, QString text);
    /// copies an .lrc or .ttml file to this computer's lyrics for the current
    /// song, where it takes priority over every provider
    Q_INVOKABLE bool attachLyricsFile(const QUrl &file);
    /// forgets the current song's own lyrics file and asks the providers again
    Q_INVOKABLE void detachLocalLyrics();
    /// makes them the lyrics of the song playing
    bool useLyrics(const Lyrics &lyrics);
    bool canAttachLyrics() const;
    bool hasLocalLyrics() const;
    const std::optional<Lyrics> &shownLyrics() const { return m_lyrics; }
    /// lyrics to try out in place of those shown, until they are kept, let go
    /// of, or another song comes
    Q_PROPERTY(bool previewingLyrics READ isPreviewingLyrics NOTIFY lyricsChanged FINAL)
    bool isPreviewingLyrics() const { return m_lyricsBehindPreview.has_value(); }
    void previewLyrics(Lyrics lyrics);
    void endLyricsPreview();
    /// the lyrics kept on this computer for a song: what the file holds,
    /// nothing if there is none. writing none lets go of it
    std::optional<QByteArray> keptLyrics(const Song &song) const;
    bool keepLyrics(const Song &song, const std::optional<QByteArray> &ttml);
    quint64 youtubeSessionGeneration() const { return m_youtubeSessionGeneration; }
    /// where a YouTube Music song's own lyrics are kept, as a stand-in music
    /// path whose sidecars (.lrc, .ttml, .swiftify.ttml) Lyrics reads
    static QString youtubeLyricsBase(const Song &song);
    /// the path lyrics of the song's own are kept beside
    static QString ownLyricsBase(const Song &song);
    Q_INVOKABLE void startSleepTimer(int seconds, const QString &fade);
    /// stops when the song playing ends, cueing the next one paused
    Q_INVOKABLE void startSleepTimerAtSongEnd(const QString &fade);
    /// stops when `songs` songs have ended, this one first, as Namida's
    /// "after N tracks": a song skipped part-way does not count
    Q_INVOKABLE void startSleepTimerAfterSongs(int songs, const QString &fade);
    Q_INVOKABLE void cancelSleepTimer();

    /// A-B repeat in one key, as Audacious and fooyin have it: the first press
    /// marks where the section starts, the second where it ends (a mark too
    /// close to the first, or before it, starts the section over), the third
    /// clears it. the marks belong to the song playing and go with it
    Q_INVOKABLE void markLoopPoint();
    Q_INVOKABLE void clearLoop();

    /// the system took the audio device away. stop, and rebuild the output
    /// only when someone presses play again.
    void invalidateAudioOutput();
    /// the machine is about to suspend
    void prepareForSleep();

    QString streamFormat() const { return m_streamFormat; }
    bool isReconnecting() const { return m_networkRetryTimer.isActive(); }

signals:
    void streamFormatChanged();
    void playingCollectionChanged();
    void currentSongChanged();
    void currentArtworkChanged();
    void youtubeHistoryRecorded(const swiftify::Song &song);
    void playingChanged();
    void pauseRequested();
    void loadingChanged();
    void positionChanged();
    void livePositionChanged();
    void seeked();
    void durationChanged();
    void volumeChanged();
    void shuffleChanged();
    void repeatModeChanged();
    void queueChanged();
    void lyricsChanged();
    void activeLyricIndexChanged();
    void sungLyricsChanged();
    void activeLyricWordChanged();
    void lyricsDelayChanged();
    void panelsChanged();
    void sleepTimerChanged();
    void loopChanged();
    /// a long song started where it was left rather than from its beginning
    void longSongResumed(int positionMs);
    void analysisActiveChanged();
    /// a song started from search results, for the search history
    void playedFromSearch(const swiftify::Song &song);
    /// state the system media session reflects changed
    void mediaStateChanged();

private:
    qsizetype upcomingQueueIndex(const Song &song) const;
    void beginPlayback(const Song &song, const QList<Song> &queue, bool fromSearch, quint32 initialPositionMs = 0);
    void setPlayingCollection(const SongListModel *model);
    /// `songs` in the order the shuffle mode in the settings draws
    QList<Song> shuffledSongs(const QList<Song> &songs) const;
    void startPlayback(const Song &song, bool recordHistory = true, bool fromSearch = false,
                       quint32 crossfadeDurationMs = 0, quint32 initialPositionMs = 0);
    QCoro::Task<> runStartPlayback(Song song, CancelToken token, bool fromSearch, bool steppingBack,
                                   quint32 crossfadeDurationMs, quint32 initialPositionMs);
    QCoro::Task<> runResume(CancelToken token);
    QCoro::Task<> runSeek(quint32 positionMs, CancelToken token);
    QCoro::Task<> restartAudioOutput(CancelToken token);
    QCoro::Task<> runLoadLyrics(Song song, CancelToken token);
    struct YoutubeLyrics {
        std::optional<Lyrics> lyrics;
        int durationMs = 0;
        bool fromExternal = false;
        /// as they came
        QByteArray reply;
        /// everyone who was asked answered
        bool settled = true;
    };
    /// `early` is given YouTube Music's own while better ones are looked for
    QCoro::Task<YoutubeLyrics> fetchYoutubeLyrics(Song song, int durationMs, QStringList providers,
                                                  CancelToken token, bool useCurrentDuration,
                                                  std::function<void(const YoutubeLyrics &)> early = {});
    void showLyrics(YoutubeLyrics found, int durationMs);
    QCoro::Task<> runPrefetchYoutubeLyrics(Song song, QString key, QStringList providers, CancelToken token);
    void rememberYoutubeLyrics(const QString &key, const Song &song, const YoutubeLyrics &found);
    /// the lyrics kept under a key, from memory or the disk
    std::optional<YoutubeLyrics> rememberedLyrics(const QString &key, int durationMs);
    QString lyricsKey(const Song &song, const QStringList &providers, int durationMs) const;
    /// saves lyrics as the song's own, over any file it had
    bool saveLyricsFile(const Song &song, const QByteArray &data, bool ttml);
    void cancelLyricsPrefetch();
    void prefetchNextLyrics();
    void cancelPlaybackRequest();
    void silenceWithdrawnPlayback();
    void handleEndOfTrack();
    void pollPlayback();
    void syncPositionAndDuration(const PlaybackClock &clock);
    void stopIfAudioOutputStalled();
    bool isPlaybackAtEnd() const;
    void loadLyrics(const Song &song);
    void clearLyrics(bool loading = false);
    void updateActiveLyricLine();
    void sleepTimerTick();
    void followSongEnd();
    /// how long the `count` songs after this one run, in play order
    qint64 songsAheadMs(int count) const;
    void updateSleepAhead();
    void endSleepTimer(bool pausePlayback);
    void updatePlaybackWorkers();
    void rebuildShuffledQueue(const std::optional<Song> &startingWith);
    /// the first playable song from row `index` of the queue in play order,
    /// one way or the other, -1 starting from the top
    std::optional<Song> playableFrom(int index, int direction, bool allowWrap) const;
    std::optional<Song> nextQueueSong(bool allowWrap) const;
    /// plays the preceding song, false when there is none
    bool stepBack();
    /// `song` would not load because the service will not play it here. it is
    /// marked so, and the queue goes on the way it was going, or forwards
    /// when nothing is left that way. false when nothing playable is left, or
    /// so many in a row would not load that the rest seems no better
    bool skipUnavailable(const Song &song, bool steppingBack, quint32 crossfadeDurationMs);
    void queueDidChange();
    void preloadNextTrack();
    void syncMediaSession();
    void reset();
    QString playbackStateKey() const;
    void restorePlaybackState();
    void restoreLyricsDelay();
    void savePlaybackState();
    void schedulePlaybackSave();
    /// where a long song was left (MusicBeatSP's LongTrackResumeStore): 15
    /// minutes or more, kept under a hash of its uri, forgotten near its end
    void rememberLongSongPosition(const Song &song, quint32 positionMs, quint32 durationMs);
    quint32 longSongResumePosition(const Song &song) const;
    void forgetLongSongPosition(const Song &song);
    /// the whole queue is one album, playing in order: "auto" replaygain
    /// takes the album's value then, as Auxio's "prefer album if one is playing"
    bool playingWholeAlbum(const Song &song) const;
    /// tells the core which replaygain value `song` plays at, before it loads
    void applyReplayGain(const Song &song);
    bool isCurrent(const Song &song) const { return m_currentSong && m_currentSong->isSameInstance(song); }
    static QString managedLocalLyricsBase(const Song &song);
    void setCurrentSong(const std::optional<Song> &song, quint32 crossfadeMs = 0);
    /// whether the end of `from` fades into `to` when crossfade is on
    bool crossfades(const Song &from, const Song &to) const;
    void setPlaying(bool playing);
    void setLoading(bool loading);
    void setLivePosition(quint32 positionMs);
    void setDuration(quint32 durationMs);
    void setStatus(const QString &status);
    void reportError(const QString &context, const QString &message);
    /// shows a song something else started on the core (picked in spotify
    /// on a phone), which then goes on by its own queue
    void adoptRemoteSong(const Song &song);
    /// play or pause pressed elsewhere
    void followRemotePlaying(bool playing);
    /// volume changed elsewhere (e.g. on a phone via Spotify Connect)
    void followRemoteVolume(float volume);

    PlaybackCore *m_core;
    SpotifySession *m_session;
    Settings *m_settings;
    ErrorCenter *m_errors;
    const bool m_youtubeMusic;
    QString m_youtubePreload;

    QList<Song> m_queue;
    QList<Song> m_shuffledQueue;
    QList<Song> m_history;
    quint64 m_queueRevision = 0;
    bool m_resumeQueueAtTail = false;
    std::optional<Song> m_currentSong;
    SongListModel *m_upNext;
    SongListModel *m_previouslyPlayed;

    /// whatever is asking the core to make sound right now: a song loading, a
    /// resume, an output rebuild. empty once it finished or was withdrawn.
    TaskSlot m_playbackRequest;
    TaskSlot m_seekRequest;
    bool m_playbackNeedsLoad = false;
    bool m_restoredPlayback = false;
    quint32 m_resumePositionMs = 0;
    /// what plays was started elsewhere: skips go to the core, and what
    /// follows is up to whoever started it, until a song is played here
    bool m_remote = false;
    /// the next song started is a step back, so one that will not load is
    /// passed over backwards too
    bool m_steppingBack = false;
    bool m_audioOutputNeedsRestart = false;
    bool m_playing = false;
    bool m_loading = false;
    quint32 m_livePositionMs = 0;
    quint32 m_publishedPositionMs = 0;
    quint32 m_durationMs = 0;
    quint32 m_lastSyncedMediaPosition = std::numeric_limits<quint32>::max();
    quint64 m_clockRevision = 0;
    bool m_localClock = false;
    quint64 m_crossfadeSerial = 0;
    bool m_crossfadeStarted = false;
    /// where the song playing is last heard, once known: that of one start
    qint64 m_lastSoundMs = 0;
    quint64 m_lastSoundSerial = 0;
    /// the file whose opening the core was last told to hear
    QString m_preparedFile;
    QString m_playingCollection;
    QString m_playingCollectionName;
    int m_crossfadeOverride = -1;
    std::function<shuffle::PlayCounts()> m_playCounts;
    quint32 m_crossfadeMs = 0;
    QDeadlineTimer m_crossfadeDeadline;
    void setStreamFormat(const QString &format);
    void updateStreamFormat(const Song &song);
    /// a YouTube Music track whose connection dropped is loaded again from where
    /// it stopped, after 2, 4, 8 and 16 seconds, unless the person pauses
    bool scheduleNetworkRetry(const QString &reason);
    QString m_streamFormat;
    QTimer m_networkRetryTimer;
    int m_networkRetries = 0;
    quint32 m_networkRetryPositionMs = 0;
    QTimer m_pollTimer;
    QTimer m_checkpointTimer;
    QTimer m_saveTimer;

    double m_volume = 0.75;
    double m_volumeBeforeMute = 0.75;
    bool m_shuffle = false;
    RepeatMode m_repeatMode = RepeatMode::Off;

    LyricsModel *m_lyricsModel;
    std::optional<Lyrics> m_lyrics;
    std::optional<Lyrics> m_lyricsBehindPreview;
    TaskSlot m_lyricsRequest;
    TaskSlot m_lyricsPrefetchRequest;
    QString m_lyricsPrefetchKey;
    bool m_loadingLyrics = false;
    QString m_lyricsMessage;
    int m_activeLyricIndex = -1;
    std::pair<int, int> m_sungLyrics {-1, -1};
    int m_activeLyricWord = -1;
    int m_lyricsDelayMs = 0;
    QString m_sidePanel = QStringLiteral("lyrics");
    bool m_lyricsFromExternal = false;
    bool m_lyricsAwaitingDuration = false;

    QTimer m_sleepTimer;
    QDateTime m_sleepTimerDeadline;
    double m_sleepTimerDurationSeconds = 0;
    double m_volumeBeforeSleepTimer = -1;
    SleepFade m_sleepFade = SleepFade::None;
    // until the song ends: the deadline follows the position at the rate the
    // song is heard, so tempo, pauses and seeks move it
    bool m_sleepAtSongEnd = false;
    int m_sleepSongsLeft = 0;
    /// what the songs after this one that the timer waits for add to it
    qint64 m_sleepAheadMs = 0;
    QElapsedTimer m_sleepRateClock;
    quint32 m_sleepRatePositionMs = 0;
    double m_sleepRate = 1;
    int m_loopStartMs = -1;
    int m_loopEndMs = -1;

    QCache<QString, YoutubeLyrics> m_lyricsCache;
    LyricsStore m_lyricsStore;
    /// songs passed over since the last that played
    int m_skippedInARow = 0;
    void invalidateLyricsCache(const QString &uri);
    void updateYoutubeHistoryTimer();
    void triggerYoutubeHistoryReport();
    QCoro::Task<> runRecordYoutubeHistory(Song song, quint64 playSerial);

    bool m_youtubeSignedIn = false;
    quint64 m_youtubeSessionGeneration = 0;
    quint64 m_playInstanceSerial = 0;
    bool m_youtubeHistoryRecorded = false;
    bool m_youtubeHistoryInFlight = false;
    qint64 m_youtubeHeardMs = 0;
    int m_youtubeHistoryDelayMs = 3000;
    QElapsedTimer m_ytHeardElapsed;
    QTimer m_ytHistoryTimer;
    QUrl m_currentArtworkUrl;

    bool m_visualizersEnabled = true;
    bool m_presentationActive = true;
    bool m_analysisActive = false;
    bool m_loadingPulseWasVisible = true;
};

} // namespace swiftify
