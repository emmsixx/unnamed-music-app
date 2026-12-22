import SwiftUI
import UIKit

#if compiler(>=6.2.1)
@available(iOS 26.1, *)
struct PlayerAccessory: View {
    @Environment(\.tabViewBottomAccessoryPlacement) private var placement
    let track: TrackView

    var body: some View {
        MiniPlayer(track: track, inline: placement == .inline)
    }
}
#endif

struct MiniPlayer: View {
    @Environment(MusicModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var typeSize
    @GestureState(resetTransaction: Transaction(animation: .easeOut(duration: 0.16)))
    private var swipeOffset: CGFloat = 0
    let track: TrackView
    var inline = false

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
        let view = model.state
        HStack(spacing: 0) {
            Button {
                model.showingPlayer = true
            } label: {
                HStack(spacing: 8) {
                    HStack(spacing: 10) {
                        AlbumImage(path: track.cover, maxPixelSize: 144, radius: 6)
                            .frame(width: inline ? 32 : 38, height: inline ? 32 : 38)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(track.title).font(.subheadline.weight(.semibold)).foregroundStyle(.primary)
                                .lineLimit(1)
                            if !inline && !typeSize.isAccessibilitySize {
                                if view.buffering || !track.artist.isEmpty {
                                    // The tab accessory floats over artwork. Keep the
                                    // smaller line legible on a translucent background.
                                    Text(view.buffering ? "Buffering…" : track.artist)
                                        .font(.caption.weight(.medium))
                                        .foregroundStyle(.primary.opacity(0.8))
                                }
                            }
                        }
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .offset(x: reduceMotion ? 0 : swipeOffset)
                    .clipped()
                    if view.speed != model.limits.normal && !inline && typeSize <= .large {
                        Text("\(view.multiplier, specifier: "%.2f")×")
                            .font(.caption.monospacedDigit().bold()).foregroundStyle(.primary)
                            .fixedSize()
                    }
                }
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .frame(minHeight: 44).contentShape(Rectangle())
            }
            .accessibilityLabel("\(track.title), \(track.artist)")
            .accessibilityValue("Speed \(view.multiplier, specifier: "%.2f") times")
            .accessibilityHint("Show player, speed and queue")
            .accessibilityAction(named: "Previous track") { model.send(.previousTrack) }
            .accessibilityAction(named: "Next track") { model.send(.next) }
            TransportButton(view.playing ? "Pause" : "Play", view.playing ? "pause.fill" : "play.fill", .toggle)
            TransportButton("Next", "forward.fill", .next)
        }
        .font(.title3)
        .buttonStyle(.plain)
        .contentShape(Rectangle())
        .highPriorityGesture(changeTrack)
    }
}

private struct TransportButton: View {
    @Environment(MusicModel.self) private var model
    let label: String
    let symbol: String
    let action: Action
    let selected: Bool
    let size: CGFloat

    init(_ label: String, _ symbol: String, _ action: Action, selected: Bool = false, size: CGFloat = 44) {
        self.label = label
        self.symbol = symbol
        self.action = action
        self.selected = selected
        self.size = size
    }

    var body: some View {
        Button {
            model.send(action)
        } label: {
            Image(systemName: symbol)
                .dynamicTypeSize(...DynamicTypeSize.xxLarge)
                .foregroundStyle(selected ? Color.music : .primary)
                .frame(width: size, height: size)
                .background {
                    if selected {
                        Circle().fill(Color.music.opacity(0.14)).padding(3)
                    }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

struct PlayerSheet: View {
    @Environment(MusicModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var showingSpeed = false
    @ScaledMetric(relativeTo: .largeTitle) private var playSize: CGFloat = 46

    var body: some View {
        NavigationStack {
            GeometryReader { proxy in
                let layout = PlayerLayout(size: proxy.size, accessibility: typeSize.isAccessibilitySize)
                ScrollView {
                    if let track = model.state.nowPlaying {
                        player(track, layout: layout)
                            .frame(maxWidth: layout.sideBySide ? 840 : 460)
                            .frame(maxWidth: .infinity, minHeight: max(0, proxy.size.height - 32))
                            .padding(.horizontal, 20)
                            .padding(.vertical, 16)
                    }
                }
                .scrollBounceBehavior(.basedOnSize)
            }
            .navigationTitle("Now Playing").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close Player", systemImage: "chevron.down") { dismiss() }
                }
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { ErrorNotice() }
        .sheet(isPresented: $showingSpeed) {
            SpeedControl()
                .presentationDetents(typeSize >= .xxLarge ? [.large] : [.height(348), .large])
                .presentationDragIndicator(.visible)
        }
    }

    private func player(_ track: TrackView, layout: PlayerLayout) -> some View {
        let view = model.state
        let stack = layout.sideBySide
            ? AnyLayout(HStackLayout(spacing: 28))
            : AnyLayout(VStackLayout(spacing: 28))
        return stack {
            AlbumImage(path: track.cover, radius: 12)
                .frame(width: layout.cover, height: layout.cover)
                .shadow(color: .black.opacity(view.playing ? 0.20 : 0.10), radius: 14, y: 8)
                .scaleEffect(view.playing || reduceMotion ? 1 : 0.90)
                .animation(reduceMotion ? nil : .smooth(duration: 0.35), value: view.playing)
            VStack(spacing: 16) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(track.title).font(.title2.bold())
                        .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                    let artist = track.artist.isEmpty ? track.album : track.artist
                    if !artist.isEmpty {
                        Text(artist).font(.title3).foregroundStyle(.secondary)
                            .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isHeader)
                PlaybackPosition(durationMs: view.durationMs, revision: view.trackRevision)
                    .id(view.trackRevision)
                transport(view)
                playerActions(view)
            }
            .frame(maxWidth: .infinity)
        }
    }

    private func transport(_ view: AppSnapshot) -> some View {
        HStack(spacing: 0) {
            TransportButton("Shuffle", "shuffle", .shuffle, selected: view.shuffled)
                .font(.body.weight(.semibold))
            Spacer(minLength: 0)
            TransportButton("Previous", "backward.fill", .previous)
            Spacer(minLength: 0)
            TransportButton(view.playing ? "Pause" : "Play",
                            view.playing ? "pause.fill" : "play.fill", .toggle, size: 68)
                .font(.system(size: min(playSize, 54), weight: .semibold))
                .accessibilityIdentifier("nowPlaying.playPause")
            Spacer(minLength: 0)
            TransportButton("Next", "forward.fill", .next)
            Spacer(minLength: 0)
            TransportButton(
                "Repeat", view.repeatMode == .one ? "repeat.1" : "repeat", .repeat,
                selected: view.repeatMode != .off)
                .font(.body.weight(.semibold))
                .accessibilityValue(view.repeatMode == .off ? "Off" : view.repeatMode == .one ? "One" : "All")
        }
        .font(.title)
        .frame(maxWidth: 420)
    }

    private func playerActions(_ view: AppSnapshot) -> some View {
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(spacing: 12))
            : AnyLayout(HStackLayout(spacing: 12))
        return layout {
            Button {
                showingSpeed = true
            } label: {
                Label("\(view.multiplier, specifier: "%.2f")×", systemImage: "speedometer")
                    .monospacedDigit().frame(maxWidth: .infinity, minHeight: 26)
            }
            .accessibilityLabel("Playback speed")
            .accessibilityValue("\(view.multiplier, specifier: "%.2f") times")
            .tint(view.speed == model.limits.normal ? Color.primary : .music)
            NavigationLink {
                QueueView()
            } label: {
                Label("Queue", systemImage: "list.bullet")
                    .frame(maxWidth: .infinity, minHeight: 26)
            }
            .tint(.primary)
        }
        .font(.subheadline.weight(.semibold))
        .buttonStyle(.bordered).buttonBorderShape(.capsule).controlSize(.large)
    }
}

private struct QueueView: View {
    @Environment(MusicModel.self) private var model

    var body: some View {
        let view = model.state
        let count = Int(view.queue.count())
        ScrollViewReader { reader in
            List {
                Section {
                    ForEach(0..<count, id: \.self) { index in
                        IndexedSongRow(songs: view.queue, index: index, source: .queue)
                    }
                } header: {
                    if let current = view.current {
                        Text("\(Int(current) + 1) of \(count)").monospacedDigit()
                    }
                }
            }
            .listStyle(.plain)
            .onAppear {
                // Identify the occurrence, including duplicates. Don't pull
                // the list away from the user when playback advances.
                if let current = view.current {
                    reader.scrollTo(Int(current), anchor: .center)
                }
            }
        }
        .navigationTitle("Queue").navigationBarTitleDisplayMode(.inline)
    }
}

private struct PlaybackPosition: View {
    @Environment(MusicModel.self) private var model
    @State private var preview: UInt32?
    let durationMs: UInt32
    let revision: UInt64

    var body: some View {
        TimelineView(.animation(
            minimumInterval: 0.25, paused: !model.state.playing || model.state.buffering
        )) { _ in
            let position = model.session.positionMs()
            let time = PlayerTime(position: preview ?? position, duration: durationMs)
            VStack(spacing: 0) {
                SeekBar(position: position, durationMs: durationMs, preview: $preview) { target in
                    model.send(.seek(ms: target, trackRevision: revision))
                }
                .frame(height: 44)
                HStack {
                    Text(timeLabel(time.elapsed))
                    Spacer()
                    if model.state.buffering { Text("Buffering…") }
                    Spacer()
                    if let remaining = time.remaining {
                        Text("−\(timeLabel(remaining))")
                            .accessibilityLabel("\(timeLabel(remaining)) remaining")
                    }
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
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var drag: Double?

    var body: some View {
        NavigationStack {
            ScrollView {
                controls.padding(.horizontal, 20).padding(.vertical)
            }
            .scrollBounceBehavior(.basedOnSize)
            .navigationTitle("Playback Speed").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
        .onAppear(perform: prepareAdjustment)
        .onDisappear { drag = nil }
    }

    private var controls: some View {
        let limits = model.limits
        let value = drag ?? Double(model.state.speed)
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(spacing: 12))
            : AnyLayout(HStackLayout(spacing: 8))
        return VStack(spacing: 16) {
            Text("\(value / 100, specifier: "%.2f")×")
                .font(.largeTitle.monospacedDigit().bold())
                .accessibilityHidden(true)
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
            layout {
                preset("HT", "Half Time", limits.half)
                preset("1×", "Normal speed", limits.normal)
                preset("DT", "Double Time", limits.double)
            }
            Text("Pitch follows speed.").font(.footnote).foregroundStyle(.secondary)
        }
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
            HStack(spacing: 5) {
                if selected { Image(systemName: "checkmark").imageScale(.small) }
                Text(title)
            }
            .font(.headline).frame(maxWidth: .infinity, minHeight: 30)
        }
        .buttonStyle(.bordered)
        .tint(selected ? Color.music : Color.primary)
        .accessibilityLabel(label)
        .accessibilityValue("\(Double(speed) / 100, specifier: "%.2f") times")
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
