import SwiftUI
import UIKit

// The simulator target uses the production screens and a small in-memory session.
// No keychain, network, audio hardware or device bindings are linked.

public final class FixtureRows<Row> {
    struct NoHandle {}
    let rows: [Row]
    init(noHandle: NoHandle) { rows = [] }
    init(_ rows: [Row]) { self.rows = rows }
    func at(index: UInt32) -> Row? { rows.indices.contains(Int(index)) ? rows[Int(index)] : nil }
    func count() -> UInt32 { UInt32(rows.count) }
}
public typealias AlbumList = FixtureRows<ReleaseView>
public typealias TrackList = FixtureRows<TrackView>
public typealias PlaylistList = FixtureRows<PlaylistView>
public typealias DiscoveryList = FixtureRows<DiscoveryView>
final class ArtworkRequest {}
final class LogSnapshot {
    let events = [
        LogEvent(utc: "18:47:31.285", service: "Audio", title: "Playback started", value: "108 ms"),
        LogEvent(utc: "18:47:31.024", service: "Navidrome", title: "Stream opened", value: "24 ms"),
        LogEvent(utc: "18:46:56.485", service: "Library", title: "Albums", value: "60"),
        LogEvent(utc: "18:46:52.309", service: "Navidrome", title: "Connected", value: ""),
    ]
    func matching(filter: String) -> [UInt32] {
        events.indices.filter {
            filter.isEmpty || events[$0].title.localizedCaseInsensitiveContains(filter)
        }.map { UInt32($0) }
    }
    func at(index: UInt32) -> LogEvent? { events[Int(index)] }
    func text() -> String { "Temporary fixture events" }
}
final class AudioHost {
    static let rate: UInt32 = 48000
    init(session: MusicSession, handle: UInt64) {}
    func apply(_ state: AppSnapshot) {}
}

@MainActor
final class MusicSession: NSObject {
    private var view: AppSnapshot
    private let appearance: UIUserInterfaceStyle
    private var sourceTime: UInt32 = 55_100
    private var waiters = [CheckedContinuation<AppSnapshot, Never>]()
    private var tracks = [TrackView]()
    private var suggestions = [DiscoveryView]()
    private var playlistRead: Task<Void, Never>?

    init(dataDir: String, outputRate: UInt32) {
        view = .fixture()
        let config = ProcessInfo.processInfo.arguments
        appearance = config.contains("-Dark") ? .dark : .light
        super.init()
        // UIAppearance does not apply this property to SwiftUI's windows.
        // Set it on the actual host window, leaving simulator settings alone.
        NotificationCenter.default.addObserver(
            self, selector: #selector(applyAppearance), name: UIWindow.didBecomeVisibleNotification, object: nil)
        for scene in UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }) {
            for window in scene.windows { window.overrideUserInterfaceStyle = appearance }
        }
        view.connecting = config.contains("-Restoring")
        view.connected = !view.connecting && !config.contains("-Login")
        if view.connecting {
            Task { [weak self] in
                do { try await Task.sleep(for: .seconds(5)) } catch { return }
                guard let self else { return }
                self.view.connecting = false
                self.view.canRetryLogin = true
                self.view.error = "Couldn’t connect to Navidrome."
                self.update()
            }
        }
        view.lidarrConnected = !config.contains("-NoLidarr")
        view.account = AccountView(
            server: "https://music.example.com", username: config.contains("-Key") ? nil : "Sam", version: "0.58.0")
        view.coverBytes = 38 << 20
        view.canRetryLogin = config.contains("-Saved")
        if view.canRetryLogin { view.error = "Couldn’t connect to Navidrome." }
        let colors: [UIColor] = [
            .systemIndigo, .systemOrange, .systemTeal, .systemPink, .systemBlue, .systemGreen,
        ]
        var artists = [
            config.contains("-LongArtist") ? "Kites with the Northern Sound Orchestra and Friends" : "Kites",
            "Early Shift", "Llano", "Past Midnight", "Sound Ferry", "Slow Lights",
        ]
        let albums = ["Glass Hours", "See You There", "Spring Tape", "Northbound", "Wide Awake", "Other People"]
        var titles = [
            config.contains("-LongTitle") ? "Take the long way to the coast" : "Signal",
            "Pacific", "Late Train", "On the other side of the city, a long way home", "Nights",
            "Radio",
        ]
        if config.contains("-WrappedHeading") {
            titles[0] = "Take the long way to the coast and watch the city lights disappear"
        }
        if config.contains("-ShortCaption") {
            titles[0] = "I"
            artists[0] = "X"
        }
        let urls = colors.enumerated().map { i, color -> String? in
            guard i != 4 else { return nil }
            let path = URL.temporaryDirectory.appendingPathComponent("fixture\(i).png")
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            let size = CGSize(width: 420, height: 420)
            let img = UIGraphicsImageRenderer(size: size, format: format).image { ctx in
                let c = ctx.cgContext
                c.setFillColor(color.cgColor)
                c.fill(CGRect(origin: .zero, size: size))
                c.translateBy(x: 210, y: 210)
                c.rotate(by: CGFloat(i) * 0.73 + 0.25)
                for j in 0..<20 {
                    c.setFillColor(UIColor.black.withAlphaComponent(0.8).cgColor)
                    c.fillEllipse(in: CGRect(x: -182, y: -290 + j * 24, width: 324, height: 50 - j * 2))
                    c.setFillColor(UIColor.white.withAlphaComponent(0.86).cgColor)
                    c.fillEllipse(in: CGRect(x: -182, y: -290 + j * 24, width: 324 - j * 9, height: 46 - j * 2))
                }
            }
            try? img.pngData()?.write(to: path)
            return path.path
        }
        let releases: [ReleaseView] = (0..<24).map { i in
            let j = i % colors.count
            return ReleaseView(id: "a\(i)", title: albums[j], artist: artists[j], year: 2025, cover: urls[j])
        }
        view.albums = AlbumList(releases)
        view.artistSeeds = AlbumList(Array(releases.prefix(6)))
        for i in 0..<30 {
            let j = i % colors.count
            tracks.append(
                TrackView(
                    id: "t\(i)", title: i < 6 ? titles[i] : "Track \(i + 1)",
                    artist: artists[j], album: albums[j], duration: 184, number: UInt32(i + 1),
                    disc: 1, cover: urls[j]))
        }
        let playlists = [
            PlaylistView(
                id: "night", name: "Evening Rotation", owner: "Sam", songCount: 30, duration: 5520,
                readOnly: false, cover: urls[1]),
            PlaylistView(
                id: "readonly", name: "Field Tapes", owner: "Taylor", songCount: 8, duration: 1400,
                readOnly: true, cover: urls[3]),
            PlaylistView(
                id: "long", name: "Songs to play on the last train home", owner: "Sam", songCount: 2,
                duration: 264, readOnly: false, cover: urls[2]),
        ]
        view.playlists.items = PlaylistList(config.contains("-Empty") ? [] : playlists)
        let stages: [RequestStage?] = [nil, .downloading, .indexing, .ready, .attention, .importing]
        let status: [String?] = [
            nil, "Downloading", "Waiting for Navidrome", "Ready", "Needs attention", "Importing",
        ]
        for j in colors.indices {
            suggestions.append(
                DiscoveryView(
                    group: "r\(j)", title: albums[j], artist: artists[j], year: 2025,
                    albumId: j == 3 ? "a3" : nil,
                    cover: j == 3 ? urls[j] : nil, stage: stages[j], status: status[j], detail: nil, retry: j == 4))
        }
        if view.lidarrConnected {
            view.requests = DiscoveryList(Array(suggestions.dropFirst()))
        }
        if !config.contains("-Stopped") && view.connected {
            view.queue = TrackList(tracks)
            view.playing = true
            view.speed = config.contains("-LongTitle") ? 110 : 150
            if config.contains("-LastTrack") {
                select(tracks.count - 1)
            } else {
                select(config.contains("-LateTrack") ? 24 : 0)
            }
            if config.contains("-FavoriteUnavailable") { view.favorite = .unavailable }
        }
    }
    @objc private func applyAppearance(_ note: Notification) {
        (note.object as? UIWindow)?.overrideUserInterfaceStyle = appearance
    }

    private func select(_ i: Int) {
        guard tracks.indices.contains(i) else { return }
        view.current = UInt32(i)
        view.canSkipNext = i + 1 < tracks.count
        view.canSkipBack = i > 0
        view.buffering = false
        view.showBuffering = false
        view.nowPlaying = tracks[i]
        view.favorite = .ready(false)
        view.durationMs = 184_551
        view.trackRevision += 1
        view.currentAlbumId = "a\(i)"
        view.playlists.current = UInt32(i)
    }
    func takeOutput() -> UInt64? { 1 }
    func limits() -> RateLimits { RateLimits(minimum: 50, half: 75, normal: 100, double: 150, maximum: 200) }
    func version() -> String { "UI test" }
    func qualities() -> [QualityOption] {
        [
            QualityOption(quality: .original, kbps: nil), QualityOption(quality: .high, kbps: 320),
            QualityOption(quality: .medium, kbps: 192), QualityOption(quality: .low, kbps: 128),
        ]
    }
    func coverLimits() -> [UInt32] { [128, 256, 512, 1024] }
    func sleepMinutes() -> [UInt16] { [15, 30, 45, 60] }
    func positionMs() -> UInt32 { sourceTime }
    func logSnapshot() -> LogSnapshot { LogSnapshot() }
    func snapshot(after: UInt64?) -> AppSnapshot? { view }
    func nextSnapshot(after: UInt64) async -> AppSnapshot {
        if view.revision != after { return view }
        return await withCheckedContinuation { waiters.append($0) }
    }
    private func update() {
        view.revision += 1
        let pending = waiters
        waiters.removeAll()
        for waiter in pending { waiter.resume(returning: view) }
    }
    func prepareAdjustment() {}
    func requestAlbumArtwork(albums: AlbumList, index: UInt32) -> ArtworkRequest { ArtworkRequest() }
    func requestPlaylistArtwork(playlists: PlaylistList, index: UInt32) -> ArtworkRequest { ArtworkRequest() }
    func requestDiscoveryArtwork(items: DiscoveryList, index: UInt32) -> ArtworkRequest { ArtworkRequest() }
    func requestTrackArtwork(songs: TrackList, index: UInt32) -> ArtworkRequest { ArtworkRequest() }
    func login(server: String, username: String?, secret: String) {
        view.connected = true
        update()
    }
    func connectLidarr(server: String, key: String, root: String) {
        view.lidarrConnected = true
        update()
    }
    func send(action: Action) {
        switch action {
        case .toggle: view.playing.toggle()
        case .next:
            select(Int(view.current ?? 0) + 1)
            if ProcessInfo.processInfo.arguments.contains("-SlowStream") {
                // Replay the three snapshot states verified by the core test.
                view.buffering = true
                let revision = view.trackRevision
                Task { [weak self] in
                    do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
                    guard let self, self.view.trackRevision == revision else { return }
                    self.view.showBuffering = true
                    self.update()
                    do { try await Task.sleep(for: .seconds(3)) } catch { return }
                    guard self.view.trackRevision == revision else { return }
                    self.view.showBuffering = false
                    self.view.buffering = false
                    self.update()
                }
            }
        case .previousTrack: select(Int(view.current ?? 0) - 1)
        case .refreshFavorite(let revision) where revision == view.trackRevision:
            view.favorite = .ready(true)
        case .setFavorite(let revision, let favorite) where revision == view.trackRevision:
            guard case .ready = view.favorite else { break }
            view.favorite = .ready(favorite)
        case .speed(let rate): view.speed = rate
        case .seek(let ms, _):
            sourceTime = ms
            view.timelineRevision += 1
        case .shuffle: view.shuffled.toggle()
        case .repeat: view.repeatMode = .one
        case .signOut: view.connected = false
        case .dismissError: view.error = nil
        case .quality(let quality): view.quality = quality
        case .leveling(let mode): view.leveling = mode
        case .reportPlays(let on): view.reportPlays = on
        case .coverLimit(let mib): view.coverLimit = mib
        case .askReplace(let on): view.askReplace = on
        case .replaceQueue(_, let replace):
            view.replacing = nil
            if replace { select(28) }
        case .sleepAfter(let minutes):
            view.sleep = .at(ms: UInt64(Date.now.timeIntervalSince1970 * 1000) + UInt64(minutes) * 60_000)
        case .sleepAfterSong: view.sleep = .endOfSong
        case .sleepAfterAlbum: view.sleep = .endOfAlbum
        case .sleepOff: view.sleep = nil
        case .clearCovers: view.coverBytes = 0
        case .disconnectLidarr: view.lidarrConnected = false
        case .library(let q):
            view.query = q
            view.results = TrackList(q.isEmpty ? [] : tracks)
        case .album(let id):
            view.detail = view.albums.rows.first { $0.id == id }
            view.tracks = TrackList(tracks)
            view.albumDuration = 5520
        case .closeAlbum:
            view.detail = nil
            view.tracks = TrackList([])
        case .discover(let q, _):
            view.discoveryQuery = q
            view.suggestions = DiscoveryList(q.isEmpty ? [] : suggestions)
        case .refreshPlaylists:
            view.playlists.error = nil
            let config = ProcessInfo.processInfo.arguments
            if config.contains("-HoldPlaylists") || config.contains("-SlowPlaylists") {
                view.playlists.loading = true
                playlistRead?.cancel()
                // Opening a cached list cancels the pending read.
                if config.contains("-HoldPlaylists") { break }
                playlistRead = Task {
                    do { try await Task.sleep(for: .seconds(3)) } catch { return }
                    view.playlists.loading = false
                    update()
                }
            }
        case .openPlaylist(let id):
            playlistRead?.cancel()
            view.playlists.loading = false
            view.playlists.error = nil
            view.playlists.selected = view.playlists.items.rows.first { $0.id == id }
            view.playlists.tracks = TrackList(tracks)
        case .closePlaylist:
            view.playlists.selected = nil
            view.playlists.tracks = TrackList([])
            view.playlists.error = nil
        case .playTrack where view.askReplace && ProcessInfo.processInfo.arguments.contains("-EditedQueue"):
            view.replacing = view.revision + 1
        case .playQueue(_, let index), .playTrack(_, let index), .playPlaylist(_, let index):
            view.queue = TrackList(tracks)
            select(Int(index))
            view.playing = true
        case .createPlaylist(let name, _):
            let item = PlaylistView(
                id: "fixture", name: name, owner: nil, songCount: 0, duration: 0, readOnly: false, cover: nil)
            view.playlists.items = PlaylistList(view.playlists.items.rows + [item])
            view.playlists.saved += 1
        case .addToPlaylist(let id, _):
            var items = view.playlists.items.rows
            guard !view.playlists.loading, let target = items.firstIndex(where: { $0.id == id }),
                  !items[target].readOnly else { break }
            items[target].songCount += 1
            view.playlists.items = PlaylistList(items)
            view.playlists.saved += 1
        case .removeFromPlaylist where ProcessInfo.processInfo.arguments.contains("-RemovalFails"):
            view.playlists.error = "Couldn’t confirm the change. Refresh the playlist."
        default: break
        }
        update()
    }
}
