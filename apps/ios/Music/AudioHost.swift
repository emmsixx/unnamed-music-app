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

@MainActor
final class AudioHost: NSObject {
    static let rate: UInt32 = 48_000
    private let session: MusicSession
    private let device = AVAudioSession.sharedInstance()
    private let owner: PCMOwner
    private var engine = AVAudioEngine()
    private var source: AVAudioSourceNode?
    private var interrupted = false
    private var active = false
    private var remotes: [(MPRemoteCommand, Any)] = []
    private var artworkPath: String?
    private var artwork: MPMediaItemArtwork?
    private var loadArtwork: Task<Void, Never>?
    private var playingInfoRefresh: Task<Void, Never>?

    init(session: MusicSession, handle: UInt64) {
        self.session = session
        owner = PCMOwner(handle)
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
            interrupted = kind == .began
            if interrupted {
                engine.pause()
                active = false
                session.send(action: .interrupted)
            } else {
                // Wait for an explicit play command after an interruption.
                session.send(action: .interruptionEnded)
                session.send(action: .outputReady)
            }
        }
    }

    @objc private nonisolated func route(_ note: Notification) {
        let raw = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
        guard let raw, let reason = AVAudioSession.RouteChangeReason(rawValue: raw) else { return }
        Task { @MainActor in
            if reason == .oldDeviceUnavailable {
                engine.pause()
                session.send(action: .headphonesDisconnected)
            }
            session.send(action: .routeChanged)
            if !device.currentRoute.outputs.isEmpty { session.send(action: .outputReady) }
        }
    }

    @objc private nonisolated func configurationChanged(_ note: Notification) {
        guard let changed = note.object as? AVAudioEngine else { return }
        Task { @MainActor in
            guard changed === engine else { return }
            session.send(action: .routeChanged)
        }
    }

    @objc private nonisolated func resetAudio(_ note: Notification) {
        Task { @MainActor in
            engine.stop()
            source = nil
            engine = AVAudioEngine()
            active = false
            session.send(action: .interrupted)
            session.send(action: .outputReady)
        }
    }

    private func start() throws {
        try device.setCategory(.playback, mode: .default)
        try device.setActive(true)
        active = true
        if source == nil {
            let format = AVAudioFormat(standardFormatWithSampleRate: Double(Self.rate), channels: 2)!
            let node = owner.makeNode(format: format)
            engine.attach(node)
            engine.connect(node, to: engine.mainMixerNode, format: format)
            source = node
        }
        engine.prepare()
        try engine.start()
        session.send(action: .outputReady)
    }

    func apply(_ view: AppSnapshot) {
        if view.playing && !engine.isRunning && !interrupted {
            do { try start() } catch {
                session.send(action: .outputError)
            }
        } else if !view.playing && engine.isRunning {
            engine.pause()
        }
        if view.nowPlaying == nil && active {
            try? device.setActive(false, options: .notifyOthersOnDeactivation)
            active = false
        }

        for (command, _) in remotes { command.isEnabled = view.nowPlaying != nil }
        updateArtwork(view.nowPlaying?.cover)
        publish(view)
        if view.playing && playingInfoRefresh == nil {
            playingInfoRefresh = Task { [weak self] in
                while !Task.isCancelled {
                    do { try await Task.sleep(for: .seconds(1)) } catch { break }
                    self?.updateClock()
                }
            }
        } else if !view.playing {
            playingInfoRefresh?.cancel()
            playingInfoRefresh = nil
        }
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
            let art = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
            self.artwork = art
            let center = MPNowPlayingInfoCenter.default()
            var info = center.nowPlayingInfo
            info?[MPMediaItemPropertyArtwork] = art
            center.nowPlayingInfo = info
        }
    }

    private func publish(_ state: AppSnapshot) {
        let center = MPNowPlayingInfoCenter.default()
        guard let track = state.nowPlaying else {
            center.nowPlayingInfo = nil
            return
        }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: track.title,
            MPMediaItemPropertyArtist: track.artist,
            MPMediaItemPropertyAlbumTitle: track.album,
            MPMediaItemPropertyPlaybackDuration: Double(track.duration),
            MPNowPlayingInfoPropertyDefaultPlaybackRate: state.multiplier,
            MPNowPlayingInfoPropertyPlaybackRate: state.playing && !session.buffering()
                ? state.multiplier : 0.0,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: Double(session.positionMs()) / 1000,
        ]
        if let artwork { info[MPMediaItemPropertyArtwork] = artwork }
        center.nowPlayingInfo = info
    }

    private func updateClock() {
        let center = MPNowPlayingInfoCenter.default()
        guard var info = center.nowPlayingInfo else { return }
        let rate = info[MPNowPlayingInfoPropertyDefaultPlaybackRate] as? Double ?? 1.0
        info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = Double(session.positionMs()) / 1000
        info[MPNowPlayingInfoPropertyPlaybackRate] = session.buffering() ? 0.0 : rate
        center.nowPlayingInfo = info
    }

    deinit {
        playingInfoRefresh?.cancel()
        loadArtwork?.cancel()
        for (command, token) in remotes { command.removeTarget(token) }
        engine.stop()
        NotificationCenter.default.removeObserver(self)
    }
}
