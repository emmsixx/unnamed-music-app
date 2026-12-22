import Foundation

// The control queue is the only caller of these methods. Device activation,
// graph changes and teardown must never wait on the UI or the render block.
enum OutputStop: Sendable {
    case pause, interruption, discard, release, mediaReset
}

enum DeviceStatus: Sendable {
    case stopped
    case running(route: TimeInterval, graph: TimeInterval)
}

protocol OutputDevice: AnyObject, Sendable {
    func start(whileWanted: () -> Bool) throws -> DeviceStatus
    func stop(_ reason: OutputStop)
    func status(for engine: ObjectIdentifier?) -> DeviceStatus?
}

// A start can already be inside a blocking system call when Pause arrives.
// Check between setup steps, then check identity again on the main actor.
private final class OutputAttempt: @unchecked Sendable {
    private let lock = NSLock()
    private var current = true

    var wanted: Bool { lock.withLock { current } }
    func cancel() { lock.withLock { current = false } }
}

@MainActor
final class OutputController {
    private let control = DispatchQueue(label: "music.audio.control", qos: .userInitiated)
    private let device: any OutputDevice
    private let send: (Action) -> Void
    private var attempt: OutputAttempt?
    private var gate = OutputGate()
    private var latency = OutputLatency()
    private var hasTrack = false

    init(device: any OutputDevice, send: @escaping (Action) -> Void) {
        self.device = device
        self.send = send
    }

    func apply(_ view: AppSnapshot) -> Bool {
        guard gate.accepts(view) else { return false }
        let stale = gate.discardPausedBuffer(for: view)
        if hasTrack && view.nowPlaying == nil {
            stop(.release)
        } else if gate.restartEngine || stale {
            stop(.discard)
        } else if !view.playing && attempt != nil {
            stop(.pause)
        }
        hasTrack = view.nowPlaying != nil
        if view.playing && attempt == nil { start() }
        return true
    }

    func interruption() { interrupt(.interruption, action: .interrupted) }
    func disconnected() { interrupt(.pause, action: .headphonesDisconnected) }
    func mediaReset() { interrupt(.mediaReset, action: .interrupted) }

    private func interrupt(_ reason: OutputStop, action: Action) {
        gate.stopping()
        stop(reason)
        send(action)
    }

    private func stop(_ reason: OutputStop) {
        attempt?.cancel()
        attempt = nil
        control.async { [device] in device.stop(reason) }
    }

    private func start() {
        let next = OutputAttempt()
        attempt = next
        send(.outputOpening)
        control.async { [weak self, device] in
            guard next.wanted else { return }
            let status = (try? device.start { next.wanted }) ?? .stopped
            DispatchQueue.main.async { [weak self] in
                guard let self, attempt === next else { return }
                switch status {
                case .running(let route, let graph):
                    reportLatency(route: route, graph: graph)
                    send(.outputReady)
                case .stopped:
                    interrupt(.release, action: .outputError)
                }
            }
        }
    }

    func routeChanged(for engine: ObjectIdentifier? = nil) {
        let current = attempt
        control.async { [weak self, device] in
            guard let status = device.status(for: engine) else { return }
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                if let current, attempt === current {
                    switch status {
                    case .running(let route, let graph):
                        reportLatency(route: route, graph: graph)
                    case .stopped:
                        // The system can stop the graph when its format changes.
                        stop(.discard)
                        start()
                    }
                }
                send(.routeChanged)
            }
        }
    }

    private func reportLatency(route: TimeInterval, graph: TimeInterval) {
        if let ms = latency.change(route: route, graph: graph) {
            send(.outputLatency(ms: ms))
        }
    }

    deinit {
        attempt?.cancel()
        control.async { [device] in device.stop(.release) }
    }
}
