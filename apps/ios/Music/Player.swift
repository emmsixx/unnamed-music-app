import SwiftUI
import UIKit

extension Animation {
    // The cover, metadata and current-song indicator change together.
    static let playbackChange = Animation.easeOut(duration: 0.16)
}

// The tab bar and its sheet share a single decoded cover. Expanding the
// player doesn't start a second load or briefly replace the art with a disc.
@MainActor
@Observable
final class PlayerArtwork {
    private(set) var image: UIImage?

    func load(_ path: String?) async {
        let next: UIImage?
        if let path {
            next = await AlbumImage.load(path)
        } else {
            next = nil
        }
        guard !Task.isCancelled else { return }
        image = next
    }
}

private struct PlayerCover: View {
    @Environment(PlayerArtwork.self) private var artwork
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let radius: CGFloat

    var body: some View {
        CoverTile(image: artwork.image, radius: radius)
            .animation(reduceMotion ? nil : .playbackChange, value: artwork.image)
    }
}

#if compiler(>=6.2.1)
@available(iOS 26.1, *)
struct PlayerAccessory: View {
    @Environment(\.tabViewBottomAccessoryPlacement) private var placement
    let track: TrackView
    let namespace: Namespace.ID

    var body: some View {
        MiniPlayer(track: track, source: placement == .inline ? .inline : .expanded, namespace: namespace)
    }
}
#endif

struct MiniPlayer: View {
    @Environment(MusicModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.layoutDirection) private var direction
    @State private var widths = CaptionWidths()
    @GestureState private var tracking = false
    @State private var swipe: PlayerSwipe?
    @State private var arrival: CGFloat = 0
    let track: TrackView
    let source: PlayerSource
    let namespace: Namespace.ID

    private var changeTrack: some Gesture {
        DragGesture(minimumDistance: 12)
            .updating($tracking) { drag, tracking, transaction in
                transaction.animation = nil
                if !tracking {
                    tracking = true
                    arrival = 0
                    swipe = PlayerSwipe(revision: model.state.trackRevision, translation: drag.translation)
                } else {
                    swipe = swipe?.moved(to: drag.translation)
                }
            }
            .onEnded { drag in
                // Keep the last drawn position until the selection changes.
                // Animating a GestureState reset while handing that position
                // to a second offset can double the travel for a frame.
                let view = model.state
                guard let action = swipe?.moved(to: drag.translation).action(
                    for: view.trackRevision, projected: drag.predictedEndTranslation.width
                ) else { settle(); return }
                let available = drag.translation.width < 0 ? view.canSkipNext : view.canSkipBack
                if !reduceMotion && available {
                    // A new title can be a single letter. Its first frame
                    // still has the outgoing song's text measurements.
                    let fromLeft = drag.translation.width > 0
                    let distance: CGFloat = fromLeft != (direction == .rightToLeft) ? CaptionWidths.inset : 24
                    arrival = fromLeft ? -distance : distance
                } else {
                    settle()
                }
                model.send(action)
            }
    }

    private func settle() {
        withAnimation(reduceMotion ? nil : .smooth(duration: 0.20)) {
            swipe = nil
            arrival = 0
        }
    }

    @ViewBuilder var body: some View {
        if #available(iOS 18.0, *), !reduceMotion {
            bar.matchedTransitionSource(id: source, in: namespace) { source in
                source.clipShape(.rect(cornerRadius: 24))
            }
        } else {
            bar
        }
    }

    private var bar: some View {
        let view = model.state
        return HStack(spacing: 0) {
            Button {
                model.playerSource = source
            } label: {
                HStack(spacing: 0) {
                    PlayerCover(radius: 5)
                        .frame(width: source.cover, height: source.cover)
                    songText(view)
                }
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .padding(.leading, source.leading)
                .frame(minHeight: 44).contentShape(Rectangle())
            }
            .accessibilityLabel("\(track.title), \(track.artist)")
            .accessibilityValue("Speed \(view.multiplier, specifier: "%.2f") times")
            .accessibilityHint("Show player, speed and queue")
            .accessibilityActions {
                if view.canSkipBack { Button("Previous track") { model.send(.previousTrack) } }
                if view.canSkipNext { Button("Next track") { model.send(.next) } }
            }
            TransportButton(view.playing ? "Pause" : "Play", view.playing ? "pause.fill" : "play.fill", .toggle)
                .font(.title3.weight(.semibold))
            TransportButton("Next", "forward.fill", .next)
                .font(.body.weight(.semibold))
                .disabled(!view.canSkipNext)
        }
        .padding(.trailing, source.trailing)
        .buttonStyle(.plain)
        .contentShape(Rectangle())
        // The zoom source stays mounted under the sheet. Expose just one
        // set of transport controls to VoiceOver while the player is open.
        .accessibilityElement(children: .contain)
        .accessibilityHidden(model.playerSource != nil)
        .allowsHitTesting(model.playerSource == nil)
        .highPriorityGesture(changeTrack)
        .task(id: tracking ? nil : swipe) {
            // Recover from system cancellation or a concurrent queue edit
            // that invalidated the skip. A new drag cancels this task.
            guard !tracking, swipe != nil else { return }
            do { try await Task.sleep(for: .milliseconds(220)) } catch { return }
            settle()
        }
    }

    @ViewBuilder private func songText(_ view: AppSnapshot) -> some View {
        let twoLines = source != .inline && typeSize <= .xxLarge
        let showSpeed = view.speed != model.limits.normal
        let artist = view.showBuffering ? "Buffering…" : track.artist
        let showsArtist = twoLines && !artist.isEmpty
        let caption = VStack(alignment: .leading, spacing: 0) {
            Text(track.title)
                .font(twoLines ? .caption.bold() : .subheadline.weight(.semibold))
                .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { widths.title = $0 }
            if showsArtist || (twoLines && showSpeed) {
                HStack(spacing: 4) {
                    if showsArtist {
                        Text(artist).foregroundStyle(.primary.opacity(0.88))
                            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { widths.artist = $0 }
                    }
                    if showSpeed {
                        if showsArtist { Text("·") }
                        Text("\(view.multiplier, specifier: "%.2f")×")
                            .monospacedDigit().fixedSize()
                    }
                }
                .font(.caption.weight(.medium))
            }
        }
        .lineLimit(1)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, CaptionWidths.inset)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { widths.bar = $0 }
        .contentTransition(.identity)

        if reduceMotion {
            caption
        } else {
            // There is exactly one caption. Replacing it with a pair of
            // simultaneous transitions superimposes two songs mid-swipe.
            let rtl = direction == .rightToLeft
            let offset: CGFloat = swipe.map { drag in
                let limit = widths.travel(for: drag.translation.width, showsArtist: showsArtist, rightToLeft: rtl)
                return drag.offset(for: view.trackRevision, reduceMotion: reduceMotion, limit: limit)
            } ?? 0
            caption
                .offset(x: offset)
                .keyframeAnimator(initialValue: 1.0, trigger: track.id) { [arrival] text, progress in
                    text.offset(x: arrival * CGFloat(1 - progress))
                        .opacity(PlayerGesture.opacity(offset: offset, arrival: progress))
                } keyframes: { _ in
                    MoveKeyframe(0.0)
                    LinearKeyframe(1.0, duration: 0.22, timingCurve: .easeOut)
                }
                .clipped()
        }
    }
}

private struct TransportButton: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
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
                .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
                .dynamicTypeSize(...DynamicTypeSize.xxLarge)
                .foregroundStyle(selected ? Color.music : .primary)
                .frame(width: size, height: size)
                .background {
                    if selected {
                        Circle().fill(Color.music.opacity(0.14)).padding(3)
                    }
                }
                .animation(reduceMotion ? nil : .playbackChange, value: selected)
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
                let inset: CGFloat = layout.sideBySide ? 8 : 16
                ScrollView {
                    if let track = model.state.nowPlaying {
                        player(track, layout: layout)
                            .frame(maxWidth: layout.sideBySide ? 840 : 460)
                            .frame(maxWidth: .infinity, minHeight: max(0, proxy.size.height - 2 * inset))
                            .padding(.horizontal, 20)
                            .padding(.vertical, inset)
                    }
                }
                .scrollBounceBehavior(.basedOnSize)
            }
            .navigationTitle("Now Playing").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close Player", systemImage: "chevron.down") { dismiss() }
                }
                ToolbarItem(placement: .primaryAction) { SleepMenu() }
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
            : AnyLayout(VStackLayout(spacing: 16))
        return stack {
            PlayerCover(radius: 12)
                .frame(width: layout.cover, height: layout.cover)
                .shadow(color: .black.opacity(view.playing ? 0.20 : 0.10), radius: 14, y: 8)
                .scaleEffect(view.playing || reduceMotion ? 1 : 0.90)
                .animation(reduceMotion ? nil : .smooth(duration: 0.35), value: view.playing)
            VStack(spacing: layout.sideBySide ? 8 : 16) {
                VStack(spacing: layout.sideBySide ? 0 : 4) {
                    HStack(spacing: 12) {
                        heading(track)
                        if let favorite = view.favorite {
                            favoriteButton(favorite, revision: view.trackRevision)
                                .font(.title2.weight(.semibold))
                                .frame(width: 44, height: 44)
                                .accessibilityIdentifier("nowPlaying.favorite")
                                .id(view.trackRevision)
                        }
                    }
                    PlaybackPosition(durationMs: view.durationMs, revision: view.trackRevision)
                        .id(view.trackRevision)
                }
                transport(view)
                playerActions(view)
            }
            .frame(maxWidth: .infinity)
        }
    }

    @ViewBuilder private func favoriteButton(_ favorite: Favorite, revision: UInt64) -> some View {
        switch favorite {
        case .ready(let selected):
            TransportButton(
                selected ? "Remove from favorites" : "Add to favorites",
                selected ? "heart.fill" : "heart",
                .setFavorite(trackRevision: revision, favorite: !selected), selected: selected)
        case .loading:
            ProgressView().accessibilityLabel("Checking favorites")
        case .saving(let wasFavorite):
            ProgressView().accessibilityLabel(wasFavorite ? "Removing from favorites" : "Adding to favorites")
        case .unavailable:
            TransportButton("Refresh favorite status", "arrow.clockwise", .refreshFavorite(trackRevision: revision))
                .accessibilityHint("Checks Navidrome without changing your favorites")
        }
    }

    private func heading(_ track: TrackView) -> some View {
        let artist = track.artist.isEmpty ? track.album : track.artist
        return ZStack(alignment: .leading) {
            // Size the block using the native fonts, keeping the actual title
            // and artist together when either needs only one line.
            if !typeSize.isAccessibilitySize {
                VStack(spacing: 3) {
                    Text(" ").font(.title2.bold())
                    Text(" ").font(.title3)
                }
                .lineLimit(2, reservesSpace: true)
                .hidden().accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 3) {
                Text(track.title).font(.title2.bold())
                if !artist.isEmpty {
                    Text(artist).font(.title3).foregroundStyle(Color.supportingText)
                }
            }
            .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentTransition(.opacity)
        .animation(reduceMotion ? nil : .playbackChange, value: track.id)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
        .accessibilityIdentifier("nowPlaying.song")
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
                .disabled(!view.canSkipNext)
                .accessibilityIdentifier("nowPlaying.next")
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

/// A clock time stays right however long the menu or the player is open.
private struct SleepMenu: View {
    @Environment(MusicModel.self) private var model

    private var status: String? {
        switch model.state.sleep {
        case nil: nil
        case .at(let ms):
            "Pauses at \(Date(timeIntervalSince1970: Double(ms) / 1000).formatted(date: .omitted, time: .shortened))"
        case .endOfSong: "Pauses after this song"
        case .endOfAlbum: "Pauses after this album"
        }
    }

    private func ending(_ timer: SleepTimer, _ start: Action) -> Binding<Bool> {
        Binding(get: { model.state.sleep == timer }, set: { model.send($0 ? start : .sleepOff) })
    }

    var body: some View {
        Menu {
            if let status {
                Section(status) {
                    Button("Turn Off", systemImage: "moon.zzz") { model.send(.sleepOff) }
                }
            }
            Section {
                ForEach(model.sleepMinutes, id: \.self) { minutes in
                    Button("\(minutes) Minutes") { model.send(.sleepAfter(minutes: minutes)) }
                }
            }
            Section {
                Toggle("End of Song", isOn: ending(.endOfSong, .sleepAfterSong))
                Toggle("End of Album", isOn: ending(.endOfAlbum, .sleepAfterAlbum))
            }
        } label: {
            Label("Sleep Timer", systemImage: status == nil ? "moon" : "moon.fill")
        }
        .menuOrder(.fixed)
        .tint(status == nil ? Color.primary : .music)
        .accessibilityValue(status ?? "Off")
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
                    if model.state.showBuffering { Text("Buffering…") }
                    Spacer()
                    if let remaining = time.remaining {
                        Text("−\(timeLabel(remaining))")
                            .accessibilityLabel("\(timeLabel(remaining)) remaining")
                    }
                }
                .font(.caption.monospacedDigit()).foregroundStyle(Color.supportingText)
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
            Text("Pitch follows speed.").font(.footnote).foregroundStyle(Color.supportingText)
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
