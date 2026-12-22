import Foundation

// The first activation waits for a main-actor test command. A synchronous
// start on that actor would deadlock. No real audio session is involved.
final class TestOutput: OutputDevice, @unchecked Sendable {
    enum Step { case blocked, success, failure }
    enum Failure: Error { case unavailable }

    let resume = DispatchSemaphore(value: 0)
    private var steps: [Step]
    private var routes: [DeviceStatus]
    private let lock = NSLock()
    private var events: [String] = []
    var history: [String] { lock.withLock { events } }

    init(_ steps: [Step], routes: [DeviceStatus] = []) {
        self.steps = steps
        self.routes = routes
    }

    private func record(_ name: String) {
        dispatchPrecondition(condition: .notOnQueue(.main))
        lock.withLock { events.append(name) }
    }

    func start(whileWanted: () -> Bool) throws -> DeviceStatus {
        record("start")
        switch steps.removeFirst() {
        case .blocked:
            precondition(resume.wait(timeout: .now() + 5) == .success)
            precondition(!whileWanted())
            record("cancelled")
            // Simulate an OS call finishing after the user cancelled it.
            return .running(route: 0.7, graph: 0)
        case .success:
            return .running(route: 0.125, graph: 0.1)
        case .failure:
            throw Failure.unavailable
        }
    }

    func stop(_ reason: OutputStop) { record(String(describing: reason)) }

    func status(for engine: ObjectIdentifier?) -> DeviceStatus? {
        if engine != nil { return nil }
        record("route")
        return routes.removeFirst()
    }
}

extension PlaybackChecks {
    @MainActor
    static func checkOutputControl() async throws {
        let device = TestOutput(
            [.blocked, .success, .failure, .success],
            routes: [.running(route: 0.21, graph: 0.25), .stopped])
        var events: [String] = []
        let control = OutputController(device: device) { action in
            switch action {
            case .outputOpening: events.append("opening")
            case .outputReady: events.append("ready")
            case .outputError: events.append("failed")
            case .headphonesDisconnected: events.append("disconnected")
            case .interrupted: events.append("interrupted")
            case .routeChanged: events.append("changed")
            case .outputLatency(let ms): events.append("delay \(ms)")
            default: preconditionFailure("Unexpected device message")
            }
        }
        func until(_ ready: () -> Bool) async throws {
            for _ in 0..<2_000 {
                if ready() { return }
                try await Task.sleep(nanoseconds: 1_000_000)
            }
            preconditionFailure("Device state did not settle")
        }

        var view = AppSnapshot.fixture()
        view.nowPlaying = TrackView(
            id: "id", title: "Song", artist: "Artist", album: "Album",
            duration: 90, number: 1, disc: nil, cover: nil)
        view.playing = true
        for _ in 0..<100 { precondition(control.apply(view)) }
        try await until { device.history == ["start"] }
        precondition(events == ["opening"])

        control.disconnected()
        precondition(!control.apply(view))
        view.outputStops += 1
        view.playing = false
        precondition(control.apply(view))
        // A paused seek and Play coalesced. Cancel that start before the
        // first one returns, then explicitly resume on the new route.
        view.timelineRevision += 1
        view.playing = true
        precondition(control.apply(view))
        view.playing = false
        precondition(control.apply(view))
        view.playing = true
        precondition(control.apply(view))
        device.resume.signal()
        try await until { events.last == "ready" }
        precondition(device.history == ["start", "cancelled", "pause", "discard", "pause", "start"])
        precondition(events == ["opening", "disconnected", "opening", "opening", "delay 125", "ready"])

        // A retired graph cannot publish timing. A live route can change
        // latency without reopening, or stop and require a fresh start.
        control.routeChanged(for: ObjectIdentifier(device))
        control.routeChanged()
        try await until { events.last == "changed" }
        precondition(events.suffix(2) == ["delay 250", "changed"])
        precondition(events.filter { $0 == "changed" }.count == 1)
        control.routeChanged()
        try await until { events.last == "failed" && device.history.last == "release" }
        precondition(!control.apply(view))
        view.outputStops += 1
        precondition(control.apply(view))
        try await until { events.last == "ready" }
        precondition(events.suffix(3) == ["opening", "delay 125", "ready"])

        control.interruption()
        control.mediaReset()
        view.playing = false
        view.outputStops += 1
        precondition(!control.apply(view))
        view.outputStops += 1
        view.nowPlaying = nil
        precondition(control.apply(view))
        try await until { device.history.suffix(3) == ["interruption", "mediaReset", "release"] }
        precondition(events.suffix(2) == ["interrupted", "interrupted"])
    }
}
