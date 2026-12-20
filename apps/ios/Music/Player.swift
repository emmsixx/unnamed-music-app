import SwiftUI

struct MiniPlayer: View {
    @EnvironmentObject private var model: MusicModel
    let track: TrackView

    var body: some View {
        HStack(spacing: 8) {
            Button {
                model.showingPlayer = true
            } label: {
                HStack(spacing: 10) {
                    AlbumImage(path: track.cover).frame(width: 44)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(track.title).font(.subheadline.weight(.semibold)).lineLimit(1)
                        Text(track.artist).font(.caption).lineLimit(1).foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 0)
                    if model.state.speed != model.limits.normal {
                        Text(model.state.multiplier, format: .number.precision(.fractionLength(2)))
                            .font(.caption.monospacedDigit().weight(.semibold)).foregroundStyle(.tint)
                            .accessibilityLabel("Speed \(model.state.multiplier, specifier: "%.2f") times")
                    }
                }.contentShape(Rectangle())
            }
            .accessibilityHint("Show player, speed and queue")
            TransportButton(
                model.state.playing ? "Pause" : "Play",
                model.state.playing ? "pause.fill" : "play.fill", .toggle)
            TransportButton("Next", "forward.fill", .next)
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 12).padding(.vertical, 8)
        .background(.regularMaterial)
        .overlay(alignment: .top) { Divider() }
    }
}

private struct TransportButton: View {
    @EnvironmentObject private var model: MusicModel
    let label: String
    let symbol: String
    let action: Action
    let selected: Bool

    init(_ label: String, _ symbol: String, _ action: Action, selected: Bool = false) {
        self.label = label
        self.symbol = symbol
        self.action = action
        self.selected = selected
    }

    var body: some View {
        Button {
            model.send(action)
        } label: {
            Image(systemName: symbol).frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundColor(selected ? .accentColor : .primary)
        .accessibilityLabel(label)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

struct PlayerSheet: View {
    @EnvironmentObject private var model: MusicModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let view = model.state
        NavigationStack {
            ScrollView {
                if let track = view.nowPlaying {
                    VStack(spacing: 18) {
                        AlbumImage(path: track.cover).frame(maxWidth: 300)
                        VStack(spacing: 4) {
                            Text(track.title).font(.title2.bold())
                            Text(track.artist).font(.headline).foregroundStyle(.secondary)
                        }
                        .multilineTextAlignment(.center)
                        PlaybackPosition(track: track).id(view.current)
                        HStack(spacing: 0) {
                            TransportButton("Shuffle", "shuffle", .shuffle, selected: view.shuffled)
                            Spacer(minLength: 0)
                            TransportButton("Previous", "backward.fill", .previous)
                            Spacer(minLength: 0)
                            TransportButton(
                                view.playing ? "Pause" : "Play",
                                view.playing ? "pause.fill" : "play.fill", .toggle
                            ).font(.largeTitle)
                            Spacer(minLength: 0)
                            TransportButton("Next", "forward.fill", .next)
                            Spacer(minLength: 0)
                            TransportButton(
                                view.repeatMode == .one ? "Repeat one" : "Repeat",
                                view.repeatMode == .one ? "repeat.1" : "repeat", .repeat,
                                selected: view.repeatMode != .off)
                        }
                        .font(.title2)
                        SpeedControl()
                        Divider()
                        Text("Queue").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .padding(.horizontal, 24)
                    LazyVStack(spacing: 12) {
                        ForEach(0..<Int(view.queue.count()), id: \.self) { index in
                            IndexedSongRow(songs: view.queue, index: index, source: .queue(index))
                        }
                    }
                    .padding()
                }
            }
            .safeAreaInset(edge: .top, spacing: 0) { ErrorNotice() }
            .navigationTitle("Now playing").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
    }
}

private struct PlaybackPosition: View {
    @EnvironmentObject private var model: MusicModel
    @State private var draft: Double?
    let track: TrackView

    var body: some View {
        let end = max(1, Double(track.duration) * 1000)
        TimelineView(.animation(minimumInterval: 0.25, paused: !model.state.playing)) { _ in
            let elapsed = draft ?? min(end, Double(model.session.positionMs()))
            VStack(spacing: 2) {
                Slider(value: Binding(get: { elapsed }, set: { draft = $0 }), in: 0...end) { editing in
                    if !editing, let target = draft {
                        model.send(.seek(ms: UInt32(min(target, Double(UInt32.max)))))
                        draft = nil
                    }
                }
                .disabled(track.duration == 0)
                .accessibilityLabel("Playback position")
                .accessibilityValue(timeLabel(UInt32(elapsed / 1000)))
                HStack {
                    Text(timeLabel(UInt32(elapsed / 1000)))
                    Spacer()
                    if model.session.buffering() { Text("Buffering…") }
                    Spacer()
                    Text(timeLabel(track.duration))
                }
                .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
        }
    }
}

private struct SpeedControl: View {
    @EnvironmentObject private var model: MusicModel
    @State private var drag: Double?

    var body: some View {
        let limits = model.limits
        let value = drag ?? Double(model.state.speed)
        VStack(spacing: 6) {
            HStack {
                Text("Speed").font(.headline)
                Spacer()
                Text("\(value / 100, specifier: "%.2f")×").font(.headline.monospacedDigit())
                    .foregroundStyle(.tint)
            }
            Slider(
                value: Binding(
                    get: { value },
                    set: { next in
                        drag = next
                        model.send(.speed(rate: UInt16(next.rounded())))
                    }),
                in: Double(limits.minimum)...Double(limits.maximum), step: 1
            ) { editing in if !editing { drag = nil } }
            .accessibilityLabel("Playback speed")
            .accessibilityValue("\(value / 100, specifier: "%.2f") times")
            HStack {
                preset("HT", "Half Time", limits.half)
                preset("1×", "Normal speed", limits.normal)
                preset("DT", "Double Time", limits.double)
            }
            Text("Pitch follows speed.").font(.footnote).foregroundStyle(.secondary)
        }
    }

    private func preset(_ title: String, _ label: String, _ speed: UInt16) -> some View {
        let selected = model.state.speed == speed
        return Button {
            drag = nil
            model.send(.speed(rate: speed))
        } label: {
            Text(title).font(.headline).frame(maxWidth: .infinity, minHeight: 32)
        }
        .buttonStyle(.bordered)
        .tint(selected ? Color(uiColor: .systemRed) : .secondary)
        .accessibilityLabel(label)
        .accessibilityValue("\(Double(speed) / 100, specifier: "%.2f") times")
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
