import Foundation

// Keep the first visible album across search without materializing album
// IDs for the entire grid. The heading is part of the first row's position.
struct LibraryPosition {
    private var index: Int?

    func target(count: Int) -> Int? {
        guard let index, index < count else { return nil }
        return index
    }

    mutating func moved(to next: Int?) {
        // The outgoing scroll view reports nil when search replaces it.
        guard let next else { return }
        index = next > 0 ? next : nil
    }

    mutating func resized(count: Int) {
        index = target(count: count)
    }
}

struct PlayerLayout {
    let sideBySide: Bool
    let cover: CGFloat

    init(size: CGSize, accessibility: Bool) {
        sideBySide = !accessibility && size.width >= 520 && size.width > size.height
        let available = max(0, size.width - 40)
        // Reserve a full transport row and the gap in landscape. In portrait
        // let artwork take up the space left after the labels and controls.
        let width = sideBySide ? available - 304 : available
        let height = max(160, size.height - (sideBySide ? 40 : 340))
        cover = min(width, height, accessibility ? 220 : 360).rounded(.down)
    }
}

// A validated duration can differ from the library's whole-second estimate.
// Round the remaining time up so it reaches zero only at the end of the song.
struct PlayerTime: Equatable {
    let elapsed: UInt32
    let remaining: UInt32?

    init(position: UInt32, duration: UInt32) {
        let shown = duration == 0 ? position : min(position, duration)
        elapsed = shown / 1000
        remaining = duration == 0 ? nil : UInt32((UInt64(duration - shown) + 999) / 1000)
    }
}

// Apple's Now Playing clock extrapolates from elapsed time and playback rate.
// Only replace it when the active item or its timeline actually changes.
struct SystemPlayback: Equatable {
    let track: TrackView
    let duration: TimeInterval
    let timeline: UInt64
    let speed: UInt16
    let advancing: Bool

    var multiplier: Double { Double(speed) / 100 }
    var rate: Double { advancing ? multiplier : 0 }

    init?(_ state: AppSnapshot) {
        guard let track = state.nowPlaying else { return nil }
        self.track = track
        duration = Double(state.durationMs) / 1000
        timeline = state.timelineRevision
        speed = state.speed
        advancing = state.playing && !state.buffering
    }
}

// The native device can go away before a queued "playing" snapshot reaches
// the main actor. Wait for every reported stop to reach Rust, even if the
// observer coalesces the pause and a subsequent explicit Play into one view.
struct OutputGate {
    private var pendingThrough: UInt64 = 0
    private var pausedAt: UInt64?
    private(set) var restartEngine = false

    mutating func stopping() { pendingThrough += 1 }

    mutating func accepts(_ state: AppSnapshot) -> Bool {
        guard state.outputStops >= pendingThrough else { return false }
        // An extra stop came from the core when a running engine stopped
        // pulling samples. Play must start a new render cycle in that case.
        restartEngine = state.outputStops > pendingThrough
        pendingThrough = state.outputStops
        return true
    }

    // Pause can leave a period in the graph. An unchanged resume can use
    // it. A seek or another selection must retire it before the next start.
    mutating func discardPausedBuffer(for state: AppSnapshot) -> Bool {
        let stale = pausedAt.map { $0 != state.timelineRevision } ?? false
        pausedAt = state.playing || state.nowPlaying == nil ? nil : state.timelineRevision
        return stale
    }
}

struct OutputLatency {
    private var last: UInt32?

    // Both APIs can include the same hardware delay. Report a single
    // estimate in milliseconds, outside the render block.
    mutating func change(route: TimeInterval, graph: TimeInterval) -> UInt32? {
        let seconds = max(0, route.isFinite ? route : 0, graph.isFinite ? graph : 0)
        let ms = UInt32(min(Double(UInt32.max), (seconds * 1000).rounded(.up)))
        guard ms != last else { return nil }
        last = ms
        return ms
    }
}

enum PlayerGesture {
    static func offset(_ drag: CGSize) -> CGFloat {
        guard horizontal(drag) else { return 0 }
        return min(32, max(-32, drag.width * 0.5))
    }

    static func changeTrack(_ drag: CGSize, projected: CGFloat) -> Action? {
        guard horizontal(drag) else { return nil }
        let dx = drag.width
        // A quick flick can finish short of a full cover width.
        let flick = abs(dx) >= 24 && abs(projected) >= 100 && projected.sign == dx.sign
        guard abs(dx) >= 44 || flick else { return nil }
        return dx < 0 ? .next : .previousTrack
    }

    private static func horizontal(_ drag: CGSize) -> Bool {
        abs(drag.width) > abs(drag.height) * 1.5
    }

    // Measure between the thumb centers. In right-to-left layouts the
    // minimum may be the right endpoint.
    static func fraction(at x: CGFloat, start: CGFloat, end: CGFloat) -> Float? {
        guard end != start else { return nil }
        let fraction = (x - start) / (end - start)
        guard fraction.isFinite else { return nil }
        return Float(min(1, max(0, fraction)))
    }
}
