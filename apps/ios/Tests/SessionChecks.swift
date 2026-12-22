import Foundation

extension PlaybackChecks {
    // Drive the exported control and render APIs together. The factory exists
    // only in test bindings and the Python host supplies an isolated directory.
    @MainActor
    static func checkSession() async throws {
        let arguments = CommandLine.arguments
        precondition(arguments.count == 3 && URL(string: arguments[1])?.host == "127.0.0.1")
        let session = isolatedTestSession(dataDir: arguments[2])
        let device = TestOutput([.success, .success])
        let controller = OutputController(device: device) { session.send(action: $0) }
        let output = session.takeOutput()!
        defer { music_audio_release(output) }
        precondition(session.takeOutput() == nil)
        var view = session.snapshot(after: nil)!
        precondition(!view.connected && view.queue.count() == 0)

        func waitFor(_ ready: (AppSnapshot) -> Bool) async {
            while !ready(view) {
                view = await session.nextSnapshot(after: view.revision)
                _ = controller.apply(view)
                if let error = view.error { fatalError(error) }
            }
        }

        // Measure 100 ms of real PCM. A source-time update alone cannot pass.
        func listen(from ms: UInt32, speed: UInt16, expectedHz: Int) async throws {
            var samples = [Float]()
            var left = [Float](repeating: 1, count: 480)
            var right = left
            for _ in 0..<500 {
                let wanted = min(480, 4800 - samples.count)
                let read = Int(music_audio_render(output, &left, &right, UInt32(wanted)))
                precondition(read <= wanted && left.prefix(wanted) == right.prefix(wanted))
                precondition(left[read..<wanted].allSatisfy { $0 == 0 })
                samples += left.prefix(read)
                if samples.count == 4800 { break }
                try await Task.sleep(nanoseconds: 10_000_000)
            }
            precondition(samples.count == 4800, "No playback at \(ms) ms")
            let cycles = zip(samples, samples.dropFirst()).filter { $0 <= 0 && $1 > 0 }.count
            precondition(abs(cycles * 10 - expectedHz) <= 20, "Wrong tone at \(ms) ms")
            precondition(abs(Int(session.positionMs()) - Int(ms) - Int(speed)) <= 2)
            await waitFor { $0.playing && !$0.buffering && $0.speed == speed }
            precondition(SystemPlayback(view)?.rate == Double(speed) / 100)
        }

        session.login(server: arguments[1], username: nil, secret: "fixture-key")
        await waitFor { $0.albums.count() == 1 && !$0.busy }
        session.send(action: .library(query: "Study"))
        await waitFor { $0.query == "Study" && !$0.busy }
        let first = view.results
        precondition(first.count() == 60 && view.moreSongs && !view.more)
        session.send(action: .moreSongs)
        await waitFor { !$0.moreSongs && !$0.busy }
        precondition(view.moreSongsError == nil && view.results.count() == 63)
        precondition(view.results.at(index: 62)?.id == "tone-63" && first.at(index: 60) == nil)
        precondition(view.albums.count() == 1 && view.queue.count() == 0)
        session.send(action: .library(query: ""))
        await waitFor { $0.query.isEmpty && !$0.busy && $0.results.count() == 0 }
        let album = view.albums.at(index: 0)!
        session.send(action: .album(id: album.id))
        await waitFor { $0.tracks.count() == 180 }
        let visible = view.tracks
        precondition(visible.at(index: 179)?.id == "tone-180" && visible.at(index: 180) == nil)
        // The server holds the first four cover replies until playback
        // starts. Release the rows we scrolled past while those slots are
        // busy. One visible row still needs a cover in that abandoned set.
        let indices: [UInt32] = [0, 1, 2, 3, 134, 178]
        let requests = indices.map { session.requestTrackArtwork(songs: visible, index: $0) }
        var passed = (4..<170).map { session.requestTrackArtwork(songs: visible, index: UInt32($0)) }
        passed.removeAll()
        session.send(action: .playTrack(visible: visible, index: 179))
        await waitFor { $0.playing && $0.queue.count() == 180 && $0.current == 179 }
        precondition(view.nowPlaying?.title == "Study 180")
        try await listen(from: 0, speed: 100, expectedHz: 440)

        await waitFor { state in
            indices.allSatisfy { state.tracks.at(index: $0)?.cover != nil }
                && state.nowPlaying?.cover != nil
        }
        withExtendedLifetime(requests) {}
        precondition(view.tracks.at(index: 5)?.cover == nil)
        precondition(visible.at(index: 134)?.cover == nil)
        let original = view.timelineRevision
        let beforeAdjustment = session.positionMs()
        // Connecting the second service must not restart the track or
        // confuse a healthy empty history with a failed local read.
        session.connectLidarr(server: arguments[1], key: "lidarr-fixture", root: "")
        await waitFor { $0.lidarrConnected }
        precondition(!view.requestsUnavailable && view.requests.count() == 0)
        session.send(action: .refreshRequests)
        session.send(action: .disconnectLidarr)
        await waitFor { !$0.lidarrConnected }
        precondition(view.playing && view.timelineRevision == original)
        precondition(!view.refreshingRequests && !view.requestsUnavailable)
        session.prepareAdjustment()
        precondition(session.positionMs() == beforeAdjustment)
        precondition(session.snapshot(after: nil)?.speed == 100)
        session.send(action: .speed(rate: 150))
        session.send(action: .remoteSeek(ms: 4100))
        await waitFor { $0.timelineRevision > original }
        try await listen(from: 4100, speed: 150, expectedHz: 780)
        precondition(view.durationMs == 6750 && SystemPlayback(view)?.duration == 6.75)
        precondition(visible.at(index: 179)?.duration == 6)
        let tail = view.timelineRevision
        session.send(action: .remoteSeek(ms: 6250))
        await waitFor { $0.timelineRevision > tail }
        try await listen(from: 6250, speed: 150, expectedHz: 1260)

        controller.disconnected()
        await waitFor { !$0.playing && $0.outputStops == 1 }
        let paused = view.timelineRevision
        session.send(action: .speed(rate: 50))
        session.send(action: .seek(ms: 2100, trackRevision: view.trackRevision))
        await waitFor { $0.timelineRevision > paused }
        precondition(!view.playing && session.positionMs() == 2100 && SystemPlayback(view)?.rate == 0)
        session.send(action: .play)
        await waitFor { $0.playing }
        try await listen(from: 2100, speed: 50, expectedHz: 330)

        session.send(action: .signOut)
        await waitFor { !$0.connected }
        precondition(view.nowPlaying == nil && view.queue.count() == 0 && view.durationMs == 0)
        let log = session.logSnapshot()
        let events = log.text()
        precondition(events == session.diagnostics())
        let jumps = log.matching(filter: "remote_requested_ms")
        precondition(jumps.count == 2 && jumps == log.matching(filter: "remote request"))
        precondition(log.at(index: jumps[0])?.value == "0:06.250")
        precondition(log.at(index: jumps[1])?.value == "0:04.100")
        precondition(log.at(index: UInt32.max) == nil)
        let changes = log.matching(filter: "Playback speed")
        precondition(changes.count == 2)
        precondition(log.at(index: changes[0])?.value == "0.50×")
        precondition(log.at(index: changes[0])?.service == "Audio")
        precondition(events.contains("remote_requested_ms") && events.contains("paused_at_ms"))
        precondition(events.components(separatedBy: "output_opening").count == 3)
        precondition(events.components(separatedBy: "output_ready").count == 3)
        precondition(events.contains("output_latency_ms") && events.contains("headphones_disconnected"))
        precondition(device.history.filter { $0 == "start" }.count == 2)
        for sensitive in ["fixture-key", "lidarr-fixture", "/local-fixture", "127.0.0.1", "Study 180", "tone-180"] {
            precondition(!events.contains(sensitive))
        }
    }
}
