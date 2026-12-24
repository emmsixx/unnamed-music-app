import Foundation
#if canImport(CoreGraphics)
import CoreGraphics
#endif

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

// SwiftUI can keep both accessory placements alive, as well as one legacy
// bar per tab. Return the sheet to the exact bar that opened it, even if
// playback has moved to a different song while it was open.
enum PlayerSource: Hashable, Identifiable {
    case expanded, inline, bar(MusicTab)

    var id: Self { self }
    var cover: CGFloat { self == .inline ? 28 : 30 }
    var leading: CGFloat { self == .inline ? 12 : 16 }
    var trailing: CGFloat {
        switch self {
        case .expanded: 8
        case .inline: 6
        case .bar: 12
        }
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
        let height = max(160, size.height - (sideBySide ? 40 : 368))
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
    let canSkipNext: Bool

    var multiplier: Double { Double(speed) / 100 }
    var rate: Double { advancing ? multiplier : 0 }

    init?(_ state: AppSnapshot) {
        guard let track = state.nowPlaying else { return nil }
        self.track = track
        duration = Double(state.durationMs) / 1000
        timeline = state.timelineRevision
        speed = state.speed
        advancing = state.playing && !state.buffering
        canSkipNext = state.canSkipNext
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

// Measure the words separately from the rate. A wide speed label should
// never be the only thing left on screen when the song title is short.
struct CaptionWidths {
    static let inset: CGFloat = 8
    var title: CGFloat = 0
    var artist: CGFloat = 0
    var bar: CGFloat = 0

    func travel(for dx: CGFloat, showsArtist: Bool, rightToLeft: Bool) -> CGFloat {
        let towardArt = (dx < 0) != rightToLeft
        let shorterLine = showsArtist ? min(title, artist) : title
        let available = towardArt ? shorterLine : bar - 2 * Self.inset
        // Use the inset first. Keep short lines fully visible and ease
        // only part of a longer line into the edge.
        return min(PlayerGesture.travel, Self.inset + max(0, available - 24) * 0.3)
    }
}

// A gesture belongs to the displayed occurrence. If the song ends underneath
// the finger, don't skip the next song a second time on release.
struct PlayerSwipe: Equatable {
    let revision: UInt64
    private let horizontal: Bool
    private(set) var translation: CGSize

    init(revision: UInt64, translation: CGSize) {
        self.revision = revision
        self.translation = translation
        horizontal = PlayerGesture.horizontal(translation)
    }

    func moved(to translation: CGSize) -> Self {
        var copy = self
        copy.translation = translation
        return copy
    }

    func offset(for current: UInt64, reduceMotion: Bool, limit: CGFloat = PlayerGesture.travel) -> CGFloat {
        guard !reduceMotion, current == revision, horizontal else { return 0 }
        // A curved drag follows the original axis. Only recheck the final
        // angle when deciding whether to change the song on release.
        return PlayerGesture.offset(translation.width, limit: limit)
    }

    func action(for current: UInt64, projected: CGFloat) -> Action? {
        guard current == revision, horizontal else { return nil }
        return PlayerGesture.changeTrack(translation, projected: projected)
    }
}

enum PlayerGesture {
    static let travel: CGFloat = 64

    static func offset(_ width: CGFloat, limit: CGFloat = travel) -> CGFloat {
        guard width.isFinite, limit > 0 else { return 0 }
        // Start close to finger speed, then ease into resistance. A long
        // swipe should never pull the label under the playback controls.
        return width / hypot(1, width / limit)
    }

    // The system can hold the first frame of a new song during a gesture.
    // The two lines must stay legible even on that frame. Use one attenuation
    // for both phases so rapid swipes can't compound two fades.
    static func opacity(offset: CGFloat, arrival: Double) -> Double {
        let progress = max(Double(abs(offset) / travel), 1 - arrival)
        return 1 - 0.20 * min(1, progress)
    }

    static func changeTrack(_ drag: CGSize, projected: CGFloat) -> Action? {
        guard horizontal(drag) else { return nil }
        let dx = drag.width
        // A quick flick can finish short of a full cover width.
        let flick = abs(dx) >= 24 && abs(projected) >= 100 && projected.sign == dx.sign
        guard abs(dx) >= 44 || flick else { return nil }
        return dx < 0 ? .next : .previousTrack
    }

    fileprivate static func horizontal(_ drag: CGSize) -> Bool {
        drag.width.isFinite && abs(drag.width) > abs(drag.height) * 1.5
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
