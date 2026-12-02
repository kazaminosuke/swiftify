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

#include "ViewRig.h"

#include "app/Fonts.h"
#include "library/SongListModel.h"

#include <QCommandLineParser>
#include <QElapsedTimer>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickStyle>
#include <QRandomGenerator>
#include <QTextStream>

#include <algorithm>
#include <cmath>
#include <ctime>
#include <mutex>
#include <optional>
#if defined(__GLIBC__)
#include <malloc.h>
#endif
#include <unistd.h>

using namespace swiftify;
using namespace swiftify::testing;
using namespace Qt::StringLiterals;

namespace {

constexpr int kPageSize = 100;
constexpr int kScrollPixels = 288;
constexpr int kStepMs = 16;

double elapsedMs(const QElapsedTimer &timer)
{
    return double(timer.nsecsElapsed()) / 1e6;
}

double cpuMs()
{
    return double(std::clock()) * 1000.0 / CLOCKS_PER_SEC;
}

void report(const QJsonObject &fields)
{
    QTextStream(stdout) << QJsonDocument(fields).toJson(QJsonDocument::Compact) << Qt::endl;
}

QJsonObject distribution(QList<double> values)
{
    std::sort(values.begin(), values.end());
    QJsonObject summary {{u"samples"_s, values.size()}};
    if (!values.isEmpty()) {
        for (const auto &[key, quantile] : {std::pair {u"p50"_s, .50}, {u"p95"_s, .95}, {u"p99"_s, .99}}) {
            summary.insert(key, values.at(qsizetype(std::ceil(quantile * double(values.size()))) - 1));
        }
        summary.insert(u"max"_s, values.last());
    }
    return summary;
}

void readFields(const QString &path, QJsonObject &output, std::initializer_list<std::pair<QByteArrayView, QString>> fields)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly)) return;
    for (QByteArray line = file.readLine(); !line.isEmpty(); line = file.readLine()) {
        const auto columns = line.simplified().split(' ');
        if (columns.size() < 2) continue;
        for (const auto &[label, key] : fields) {
            if (columns.first() == label) output.insert(key, columns.at(1).toLongLong());
        }
    }
}

QJsonObject memory(const QString &stage, int cycle)
{
    QJsonObject output {{u"stage"_s, stage}, {u"cycle"_s, cycle}};
    readFields(u"/proc/self/smaps_rollup"_s, output,
               {{ "Rss:", u"rss_kib"_s }, { "Pss:", u"pss_kib"_s }, { "AnonHugePages:", u"anon_huge_kib"_s }});
    readFields(u"/proc/self/status"_s, output, {{ "VmHWM:", u"peak_rss_kib"_s }});
    QFile maps(u"/proc/self/smaps"_s);
    if (maps.open(QIODevice::ReadOnly)) {
        bool heap = false;
        qint64 kib = 0;
        for (QByteArray line = maps.readLine(); !line.isEmpty(); line = maps.readLine()) {
            if (line.contains(" rw-p ") || line.contains(" ---p ") || line.contains(" r--p ")) {
                heap = line.trimmed().endsWith("[heap]");
            } else if (heap && line.startsWith("Rss:")) {
                kib += line.simplified().split(' ').value(1).toLongLong();
                heap = false;
            }
        }
        output.insert(u"main_heap_rss_kib"_s, kib);
    }
#if defined(__GLIBC__)
    const auto heap = mallinfo2();
    output.insert(u"allocator_used_kib"_s, qint64(heap.uordblks / 1024));
    output.insert(u"allocator_mapped_kib"_s, qint64(heap.hblkhd / 1024));
    output.insert(u"allocator_free_kib"_s, qint64(heap.fordblks / 1024));
#endif
    return output;
}

class FrameSamples {
public:
    enum class Phase { Idle, Loading, Loaded };
    explicit FrameSamples(QQuickWindow &window)
    {
        QObject::connect(&window, &QQuickWindow::beforeSynchronizing, &window, [this] {
            m_renderStarted.start();
        }, Qt::DirectConnection);
        QObject::connect(&window, &QQuickWindow::frameSwapped, &window, [this] {
            std::scoped_lock lock(m_mutex);
            if (m_phase != Phase::Idle) {
                auto &samples = m_phase == Phase::Loading ? m_loading : m_loaded;
                if (m_lastFrame.isValid()) samples.interval.append(elapsedMs(m_lastFrame));
                if (m_renderStarted.isValid()) samples.syncToSwap.append(elapsedMs(m_renderStarted));
                m_lastFrame.start();
            }
            m_renderStarted.invalidate();
        }, Qt::DirectConnection);
    }

    void setPhase(Phase phase)
    {
        std::scoped_lock lock(m_mutex);
        if (m_phase == phase) return;
        m_phase = phase;
        m_lastFrame.invalidate();
    }

    QJsonObject take()
    {
        std::scoped_lock lock(m_mutex);
        return {{u"loading_frame_interval_ms"_s, distribution(std::exchange(m_loading.interval, {}))},
                {u"loading_sync_to_swap_ms"_s, distribution(std::exchange(m_loading.syncToSwap, {}))},
                {u"loaded_frame_interval_ms"_s, distribution(std::exchange(m_loaded.interval, {}))},
                {u"loaded_sync_to_swap_ms"_s, distribution(std::exchange(m_loaded.syncToSwap, {}))}};
    }

private:
    struct Samples {
        QList<double> interval;
        QList<double> syncToSwap;
    };
    std::mutex m_mutex;
    Phase m_phase = Phase::Idle;
    QElapsedTimer m_renderStarted;
    QElapsedTimer m_lastFrame;
    Samples m_loading;
    Samples m_loaded;
};

struct Fixture {
    Playlist playlist;
    QList<QString> pages;
};

bool createCovers(const QTemporaryDir &directory, QList<QByteArray> &paths)
{
    QRandomGenerator random(117);
    for (const QSize size : {QSize(700, 700), QSize(1000, 562), QSize(562, 1000)}) {
        QImage image(size, QImage::Format_RGB32);
        for (int y = 0; y < image.height(); ++y) {
            auto *row = reinterpret_cast<QRgb *>(image.scanLine(y));
            for (int x = 0; x < image.width(); ++x) {
                const int detail = random.bounded(96);
                row[x] = qRgb((x / 4 + detail) % 256, (y / 4 + detail) % 256, (x / 8 + y / 8 + detail) % 256);
            }
        }
        const QString path = directory.filePath(u"cover-%1.jpg"_s.arg(paths.size()));
        if (!image.save(path, "JPEG", 88)) return false;
        paths.append(QFile::encodeName(path));
    }
    return true;
}

std::optional<Fixture> makeFixture(const QTemporaryDir &directory, const QList<QByteArray> &covers, int cycle, int count)
{
    Fixture fixture;
    fixture.playlist.id = u"PLfixture-%1"_s.arg(cycle);
    fixture.playlist.uri = u"youtube:playlist:"_s + fixture.playlist.id;
    fixture.playlist.name = u"Playlist fixture %1"_s.arg(cycle);
    fixture.playlist.songCount = count;
    for (int start = 0; start < count; start += kPageSize) {
        const int end = std::min(start + kPageSize, count);
        QJsonArray items;
        for (int i = start; i < end; ++i) {
            const QString id = u"%1-%2"_s.arg(cycle).arg(i);
            QJsonObject song {{u"name"_s, u"Track %1 with a long title for layout"_s.arg(i)},
                              {u"uri"_s, u"youtube:track:"_s + id},
                              {u"artists"_s, u"Synthetic artist %1"_s.arg(i % 19)},
                              {u"albumName"_s, u"Synthetic album %1"_s.arg(i / 10)},
                              {u"playlistItemId"_s, id}, {u"durationMs"_s, 180'000 + i}};
            if (!covers.isEmpty()) {
                const QString path = directory.filePath(u"track-%1.jpg"_s.arg(id));
                // Distinct local URLs exercise the real decoder and caches. Hard links keep
                // setup small and pass ArtworkCache's regular-file check.
                if (::link(covers.at(i % covers.size()).constData(), QFile::encodeName(path).constData()) != 0) {
                    return std::nullopt;
                }
                song.insert(u"artworkURL"_s, QUrl::fromLocalFile(path).toString());
            }
            items.append(song);
        }
        QJsonObject page {{u"completePlaylistOrder"_s, true}, {u"songCount"_s, count}, {u"items"_s, items}};
        if (end < count) page.insert(u"continuation"_s, QString::number(end));
        fixture.pages.append(QString::fromUtf8(QJsonDocument(page).toJson(QJsonDocument::Compact)));
    }
    return fixture;
}

QQuickItem *songList(QQuickItem *root)
{
    if (!root) return nullptr;
    if (root->inherits("QQuickListView") && root->property("songs").isValid()) return root;
    for (auto *child : root->childItems()) {
        if (auto *found = songList(child)) return found;
    }
    return nullptr;
}

bool artworkReady(QQuickItem *item)
{
    if (item->property("ready").toBool() && item->property("source").toUrl().isLocalFile()) return true;
    for (auto *child : item->childItems()) {
        if (artworkReady(child)) return true;
    }
    return false;
}

void countVisualItems(const QQuickItem &item, int &rows, int &artwork)
{
    const auto *type = item.metaObject();
    if (type->indexOfProperty("showsNumber") >= 0 && type->indexOfProperty("song") >= 0) ++rows;
    if (type->indexOfProperty("ready") >= 0 && type->indexOfProperty("maximumPixelSize") >= 0) ++artwork;
    for (const auto *child : item.childItems()) countVisualItems(*child, rows, artwork);
}

void reportState(ViewRig &rig, const QQuickItem &host, const QString &stage, int cycle)
{
    int rows = 0;
    int artwork = 0;
    countVisualItems(host, rows, artwork);
    auto output = memory(stage, cycle);
    output.insert(u"playlist_model_rows"_s, rig.library.playlistSongs()->count());
    output.insert(u"scene_song_rows"_s, rows);
    output.insert(u"scene_artwork_items"_s, artwork);
    report(output);
}

bool lastRowVisible(QQuickItem &list, int count)
{
    QQuickItem *row = nullptr;
    QMetaObject::invokeMethod(&list, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, row), Q_ARG(int, count - 1));
    if (!row) return false;
    const qreal y = row->mapToItem(&list, QPointF {}).y();
    return y + row->height() > 0 && y < list.height();
}

std::optional<QJsonObject> browse(ViewRig &rig, QQuickItem &host, const Fixture &fixture,
                                  FrameSamples &frames, int delayMs, bool fromBack)
{
    QObject observer;
    int inserted = 0;
    int resets = 0;
    QElapsedTimer mutation;
    QList<double> mutationTimes;
    auto *model = rig.library.playlistSongs();
    const auto beginMutation = [&] { mutation.start(); };
    const auto endMutation = [&] { mutationTimes.append(elapsedMs(mutation)); };
    QObject::connect(model, &QAbstractItemModel::rowsAboutToBeInserted, &observer, beginMutation);
    QObject::connect(model, &QAbstractItemModel::rowsAboutToBeRemoved, &observer, beginMutation);
    QObject::connect(model, &QAbstractItemModel::modelAboutToBeReset, &observer, beginMutation);
    QObject::connect(model, &QAbstractItemModel::rowsInserted, &observer, [&](const QModelIndex &, int first, int last) {
        endMutation();
        inserted += last - first + 1;
    });
    QObject::connect(model, &QAbstractItemModel::rowsRemoved, &observer, endMutation);
    QObject::connect(model, &QAbstractItemModel::modelReset, &observer, [&] {
        endMutation();
        ++resets;
    });

    QElapsedTimer clock;
    clock.start();
    const double cpuStart = cpuMs();
    if (fromBack) rig.library.goBack();
    else rig.library.selectPlaylist(fixture.playlist);
    if (rig.library.page() != LibraryStore::Page::Playlist) return std::nullopt;

    int page = 0;
    int scrollWhileLoading = 0;
    qint64 readyAt = 0;
    double firstRowsMs = model->count() > 0 ? elapsedMs(clock) : -1.0;
    double allRowsMs = -1.0;
    std::optional<qreal> startingY;
    bool coverSeen = false;
    QList<double> modelTimes;
    std::shared_ptr<PendingCall> pending;
    if (fromBack) ViewRig::settle();
    while (clock.elapsed() < 30'000) {
        if (!pending) {
            pending = rig.core.take(u"youtubeRequest"_s);
            if (pending) readyAt = clock.elapsed() + delayMs;
        }
        if (pending && clock.elapsed() >= readyAt) {
            const QJsonObject request = QJsonDocument::fromJson(pending->argument.toUtf8()).object();
            const QString cursor = page == 0 ? QString {} : QString::number(page * kPageSize);
            if (page >= fixture.pages.size() || request.value(u"operation"_s).toString() != u"playlist"_s
                || request.value(u"id"_s).toString() != fixture.playlist.id
                || request.value(u"continuation"_s).toString() != cursor) {
                qCritical() << "Unexpected mock playlist request:" << request;
                return std::nullopt;
            }
            QElapsedTimer update;
            update.start();
            pending->succeed(fixture.pages.at(page++));
            // QCoroSignal resumes in a queued connection. Dispatch its completion before
            // advancing the scroll or checking whether the final page has been published.
            QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
            modelTimes.append(elapsedMs(update));
            pending.reset();
        }
        if (firstRowsMs < 0 && model->count() > 0) firstRowsMs = elapsedMs(clock);
        const bool allRows = page == fixture.pages.size() && !rig.library.isLoadingSongs() && !rig.library.playlistPagesLoading();
        if (allRows && allRowsMs < 0) {
            if (model->count() != fixture.playlist.songCount || rig.library.displayedPlaylistSongs()->count() != model->count()) {
                qCritical() << "Playlist did not publish all rows:" << model->count();
                return std::nullopt;
            }
            allRowsMs = elapsedMs(clock);
        }
        auto *view = songList(host.property("currentPage").value<QQuickItem *>());
        if (view && view->property("count").toInt() > 0) {
            if (!startingY) {
                startingY = view->property("contentY").toReal();
                // Record the return position, then repeat the same top-to-bottom input.
                if (fromBack && !QMetaObject::invokeMethod(view, "positionViewAtBeginning")) return std::nullopt;
            }
            if (!coverSeen) coverSeen = artworkReady(view);
            if (allRows && lastRowVisible(*view, model->count())) {
                frames.setPhase(FrameSamples::Phase::Idle);
                auto result = frames.take();
                result.insert(u"first_rows_ms"_s, firstRowsMs);
                result.insert(u"all_rows_ms"_s, allRowsMs);
                result.insert(u"scroll_finished_ms"_s, elapsedMs(clock));
                result.insert(u"process_cpu_ms"_s, cpuMs() - cpuStart);
                result.insert(u"mock_pages"_s, page);
                result.insert(u"model_rows_inserted"_s, inserted);
                result.insert(u"model_resets"_s, resets);
                result.insert(u"reply_dispatch_ms"_s, distribution(modelTimes));
                result.insert(u"model_mutation_ms"_s, distribution(mutationTimes));
                result.insert(u"scroll_steps_while_loading"_s, scrollWhileLoading);
                result.insert(u"starting_content_y"_s, *startingY);
                result.insert(u"ending_content_y"_s, view->property("contentY").toReal());
                result.insert(u"fixture_artwork_seen"_s, coverSeen);
                return result;
            }
            const qreal currentY = view->property("contentY").toReal();
            const qreal endY = view->property("originY").toReal() + view->property("contentHeight").toReal()
                + view->property("bottomMargin").toReal() - view->height();
            if (currentY < endY - 0.1) {
                frames.setPhase(allRows ? FrameSamples::Phase::Loaded : FrameSamples::Phase::Loading);
                view->setProperty("contentY", std::min(currentY + kScrollPixels, endY));
                if (!allRows) ++scrollWhileLoading;
            }
        }
        QTest::qWait(kStepMs);
    }
    qCritical() << "Timed out browsing fixture:" << fixture.playlist.id << "pages" << page << "rows" << model->count();
    return std::nullopt;
}

} // namespace

int main(int argc, char **argv)
{
    QTemporaryDir profile;
    if (!profile.isValid()) return 1;
    qputenv("XDG_CACHE_HOME", QFile::encodeName(profile.filePath(u"cache"_s)));
    qputenv("XDG_CONFIG_HOME", QFile::encodeName(profile.filePath(u"config"_s)));
    qputenv("XDG_DATA_HOME", QFile::encodeName(profile.filePath(u"data"_s)));
    // Match the desktop launcher while also allowing a user's own graphics settings.
    for (const auto &[key, value] : {std::pair {"QSG_TRANSIENT_IMAGES", "1"}, {"QSG_ATLAS_WIDTH", "64"},
                                     {"QSG_ATLAS_HEIGHT", "64"}, {"QSG_ATLAS_SIZE_LIMIT", "1"},
                                     {"QT_MAX_CACHED_GLYPH_SIZE", "512"}}) {
        if (!qEnvironmentVariableIsSet(key)) qputenv(key, value);
    }
    QElapsedTimer startup;
    startup.start();
    QGuiApplication app(argc, argv);
    QCommandLineParser args;
    args.setApplicationDescription(u"Scroll generated YouTube Music playlists through the real Qt views and model."_s);
    args.addHelpOption();
    args.addOptions({{u"tracks"_s, u"Number of tracks in each playlist."_s, u"n"_s, u"500"_s},
                     {u"cycles"_s, u"New playlists to open, revisit and leave."_s, u"n"_s, u"6"_s},
                     {u"delay-ms"_s, u"Simulated delivery delay for each catalog page."_s, u"ms"_s, u"120"_s},
                     {u"without-artwork"_s, u"Omit fixture artwork to measure rows and fallback sleeves."_s}});
    args.process(app);
    bool tracksOk = false;
    bool cyclesOk = false;
    bool delayOk = false;
    const int tracks = args.value(u"tracks"_s).toInt(&tracksOk);
    const int cycles = args.value(u"cycles"_s).toInt(&cyclesOk);
    const int delay = args.value(u"delay-ms"_s).toInt(&delayOk);
    if (!tracksOk || !cyclesOk || !delayOk || tracks < 100 || tracks > 2000 || cycles < 1 || cycles > 30
        || delay < 20 || delay > 500) {
        qCritical() << "Expected 100–2000 tracks, 1–30 cycles and 20–500 ms page delay.";
        return 1;
    }

    QQuickStyle::setStyle(u"Basic"_s);
    fonts::loadIconFont();
    fonts::loadInterfaceFont();
    // The frame recorder must outlive the window and its render thread.
    std::unique_ptr<FrameSamples> frames;
    ViewRig rig(false, true, ViewRig::RenderMode::Window);
    rig.library.showSearch();
    QQmlComponent component(&rig.engine);
    component.loadFromModule("Swiftify", "PageHost");
    std::unique_ptr<QObject> object(component.create());
    auto *host = qobject_cast<QQuickItem *>(object.get());
    if (!host) {
        qCritical().noquote() << component.errorString();
        return 1;
    }
    host->setParentItem(rig.window->contentItem());
    host->setSize(ViewRig::kSize);
    frames = std::make_unique<FrameSamples>(*rig.window);
    rig.window->show();
    QTest::qWait(400);
    if (!rig.window->isExposed()) {
        qCritical() << "The benchmark window could not be exposed.";
        return 1;
    }
    auto initial = memory(u"startup"_s, 0);
    initial.insert(u"startup_ms_including_400ms_settle"_s, elapsedMs(startup));
    initial.insert(u"tracks"_s, tracks);
    initial.insert(u"cycles"_s, cycles);
    initial.insert(u"delay_ms"_s, delay);
    initial.insert(u"qt"_s, QString::fromLatin1(qVersion()));
    initial.insert(u"platform"_s, QGuiApplication::platformName());
    initial.insert(u"graphics_api"_s, rig.window->rendererInterface()->graphicsApi());
    initial.insert(u"fixture_artwork"_s, !args.isSet(u"without-artwork"_s));
    report(initial);

    QList<QByteArray> covers;
    if (!args.isSet(u"without-artwork"_s) && !createCovers(profile, covers)) {
        qCritical() << "Could not write the synthetic JPEGs.";
        return 1;
    }
    for (int round = 1; round <= cycles; ++round) {
        const auto fixture = makeFixture(profile, covers, round, tracks);
        if (!fixture) {
            qCritical() << "Could not prepare the playlist fixture.";
            return 1;
        }
        for (bool fromBack : {false, true}) {
            auto result = browse(rig, *host, *fixture, *frames, delay, fromBack);
            if (!result) return 1;
            const int presented = result->value(u"loading_frame_interval_ms"_s).toObject().value(u"samples"_s).toInt()
                + result->value(u"loaded_frame_interval_ms"_s).toObject().value(u"samples"_s).toInt();
            if ((!covers.isEmpty() && !result->value(u"fixture_artwork_seen"_s).toBool()) || presented == 0) {
                qCritical() << "The benchmark did not see fixture artwork or presented frames." << *result;
                return 1;
            }
            result->insert(u"stage"_s, fromBack ? u"reload"_s : u"open"_s);
            result->insert(u"cycle"_s, round);
            report(*result);
            reportState(rig, *host, fromBack ? u"reload_active"_s : u"open_active"_s, round);
            if (!fromBack) {
                rig.library.showLocalFiles();
                QTest::qWait(400);
                reportState(rig, *host, u"behind_local_files"_s, round);
            }
        }
        rig.library.goBack();
        if (rig.library.page() != LibraryStore::Page::Search) {
            qCritical() << "Back did not return to the search page.";
            return 1;
        }
        QTest::qWait(500);
        reportState(rig, *host, u"after_leaving_early"_s, round);
        // The application's deferred scene and allocator cleanup runs after 1.5 s + 250 ms.
        QTest::qWait(1600);
        reportState(rig, *host, u"after_leaving"_s, round);
    }
    return 0;
}
