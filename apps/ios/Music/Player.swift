import SwiftUI
import UIKit

struct MiniPlayer: View {
    @Environment(MusicModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var typeSize
    @GestureState(resetTransaction: Transaction(animation: .easeOut(duration: 0.16)))
    private var swipeOffset: CGFloat = 0
    let track: TrackView

    private var changeTrack: some Gesture {
        DragGesture(minimumDistance: 12)
            .updating($swipeOffset) { drag, offset, _ in
                offset = reduceMotion ? 0 : PlayerGesture.offset(drag.translation)
            }
            .onEnded { drag in
                if let action = PlayerGesture.changeTrack(
                    drag.translation, projected: drag.predictedEndTranslation.width
                ) {
                    model.send(action)
                }
            }
    }

    var body: some View {
        HStack(spacing: 8) {
            Button {
                model.showingPlayer = true
            } label: {
                HStack(spacing: 10) {
                    HStack(spacing: 10) {
                        AlbumImage(path: track.cover, maxPixelSize: 144).frame(width: 44, height: 44)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(track.title).font(.subheadline.weight(.semibold))
                                .lineLimit(typeSize.isAccessibilitySize ? 2 : 1)
                            if model.state.buffering {
                                Text("Buffering…").font(.caption).lineLimit(1).foregroundStyle(.secondary)
                            } else if !track.artist.isEmpty {
                                Text(track.artist).font(.caption).lineLimit(1).foregroundStyle(.secondary)
                            }
                        }
                        Spacer(minLength: 0)
                    }
                    .offset(x: reduceMotion ? 0 : swipeOffset)
                    .clipped()
                    if model.state.speed != model.limits.normal && !typeSize.isAccessibilitySize {
                        Text("\(model.state.multiplier, specifier: "%.2f")×")
                            .font(.caption.monospacedDigit().weight(.semibold)).foregroundStyle(.tint)
                            .fixedSize()
                    }
                }.contentShape(Rectangle())
            }
            .accessibilityLabel("\(track.title), \(track.artist)")
            .accessibilityValue("Speed \(model.state.multiplier, specifier: "%.2f") times")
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
        .padding(.horizontal, 16)
        .background(.regularMaterial)
        .overlay(alignment: .top) { Divider() }
    }
}

private struct TransportButton: View {
    @Environment(MusicModel.self) private var model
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
            Image(systemName: symbol)
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundColor(selected ? .accentColor : .primary)
        .accessibilityLabel(label)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

struct PlayerSheet: View {
    @Environment(MusicModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        NavigationStack {
            GeometryReader { proxy in
                let layout = PlayerLayout(size: proxy.size, accessibility: typeSize.isAccessibilitySize)
                ScrollView {
                    if let track = model.state.nowPlaying {
                        let view = model.state
                        VStack(spacing: 24) {
                            header(track, view, layout)
                            SpeedControl()
                            queue(view)
                        }
                        .frame(maxWidth: 610)
                        .frame(maxWidth: .infinity)
                        .padding(.horizontal, 20)
                        .padding(.top, 8).padding(.bottom, 20)
                    }
                }
            }
            .safeAreaInset(edge: .top, spacing: 0) { ErrorNotice() }
            .navigationTitle("Now playing").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
    }

    private func header(_ track: TrackView, _ view: AppSnapshot, _ layout: PlayerLayout) -> some View {
        let stack = layout.sideBySide
            ? AnyLayout(HStackLayout(spacing: 28))
            : AnyLayout(VStackLayout(spacing: 20))
        return stack {
            AlbumImage(path: track.cover, radius: 14)
                .frame(width: layout.cover, height: layout.cover)
                .shadow(color: .black.opacity(0.16), radius: 12, y: 6)
            VStack(spacing: 12) {
                VStack(spacing: 4) {
                    Text(track.title).font(.title2.bold())
                    Text(track.artist.isEmpty ? track.album : track.artist)
                        .font(.headline).foregroundStyle(.secondary)
                }
                .multilineTextAlignment(.center)
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isHeader)
                PlaybackPosition(track: track, durationMs: view.durationMs, revision: view.trackRevision)
                    .id(view.trackRevision)
                FullTransport()
            }
            .frame(maxWidth: .infinity)
        }
    }

    private func queue(_ view: AppSnapshot) -> some View {
        let count = Int(view.queue.count())
        return LazyVStack(alignment: .leading, spacing: 0) {
            Divider().padding(.bottom, 18)
            HStack(alignment: .firstTextBaseline) {
                Text("Queue").font(.title2.bold())
                Spacer()
                if let current = view.current {
                    Text("\(Int(current) + 1) of \(count)")
                        .font(.subheadline.monospacedDigit()).foregroundStyle(.secondary)
                }
            }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isHeader)
            .padding(.bottom, 6)
            ForEach(0..<count, id: \.self) { index in
                IndexedSongRow(songs: view.queue, index: index, source: .queue)
                    .padding(.vertical, 10)
                    .overlay(alignment: .bottom) {
                        if index + 1 < count {
                            Divider().padding(.leading, SongRow.coverSize + SongRow.textSpacing)
                        }
                    }
            }
        }
    }
}

private struct FullTransport: View {
    @Environment(MusicModel.self) private var model

    var body: some View {
        let view = model.state
        HStack(spacing: 0) {
            TransportButton("Shuffle", "shuffle", .shuffle, selected: view.shuffled)
                .font(.body.weight(.semibold))
            Spacer(minLength: 0)
            TransportButton("Previous", "backward.fill", .previous)
            Spacer(minLength: 0)
            Button {
                model.send(.toggle)
            } label: {
                Image(systemName: view.playing ? "pause.fill" : "play.fill")
                    .font(.system(size: 25, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(width: 60, height: 60)
                    .background(.tint, in: Circle())
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(view.playing ? "Pause" : "Play")
            Spacer(minLength: 0)
            TransportButton("Next", "forward.fill", .next)
            Spacer(minLength: 0)
            TransportButton(
                view.repeatMode == .one ? "Repeat one" : "Repeat",
                view.repeatMode == .one ? "repeat.1" : "repeat", .repeat,
                selected: view.repeatMode != .off)
                .font(.body.weight(.semibold))
                .accessibilityValue(view.repeatMode == .off ? "Off" : view.repeatMode == .one ? "One" : "All")
        }
        .font(.title2)
        .frame(maxWidth: 440)
    }
}

private struct PlaybackPosition: View {
    @Environment(MusicModel.self) private var model
    @State private var preview: UInt32?
    let track: TrackView
    let durationMs: UInt32
    let revision: UInt64

    var body: some View {
        TimelineView(.animation(
            minimumInterval: 0.25, paused: !model.state.playing || model.state.buffering
        )) { _ in
            let position = model.session.positionMs()
            VStack(spacing: 2) {
                SeekBar(position: position, durationMs: durationMs, preview: $preview) { target in
                    model.send(.seek(ms: target, trackRevision: revision))
                }
                .frame(height: 44)
                HStack {
                    Text(timeLabel(min(track.duration, (preview ?? position) / 1000)))
                    Spacer()
                    if model.state.buffering { Text("Buffering…") }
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
    let durationMs: UInt32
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
        slider.isEnabled = durationMs > 0
        guard !slider.isTracking else { return }
        slider.maximumValue = max(1, Float(durationMs))
        slider.value = min(slider.maximumValue, Float(position))
        slider.accessibilityValue = timeLabel(min(durationMs, position) / 1000)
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
            guard let fraction = PlayerGesture.fraction(
                at: tap.location(in: slider).x, start: start, end: end
            ) else { return }
            slider.value = fraction * slider.maximumValue
            changed(slider)
        }
    }
}

private struct SpeedControl: View {
    @Environment(MusicModel.self) private var model
    @State private var drag: Double?

    var body: some View {
        let limits = model.limits
        let value = drag ?? Double(model.state.speed)
        VStack(spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Speed").font(.headline)
                    Text("Pitch follows speed.").font(.footnote).foregroundStyle(.secondary)
                }
                Spacer()
                Text("\(value / 100, specifier: "%.2f")×")
                    .font(.title3.monospacedDigit().weight(.semibold))
                    .foregroundStyle(.tint).fixedSize()
            }
            Slider(
                value: Binding(
                    get: { drag ?? Double(model.state.speed) },
                    set: { next in
                        let rate = next.rounded()
                        guard rate != (drag ?? Double(model.state.speed)) else { return }
                        // VoiceOver also uses this binding, without beginning a drag.
                        if drag != nil { drag = rate }
                        model.send(.speed(rate: UInt16(rate)))
                    }),
                in: Double(limits.minimum)...Double(limits.maximum), step: 1
            ) { editing in
                if editing { prepareAdjustment() }
                drag = editing ? Double(model.state.speed) : nil
            }
            .accessibilityLabel("Playback speed")
            .accessibilityValue("\(value / 100, specifier: "%.2f") times")
            .frame(minHeight: 44)
            HStack {
                preset("HT", "Half Time", limits.half)
                preset("1×", "Normal speed", limits.normal)
                preset("DT", "Double Time", limits.double)
            }
        }
        .onAppear(perform: prepareAdjustment)
        .onDisappear { drag = nil }
    }

    private func prepareAdjustment() {
        if model.state.playing { model.session.prepareAdjustment() }
    }

    private func preset(_ title: String, _ label: String, _ speed: UInt16) -> some View {
        let selected = (drag ?? Double(model.state.speed)) == Double(speed)
        return Button {
            drag = nil
            if !selected { model.send(.speed(rate: speed)) }
        } label: {
            Text(title).font(.headline).frame(maxWidth: .infinity, minHeight: 32)
        }
        .buttonStyle(.bordered)
        .tint(selected ? Color(uiColor: .systemRed) : Color.secondary)
        .accessibilityLabel(label)
        .accessibilityValue("\(Double(speed) / 100, specifier: "%.2f") times")
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
