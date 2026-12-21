import SwiftUI
import UIKit

struct MiniPlayer: View {
    @EnvironmentObject private var model: MusicModel
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @GestureState(resetTransaction: Transaction(animation: .easeOut(duration: 0.16)))
    private var swipeOffset: CGFloat = 0
    let track: TrackView

    private var changeTrack: some Gesture {
        DragGesture(minimumDistance: 12)
            .updating($swipeOffset) { drag, offset, _ in
                let dx = drag.translation.width
                offset = abs(dx) > abs(drag.translation.height) * 1.5
                    ? min(32, max(-32, dx * 0.5)) : 0
            }
            .onEnded { drag in
                let dx = drag.translation.width
                guard abs(dx) > abs(drag.translation.height) * 1.5 else { return }
                // A quick flick can finish short of a full cover width.
                let projected = drag.predictedEndTranslation.width
                let flick = abs(dx) >= 24 && abs(projected) >= 100 && projected.sign == dx.sign
                guard abs(dx) >= 44 || flick else { return }
                model.send(dx < 0 ? .next : .previousTrack)
            }
    }

    var body: some View {
        HStack(spacing: 8) {
            Button {
                model.showingPlayer = true
            } label: {
                HStack(spacing: 10) {
                    HStack(spacing: 10) {
                        AlbumImage(path: track.cover).frame(width: 44)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(track.title).font(.subheadline.weight(.semibold)).lineLimit(1)
                            Text(track.artist).font(.caption).lineLimit(1).foregroundStyle(.secondary)
                        }
                        Spacer(minLength: 0)
                    }
                    .offset(x: reduceMotion ? 0 : swipeOffset)
                    .clipped()
                    if model.state.speed != model.limits.normal {
                        Text(model.state.multiplier, format: .number.precision(.fractionLength(2)))
                            .font(.caption.monospacedDigit().weight(.semibold)).foregroundStyle(.tint)
                            .accessibilityLabel("Speed \(model.state.multiplier, specifier: "%.2f") times")
                    }
                }.contentShape(Rectangle())
            }
            .accessibilityHint("Show player, speed and queue")
            .accessibilityAction(named: "Previous track") { model.send(.previousTrack) }
            .accessibilityAction(named: "Next track") { model.send(.next) }
            TransportButton(
                model.state.playing ? "Pause" : "Play",
                model.state.playing ? "pause.fill" : "play.fill", .toggle)
            TransportButton("Next", "forward.fill", .next)
        }
        .buttonStyle(.plain)
        .padding(.vertical, 8)
        .contentShape(Rectangle())
        .highPriorityGesture(changeTrack)
        .padding(.horizontal, 12)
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
                        PlaybackPosition(track: track).id(track.id).id(view.current)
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
    @State private var preview: UInt32?
    let track: TrackView

    var body: some View {
        TimelineView(.animation(minimumInterval: 0.25, paused: !model.state.playing)) { _ in
            let position = model.session.positionMs()
            VStack(spacing: 2) {
                SeekBar(position: position, duration: track.duration, preview: $preview) { target in
                    model.send(.seek(ms: target))
                }
                .frame(height: 44)
                HStack {
                    Text(timeLabel(min(track.duration, (preview ?? position) / 1000)))
                    Spacer()
                    if model.session.buffering() { Text("Buffering…") }
                    Spacer()
                    Text(timeLabel(track.duration))
                }
                .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
        }
        .onDisappear { preview = nil }
    }
}

// UISlider delivers the final value for both direct touches and VoiceOver.
// Only the elapsed label previews a drag. The thumb follows the audio clock
// whenever UIKit is no longer tracking, even if a touch was cancelled.
private struct SeekBar: UIViewRepresentable {
    let position: UInt32
    let duration: UInt32
    @Binding var preview: UInt32?
    let seek: (UInt32) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UISlider {
        let slider = UISlider()
        let owner = context.coordinator
        slider.isContinuous = false
        slider.accessibilityLabel = "Playback position"
        slider.addTarget(owner, action: #selector(Coordinator.changed), for: .valueChanged)
        slider.addTarget(owner, action: #selector(Coordinator.dragged), for: [.touchDragInside, .touchDragOutside])
        slider.addTarget(owner, action: #selector(Coordinator.ended), for: [.touchCancel, .touchUpInside, .touchUpOutside])
        let tap = UITapGestureRecognizer(target: owner, action: #selector(Coordinator.tapped))
        tap.delegate = owner
        slider.addGestureRecognizer(tap)
        return slider
    }

    func updateUIView(_ slider: UISlider, context: Context) {
        context.coordinator.bar = self
        slider.isEnabled = duration > 0
        guard !slider.isTracking else { return }
        slider.maximumValue = max(1, Float(duration) * 1000)
        slider.value = min(slider.maximumValue, Float(position))
        slider.accessibilityValue = timeLabel(min(duration, position / 1000))
    }

    @MainActor
    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var bar: SeekBar
        init(_ bar: SeekBar) { self.bar = bar }

        private func milliseconds(_ slider: UISlider) -> UInt32 {
            UInt32(clamping: Int64(slider.value.rounded()))
        }

        @objc func dragged(_ slider: UISlider) { bar.preview = milliseconds(slider) }
        @objc func ended() { bar.preview = nil }
        @objc func changed(_ slider: UISlider) {
            bar.preview = nil
            bar.seek(milliseconds(slider))
        }

        func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            guard let slider = gesture.view as? UISlider, slider.isEnabled else { return false }
            let track = slider.trackRect(forBounds: slider.bounds)
            let thumb = slider.thumbRect(forBounds: slider.bounds, trackRect: track, value: slider.value)
            return !thumb.contains(touch.location(in: slider))
        }

        @objc func tapped(_ tap: UITapGestureRecognizer) {
            guard let slider = tap.view as? UISlider, slider.isEnabled else { return }
            let track = slider.trackRect(forBounds: slider.bounds)
            let start = slider.thumbRect(forBounds: slider.bounds, trackRect: track, value: 0).midX
            let end = slider.thumbRect(forBounds: slider.bounds, trackRect: track, value: slider.maximumValue).midX
            guard end != start else { return }
            let fraction = (tap.location(in: slider).x - start) / (end - start)
            slider.value = Float(min(1, max(0, fraction))) * slider.maximumValue
            changed(slider)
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
