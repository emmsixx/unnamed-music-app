import AVFoundation
import MediaPlayer
import UIKit

// AVAudioEngine may retain the render block through a route change. The block
// keeps its owner alive until the last callback has returned. The core owns
// decoding, buffering, the source-time clock and all speed conversions.
private final class PCMOwner: @unchecked Sendable {
    let handle: UInt64

    init(_ handle: UInt64) { self.handle = handle }
    deinit { music_audio_release(handle) }

    // Defined outside the main actor. There is one consumer of this handle.
    func makeNode(format: AVAudioFormat) -> AVAudioSourceNode {
        AVAudioSourceNode(format: format) { [self] silent, _, count, output in
            let buffers = UnsafeMutableAudioBufferListPointer(output)
            guard buffers.count == 2,
                buffers[0].mDataByteSize >= count * 4,
                buffers[1].mDataByteSize >= count * 4,
                let left = buffers[0].mData, let right = buffers[1].mData
            else { return kAudio_ParamError }
            let played = music_audio_render(
                handle, left.assumingMemoryBound(to: Float.self),
                right.assumingMemoryBound(to: Float.self), count
            )
            silent.pointee = ObjCBool(played == 0)
            return noErr
        }
    }
}

// Confined to OutputController's serial queue. The render block captures
// only PCMOwner and never calls back into this object.
private final class NativeOutput: OutputDevice, @unchecked Sendable {
    static let rate: UInt32 = 48_000
    private let owner: PCMOwner
    private lazy var device = AVAudioSession.sharedInstance()
    private var engine: AVAudioEngine?
    private var source: AVAudioSourceNode?
    private var active = false

    init(handle: UInt64) { owner = PCMOwner(handle) }

    func start(whileWanted: () -> Bool) throws -> DeviceStatus {
        try device.setCategory(.playback, mode: .default)
        guard whileWanted() else { return .stopped }
        try device.setActive(true)
        active = true
        guard whileWanted() else {
            deactivate()
            return .stopped
        }
        let engine = self.engine ?? AVAudioEngine()
        self.engine = engine
        if source == nil {
            let format = AVAudioFormat(standardFormatWithSampleRate: Double(Self.rate), channels: 2)!
            let node = owner.makeNode(format: format)
            engine.attach(node)
            engine.connect(node, to: engine.mainMixerNode, format: format)
            source = node
        }
        engine.prepare()
        guard whileWanted() else {
            deactivate()
            return .stopped
        }
        try engine.start()
        return status(for: nil) ?? .stopped
    }

    func stop(_ reason: OutputStop) {
        switch reason {
        case .pause, .interruption:
            if engine?.isRunning == true { engine?.pause() }
            if reason == .interruption { active = false }
        case .discard:
            engine?.stop()
            engine?.reset()
        case .release, .mediaReset:
            engine?.stop()
            source = nil
            engine = nil
            if reason == .release { deactivate() }
            active = false
        }
    }

    private func deactivate() {
        guard active else { return }
        try? device.setActive(false, options: .notifyOthersOnDeactivation)
        active = false
    }

    func status(for id: ObjectIdentifier?) -> DeviceStatus? {
        if let id, engine.map(ObjectIdentifier.init) != id { return nil }
        guard active, engine?.isRunning == true else { return .stopped }
        return .running(route: device.outputLatency, graph: source?.outputPresentationLatency ?? 0)
    }
}

@MainActor
final class AudioHost: NSObject {
    static let rate = NativeOutput.rate
    private let session: MusicSession
    private let output: OutputController
    private var remotes: [(MPRemoteCommand, Any)] = []
    private var artworkPath: String?
    private var artwork: MPMediaItemArtwork?
    private var loadArtwork: Task<Void, Never>?
    private var playback: SystemPlayback?

    init(session: MusicSession, handle: UInt64) {
        self.session = session
        output = OutputController(device: NativeOutput(handle: handle)) { session.send(action: $0) }
        super.init()
        registerCommands()
        observe(AVAudioSession.interruptionNotification, #selector(interruption(_:)))
        observe(AVAudioSession.routeChangeNotification, #selector(route(_:)))
        observe(AVAudioSession.mediaServicesWereResetNotification, #selector(resetAudio(_:)))
        observe(.AVAudioEngineConfigurationChange, #selector(configurationChanged(_:)))
    }

    private func observe(_ name: NSNotification.Name, _ action: Selector) {
        NotificationCenter.default.addObserver(self, selector: action, name: name, object: nil)
    }

    // AVFoundation posts some notifications on a private queue.
    @objc private nonisolated func interruption(_ note: Notification) {
        let raw = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
        guard let raw, let kind = AVAudioSession.InterruptionType(rawValue: raw) else { return }
        Task { @MainActor in
            if kind == .began {
                output.interruption()
            } else {
                // An explicit Play can reactivate the session even if iOS
                // never sent an end notification after suspending the app.
                session.send(action: .interruptionEnded)
            }
        }
    }

    @objc private nonisolated func route(_ note: Notification) {
        let raw = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
        guard let raw, let reason = AVAudioSession.RouteChangeReason(rawValue: raw) else { return }
        Task { @MainActor in
            if reason == .oldDeviceUnavailable {
                output.disconnected()
            }
            output.routeChanged()
        }
    }

    @objc private nonisolated func configurationChanged(_ note: Notification) {
        guard let changed = note.object as? AVAudioEngine else { return }
        let id = ObjectIdentifier(changed)
        Task { @MainActor in output.routeChanged(for: id) }
    }

    @objc private nonisolated func resetAudio(_ note: Notification) {
        Task { @MainActor in
            output.mediaReset()
            playback = nil
            updateArtwork(nil)
            for (command, _) in remotes { command.isEnabled = false }
            MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        }
    }

    func apply(_ view: AppSnapshot) {
        guard output.apply(view) else { return }
        let next = SystemPlayback(view)
        guard next != playback else { return }
        if next?.duration != playback?.duration || next?.canSkipNext != playback?.canSkipNext {
            let center = MPRemoteCommandCenter.shared()
            for (command, _) in remotes {
                if command === center.changePlaybackPositionCommand {
                    command.isEnabled = (next?.duration ?? 0) > 0
                } else if command === center.nextTrackCommand {
                    command.isEnabled = next?.canSkipNext == true
                } else {
                    command.isEnabled = next != nil
                }
            }
        }
        playback = next
        updateArtwork(next?.track.cover)
        publish()
    }

    private func registerCommands() {
        let remote = MPRemoteCommandCenter.shared()
        let session = self.session
        func wire(_ command: MPRemoteCommand, _ action: Action) {
            command.isEnabled = false
            let token = command.addTarget { _ in
                session.send(action: action)
                return .success
            }
            remotes.append((command, token))
        }
        wire(remote.playCommand, .play)
        wire(remote.pauseCommand, .pause)
        wire(remote.togglePlayPauseCommand, .toggle)
        wire(remote.nextTrackCommand, .next)
        wire(remote.previousTrackCommand, .previous)
        let seek = remote.changePlaybackPositionCommand
        seek.isEnabled = false
        let token = seek.addTarget { event in
            guard let event = event as? MPChangePlaybackPositionCommandEvent,
                event.positionTime.isFinite
            else { return .commandFailed }
            let ms = max(0, min(event.positionTime * 1000, Double(UInt32.max)))
            session.send(action: .remoteSeek(ms: UInt32(ms)))
            return .success
        }
        remotes.append((seek, token))
    }

    private func updateArtwork(_ path: String?) {
        guard path != artworkPath else { return }
        artworkPath = path
        artwork = nil
        loadArtwork?.cancel()
        guard let path else { return }
        loadArtwork = Task { [weak self] in
            let image = await AlbumImage.load(path)
            guard let self, let image, !Task.isCancelled, path == self.artworkPath else { return }
            self.artwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
            // Reading and writing the old dictionary can rewind the system
            // clock by the time it took to decode a late cover.
            self.publish()
        }
    }

    private func publish() {
        let center = MPNowPlayingInfoCenter.default()
        guard let playback else {
            center.nowPlayingInfo = nil
            return
        }
        let track = playback.track
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: track.title,
            MPMediaItemPropertyArtist: track.artist,
            MPMediaItemPropertyAlbumTitle: track.album,
            MPMediaItemPropertyPlaybackDuration: playback.duration,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: playback.multiplier,
            MPNowPlayingInfoPropertyPlaybackRate: playback.rate,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: Double(session.positionMs()) / 1000,
        ]
        if let artwork { info[MPMediaItemPropertyArtwork] = artwork }
        center.nowPlayingInfo = info
    }

    deinit {
        loadArtwork?.cancel()
        for (command, token) in remotes { command.removeTarget(token) }
        NotificationCenter.default.removeObserver(self)
    }
}
