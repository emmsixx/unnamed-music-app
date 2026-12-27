import Foundation
import Observation

enum MusicTab: Hashable { case library, playlists, discover, requests, settings }

@MainActor
@Observable
final class MusicModel {
    let session: MusicSession
    let limits: RateLimits
    let version: String
    let qualities: [QualityOption]
    let coverLimits: [UInt32]
    let sleepMinutes: [UInt16]
    private let applyOutput: (AppSnapshot) -> Void
    private(set) var state: AppSnapshot
    var tab = MusicTab.library
    var playerSource: PlayerSource?
    var term = ""
    var discoveryTerm = ""
    private var albumOrigin: MusicTab?
    private var replacingAlbum: String?
    @ObservationIgnored private var refreshes: [UUID: AsyncStream<Void>.Continuation] = [:]

    init(session: MusicSession, applyOutput: @escaping (AppSnapshot) -> Void) {
        self.session = session
        self.applyOutput = applyOutput
        limits = session.limits()
        version = session.version()
        qualities = session.qualities()
        coverLimits = session.coverLimits()
        sleepMinutes = session.sleepMinutes()
        state = session.snapshot(after: nil)!
    }

    func observe() async {
        defer {
            for refresh in refreshes.values { refresh.finish() }
        }
        applyOutput(state)
        while !Task.isCancelled {
            let next = await session.nextSnapshot(after: state.revision)
            guard !Task.isCancelled else { return }
            if state.connected && !next.connected {
                playerSource = nil
                albumOrigin = nil
                tab = .library
                term = ""
                discoveryTerm = ""
            }
            if let replacingAlbum, next.detail?.id != replacingAlbum { self.replacingAlbum = nil }
            state = next
            applyOutput(next)
            for refresh in refreshes.values { refresh.yield(()) }
        }
    }

    func send(_ action: Action) { session.send(action: action) }

    // Pull-to-refresh stays active until the displayed snapshot finishes
    // loading. Multiple tabs can wait without another UniFFI subscription.
    func refresh(_ action: Action, while loading: (AppSnapshot) -> Bool) async {
        guard !Task.isCancelled else { return }
        let id = UUID()
        let (updates, continuation) = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))
        refreshes[id] = continuation
        defer {
            refreshes[id] = nil
            continuation.finish()
        }
        send(action)
        for await _ in updates {
            if !state.connected || !loading(state) { return }
        }
    }

    func open(_ id: String) {
        // Another tab can still own the single core detail. Don't push its
        // cover and songs into this tab while the open command is in flight.
        replacingAlbum = state.detail?.id == id ? nil : state.detail?.id
        albumOrigin = tab
        send(.album(id: id))
    }

    func showsAlbum(in origin: MusicTab) -> Bool {
        albumOrigin == origin && replacingAlbum == nil && state.detail != nil
    }

    func closeAlbum(from origin: MusicTab) {
        // Ignore a late dismissal from a different tab's navigation stack.
        guard albumOrigin == origin else { return }
        albumOrigin = nil
        send(.closeAlbum)
    }

    func explore(_ query: String, byArtist: Bool = true) {
        // A new search replaces Discover's own destination. Leave an
        // album in Library or Requests available on the way back.
        closeAlbum(from: .discover)
        discoveryTerm = query
        tab = .discover
        send(.discover(query: query, byArtist: byArtist))
    }
}

extension AppSnapshot {
    var multiplier: Double { Double(speed) / 100 }
}
