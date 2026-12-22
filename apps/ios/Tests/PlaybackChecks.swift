import Foundation

// NoHandle lists stay on the Swift side. The integration checks below
// use an isolated session and real lists created by the Rust worker.
@main
struct PlaybackChecks {
    static func main() async throws {
        uniffiEnsureMusicFfiInitialized()
        checkGestures()
        checkMiniPlayer()
        checkLayout()
        checkPlayerTime()
        checkLibraryPosition()
        checkTimeline()
        checkDeviceStops()
        checkPausedOutput()
        try await checkOutputControl()
        try await checkSession()
        await checkNavigation()
        print("Swift playback, gesture, navigation and binding checks passed.")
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
        let transport: CGFloat = 4 * 44 + 68
        for width: CGFloat in [320, 375, 390, 430, 520, 568, 844] {
            for height: CGFloat in [244, 360, 480, 740, 910] {
                let size = CGSize(width: width, height: height)
                for large in [true, false] {
                    let layout = PlayerLayout(size: size, accessibility: large)
                    precondition(layout.cover <= min(large ? 220 : 360, size.width - 40))
                    precondition(layout.cover >= 160)
                    if layout.sideBySide {
                        precondition(!large && size.width > size.height)
                        let remaining = width - 40 - layout.cover - 28
                        precondition(remaining >= transport)
                    }
                }
            }
        }
        precondition(PlayerLayout(size: CGSize(width: 390, height: 736), accessibility: false).cover == 350)
        precondition(PlayerLayout(size: CGSize(width: 375, height: 570), accessibility: false).cover == 202)
    }

    static func checkMiniPlayer() {
        let sources: Set<PlayerSource> = [
            .expanded, .inline, .bar(.library), .bar(.playlists), .bar(.discover), .bar(.requests), .bar(.settings),
        ]
        precondition(sources.count == 7)
        let expanded = PlayerSource.expanded
        precondition(expanded.leading == 16 && expanded.cover == 30 && expanded.trailing == 8)
        // The 48pt system accessory leaves 9pt above and below the art.
        // Two fixed 44pt transport targets share the remaining row.
        for source in sources {
            precondition(source.cover <= 30)
            let width: CGFloat = source == .inline ? 200 : 278
            let title = width - source.leading - source.cover - 16 - 88 - source.trailing
            precondition(title >= (source == .inline ? 44 : 100))
        }
        // Keep the words visible when a speed badge is wider than the
        // song and artist together. Mirror the limits in right-to-left UI.
        for rtl in [false, true] {
            let towardArt: CGFloat = rtl ? 500 : -500
            let widths = CaptionWidths(title: 36, artist: 26, bar: 244)
            let limit = widths.travel(for: towardArt, showsArtist: true, rightToLeft: rtl)
            let offset = abs(PlayerGesture.offset(towardArt, limit: limit))
            precondition(offset > 7 && offset < 10)
            precondition(widths.travel(for: -towardArt, showsArtist: true, rightToLeft: rtl) == 64)
            precondition(widths.travel(for: towardArt, showsArtist: false, rightToLeft: rtl) > limit)
            let tiny = CaptionWidths(title: 4, artist: 8, bar: 60)
            precondition(tiny.travel(for: towardArt, showsArtist: true, rightToLeft: rtl) == CaptionWidths.inset)
            precondition(tiny.travel(for: -towardArt, showsArtist: false, rightToLeft: rtl) <= 20)
            let long = CaptionWidths(title: 196, artist: 160, bar: 244)
            precondition(long.travel(for: towardArt, showsArtist: true, rightToLeft: rtl) > 40)
        }
    }

    static func checkPlayerTime() {
        let unknown = PlayerTime(position: 5_500, duration: 0)
        precondition(unknown.elapsed == 5 && unknown.remaining == nil)
        let audible = PlayerTime(position: 180_000, duration: 180_001)
        precondition(audible.elapsed == 180 && audible.remaining == 1)
        let corrected = PlayerTime(position: 180_002, duration: 179_500)
        precondition(corrected.elapsed == 179 && corrected.remaining == 0)
        precondition(PlayerTime(position: 0, duration: .max).remaining == 4_294_968)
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
            var previous: CGFloat = 0
            for dx in stride(from: CGFloat(1), through: 500, by: 1) {
                let x = direction * PlayerGesture.offset(dx * direction)
                precondition(x > previous && x < 64 && x <= dx)
                for arrival in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let opacity = PlayerGesture.opacity(offset: direction * x, arrival: arrival)
                    precondition((0.80...1.0).contains(opacity))
                }
                previous = x
            }
            let diagonal = PlayerSwipe(revision: 12, translation: drag(30, 20))
            precondition(diagonal.offset(for: 12, reduceMotion: false) == 0)
            let vertical = PlayerSwipe(revision: 12, translation: drag(2, 16)).moved(to: drag(80, 6))
            precondition(vertical.offset(for: 12, reduceMotion: false) == 0)
            precondition(vertical.action(for: 12, projected: 0) == nil)
            let start = PlayerSwipe(revision: 12, translation: drag(14, 2))
            precondition(start.offset(for: 12, reduceMotion: false) * direction > 13)
            let arc = start.moved(to: drag(60, 39))
            let bent = arc.moved(to: drag(60, 40))
            precondition(arc.offset(for: 12, reduceMotion: false) == bent.offset(for: 12, reduceMotion: false))
            precondition(arc.action(for: 12, projected: 0) != nil)
            precondition(bent.action(for: 12, projected: 0) == nil)
            precondition(bent.moved(to: drag(-60)).offset(for: 12, reduceMotion: false) * direction < 0)
            let swipe = PlayerSwipe(revision: 12, translation: drag(80, 6))
            precondition(swipe.offset(for: 12, reduceMotion: false) * direction > 32)
            precondition(swipe.offset(for: 12, reduceMotion: true) == 0)
            precondition(swipe.offset(for: 13, reduceMotion: false) == 0)
            precondition(swipe.action(for: 12, projected: 0) != nil)
            precondition(swipe.action(for: 13, projected: 0) == nil)
        }
        precondition(PlayerGesture.offset(.infinity) == 0 && PlayerGesture.offset(.nan) == 0)
        precondition(PlayerGesture.opacity(offset: 0, arrival: 0) == 0.80)
        precondition(PlayerGesture.opacity(offset: 0, arrival: 1) == 1)
        precondition(PlayerGesture.fraction(at: 0, start: 10, end: 110) == 0)
        precondition(PlayerGesture.fraction(at: 120, start: 10, end: 110) == 1)
        precondition(PlayerGesture.fraction(at: 35, start: 10, end: 110) == 0.25)
        precondition(PlayerGesture.fraction(at: 35, start: 110, end: 10) == 0.75)
        precondition(PlayerGesture.fraction(at: 35, start: 10, end: 10) == nil)
        precondition(PlayerGesture.fraction(at: .nan, start: 10, end: 110) == nil)
    }

    static func checkTimeline() {
        var view = AppSnapshot.fixture()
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
        view.canSkipNext = true
        precondition(initial != SystemPlayback(view) && SystemPlayback(view)?.canSkipNext == true)
        view.canSkipNext = false
        // Browsing and background artwork updates must not replace the clock.
        for revision in 1...100 {
            view.revision = UInt64(revision)
            view.libraryBusy.toggle()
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
            let stalled = SystemPlayback(view)
            precondition(stalled?.rate == 0)
            view.showBuffering = true
            precondition(SystemPlayback(view) == stalled)
            view.showBuffering = false
            view.buffering = false
        }
        view.playing = false
        precondition(SystemPlayback(view)?.rate == 0)
    }

    static func checkDeviceStops() {
        var gate = OutputGate()
        var view = AppSnapshot.fixture()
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
        var view = AppSnapshot.fixture()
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
}
