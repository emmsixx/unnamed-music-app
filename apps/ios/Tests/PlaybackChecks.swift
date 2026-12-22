import Foundation

// NoHandle lists stay on the Swift side. The integration checks below
// use an isolated session and real lists created by the Rust worker.
@main
struct PlaybackChecks {
    static func main() async throws {
        uniffiEnsureMusicFfiInitialized()
        checkGestures()
        checkLayout()
        checkLibraryPosition()
        checkTimeline()
        checkDeviceStops()
        checkPausedOutput()
        try await checkOutputControl()
        try await checkSession()
        print("Swift playback, gesture and binding checks passed.")
    }

    static func checkLibraryPosition() {
        var position = LibraryPosition()
        precondition(position.target(count: 60) == nil)
        position.moved(to: 58)
        position.moved(to: nil)
        precondition(position.target(count: 120) == 58)
        position.moved(to: 84)
        precondition(position.target(count: 120) == 84)
        position.resized(count: 84)
        precondition(position.target(count: 120) == nil)
        position.moved(to: 10)
        position.moved(to: 0)
        precondition(position.target(count: 60) == nil)
    }

    static func checkLayout() {
        for width in [320, 375, 390, 430, 520, 568, 844] {
            for height in [244, 360, 480, 740, 910] {
                let size = CGSize(width: width, height: height)
                for large in [true, false] {
                    let layout = PlayerLayout(size: size, accessibility: large)
                    precondition(layout.cover <= min(300, size.width - 40))
                    precondition(layout.cover >= 160)
                    if layout.sideBySide {
                        precondition(!large && size.width > size.height)
                        precondition(size.width - 40 - layout.cover - 28 >= 4 * 44 + 60)
                    }
                }
            }
        }
    }

    static func checkGestures() {
        for direction: CGFloat in [-1, 1] {
            func drag(_ x: CGFloat, _ y: CGFloat = 0) -> CGSize {
                CGSize(width: x * direction, height: y)
            }
            for (x, y, finish) in [(44, 0, 44), (138, 50, 280), (24, 4, 100)] {
                let result = PlayerGesture.changeTrack(
                    drag(CGFloat(x), CGFloat(y)), projected: CGFloat(finish) * direction)
                switch result {
                case .next?: precondition(direction < 0)
                case .previousTrack?: precondition(direction > 0)
                default: preconditionFailure("Expected one direct track change")
                }
            }
            for (x, y, finish) in [(0, 0, 0), (43, 0, 99), (23, 0, 300), (42, 2, -300),
                                  (60, 40, 300), (70, 110, 500), (10, 70, 0)] {
                precondition(PlayerGesture.changeTrack(
                    drag(CGFloat(x), CGFloat(y)), projected: CGFloat(finish) * direction) == nil)
            }
            precondition(PlayerGesture.offset(drag(500)) == direction * 32)
            precondition(PlayerGesture.offset(drag(32)) == direction * 16)
            precondition(PlayerGesture.offset(drag(30, 20)) == 0)
        }
        precondition(PlayerGesture.fraction(at: 0, start: 10, end: 110) == 0)
        precondition(PlayerGesture.fraction(at: 120, start: 10, end: 110) == 1)
        precondition(PlayerGesture.fraction(at: 35, start: 10, end: 110) == 0.25)
        precondition(PlayerGesture.fraction(at: 35, start: 110, end: 10) == 0.75)
        precondition(PlayerGesture.fraction(at: 35, start: 10, end: 10) == nil)
        precondition(PlayerGesture.fraction(at: .nan, start: 10, end: 110) == nil)
    }

    static func checkTimeline() {
        var view = fixture()
        precondition(SystemPlayback(view) == nil)
        view.nowPlaying = TrackView(
            id: "id", title: "Song", artist: "Artist", album: "Album",
            duration: 210, number: 3, disc: nil, cover: nil)
        view.durationMs = 210_000
        let wholeSeconds = SystemPlayback(view)
        precondition(wholeSeconds?.rate == 0)
        view.durationMs = 210_875
        precondition(SystemPlayback(view)?.duration == 210.875)
        precondition(wholeSeconds != SystemPlayback(view))
        view.playing = true
        let initial = SystemPlayback(view)
        precondition(initial?.rate == 1)
        // Browsing and background artwork updates must not replace the clock.
        for revision in 1...100 {
            view.revision = UInt64(revision)
            view.busy.toggle()
            view.playlists.saved += 1
            precondition(initial == SystemPlayback(view))
        }
        view.timelineRevision += 1
        precondition(initial != SystemPlayback(view))
        let afterSeek = SystemPlayback(view)
        view.nowPlaying?.cover = "/fixture/art.img"
        precondition(afterSeek != SystemPlayback(view))
        for speed in UInt16(50)...200 {
            view.speed = speed
            precondition(SystemPlayback(view)?.rate == Double(speed) / 100)
            view.buffering = true
            precondition(SystemPlayback(view)?.rate == 0)
            view.buffering = false
        }
        view.playing = false
        precondition(SystemPlayback(view)?.rate == 0)
    }

    static func checkDeviceStops() {
        var gate = OutputGate()
        var view = fixture()
        precondition(gate.accepts(view))
        view.playing = true
        gate.stopping()
        gate.stopping()
        precondition(!gate.accepts(view))
        view.outputStops += 1
        precondition(!gate.accepts(view))
        view.outputStops += 1
        precondition(gate.accepts(view))
        gate.stopping()
        precondition(!gate.accepts(view))
        view.outputStops += 1
        view.playing = false
        precondition(gate.accepts(view))
        precondition(!gate.restartEngine)
        // The core detected a blocked output and Play already followed.
        view.outputStops += 1
        view.playing = true
        precondition(gate.accepts(view))
        precondition(gate.restartEngine)
        precondition(gate.accepts(view))
        precondition(!gate.restartEngine)
    }

    static func checkPausedOutput() {
        var gate = OutputGate()
        var view = fixture()
        view.nowPlaying = TrackView(
            id: "id", title: "Song", artist: "Artist", album: "Album",
            duration: 90, number: 1, disc: nil, cover: nil)
        precondition(!gate.discardPausedBuffer(for: view))
        view.playing = true
        precondition(!gate.discardPausedBuffer(for: view))
        view.timelineRevision += 1
        precondition(!gate.discardPausedBuffer(for: view))
        view.playing = false
        precondition(!gate.discardPausedBuffer(for: view))
        view.timelineRevision += 1
        precondition(gate.discardPausedBuffer(for: view))
        precondition(!gate.discardPausedBuffer(for: view))
        // A rapid seek and Play may arrive in the same update.
        view.playing = true
        view.timelineRevision += 1
        precondition(gate.discardPausedBuffer(for: view))

        var latency = OutputLatency()
        precondition(latency.change(route: 0.125, graph: 0.1) == 125)
        precondition(latency.change(route: 0.125, graph: 0.125) == nil)
        precondition(latency.change(route: 0.07, graph: 0.2074) == 208)
        precondition(latency.change(route: .nan, graph: 0.0625) == 63)
        precondition(latency.change(route: -1, graph: .infinity) == 0)
        precondition(latency.change(route: 0, graph: .greatestFiniteMagnitude) == .max)
    }

    static func fixture() -> AppSnapshot {
        let songs = TrackList(noHandle: .init())
        let albums = AlbumList(noHandle: .init())
        let releases = DiscoveryList(noHandle: .init())
        return AppSnapshot(
            revision: 0, artworkRevision: 0, connected: true, connecting: false,
            canRetryLogin: false, lidarrConnected: false, lidarrConnecting: false, canRetryLidarr: false,
            error: nil, libraryError: nil, moreError: nil, moreSongsError: nil, albumError: nil,
            busy: false, more: false, moreSongs: false, query: "", albums: albums, results: songs,
            artistSeeds: albums, detail: nil, tracks: songs, albumDuration: nil,
            multipleDiscs: false, discovering: false, discoveryError: nil,
            discoveryQuery: "", suggestions: releases, requests: releases, refreshingRequests: false,
            requestsUnavailable: false,
            playlists: PlaylistsView(
                items: PlaylistList(noHandle: .init()), selected: nil, tracks: songs, current: nil,
                loading: false, saving: false, error: nil, saved: 0),
            queue: songs, nowPlaying: nil, durationMs: 0, currentAlbumId: nil, current: nil, playing: false,
            trackRevision: 0, timelineRevision: 0,
            buffering: false, outputStops: 0, shuffled: false, repeatMode: .off, speed: 100)
    }
}
