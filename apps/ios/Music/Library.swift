import ImageIO
import SwiftUI

// NSCache synchronizes its own lookups and insertions. The main actor can
// draw a retained thumbnail on the first frame when returning to a tab.
// Only the decoder creates images or touches the file cache.
private final class DecodedCovers: @unchecked Sendable {
    static let shared = DecodedCovers()

    private final class Entry {
        let image: UIImage
        let requestedPixels: Int

        init(_ image: UIImage, requestedPixels: Int) {
            self.image = image
            self.requestedPixels = requestedPixels
        }
    }

    private let images = NSCache<NSString, Entry>()

    private init() {
        images.totalCostLimit = 32 * 1024 * 1024
        images.countLimit = 160
    }

    // A library cover can immediately fill smaller rows in other tabs.
    // A small cached thumbnail can preview a larger request while it loads.
    // Keep just the highest requested resolution per file. A source can be
    // smaller than the requested size, even after a successful decode.
    func cached(at path: String, minimumPixels: Int = 0) -> UIImage? {
        guard let entry = images.object(forKey: path as NSString),
              entry.requestedPixels >= minimumPixels else { return nil }
        return entry.image
    }

    func store(_ image: UIImage, at path: String, pixels: Int, cost: Int) {
        images.setObject(Entry(image, requestedPixels: pixels), forKey: path as NSString, cost: cost)
    }
}

// A single off-main actor bounds simultaneous ImageIO decodes. Check the
// cache again here in case another visible row has just filled it.
private actor CoverDecoder {
    static let shared = CoverDecoder()

    func image(at path: String, maxPixelSize: Int) -> UIImage? {
        guard !Task.isCancelled else { return nil }
        if let cached = DecodedCovers.shared.cached(at: path, minimumPixels: maxPixelSize) { return cached }
        let url = URL(fileURLWithPath: path) as CFURL
        guard let source = CGImageSourceCreateWithURL(url, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
            kCGImageSourceShouldCacheImmediately: true,
        ]
        guard !Task.isCancelled,
              let thumbnail = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        else { return nil }
        guard !Task.isCancelled else { return nil }
        let image = UIImage(cgImage: thumbnail)
        DecodedCovers.shared.store(image, at: path, pixels: maxPixelSize, cost: thumbnail.bytesPerRow * thumbnail.height)
        return image
    }
}

struct AlbumImage: View {
    private struct Request: Equatable {
        let path: String
        let pixels: Int
    }

    let path: String?
    var maxPixelSize = 420
    var radius: CGFloat = 8
    @State private var loaded: (request: Request, image: UIImage?)?
    @State private var offscreen = false

    static func load(_ path: String, maxPixelSize: Int = 420) async -> UIImage? {
        // A cached Now Playing image needn't wait behind queued list decodes.
        if let cached = DecodedCovers.shared.cached(at: path, minimumPixels: maxPixelSize) { return cached }
        return await CoverDecoder.shared.image(at: path, maxPixelSize: maxPixelSize)
    }

    private func thumbnail(for request: Request?) -> UIImage? {
        guard !offscreen, let request else { return nil }
        if let loaded, loaded.request == request, let image = loaded.image { return image }
        return DecodedCovers.shared.cached(at: request.path)
    }

    var body: some View {
        let request = path.map { Request(path: $0, pixels: maxPixelSize) }
        // Use the disc for missing artwork or a failed decode. A file that
        // is still being decoded keeps its square without flashing the icon.
        CoverTile(image: thumbnail(for: request), radius: radius,
                  showPlaceholder: request == nil || loaded?.request == request)
            .onAppear { offscreen = false }
            .task(id: request) {
                guard !Task.isCancelled else { return }
                guard let request else {
                    loaded = nil
                    return
                }
                guard loaded?.request != request else { return }
                loaded = nil
                let next = await Self.load(request.path, maxPixelSize: request.pixels)
                guard !Task.isCancelled else { return }
                loaded = (request, next)
            }
            // Lazy containers can keep a row's state after it leaves the
            // screen. Let the shared cache decide how long to keep the image.
            .onDisappear {
                offscreen = true
                loaded = nil
            }
    }
}

struct CoverTile: View {
    let image: UIImage?
    let radius: CGFloat
    var showPlaceholder = true

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        Rectangle().fill(Color(uiColor: .secondarySystemFill))
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                if let image {
                    Image(uiImage: image).resizable().scaledToFill()
                        .contentTransition(.opacity)
                } else if showPlaceholder {
                    Image(systemName: "opticaldisc").font(.title2).foregroundStyle(.secondary)
                        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                }
            }
            .clipShape(shape)
            .overlay { shape.strokeBorder(.primary.opacity(0.08), lineWidth: 0.5) }
            .accessibilityHidden(true)
    }
}

// Each visible row holds its own request, even if several rows show the
// same cover. Rust owns coalescing and ignores abandoned queued requests.
private struct VisibleArtwork: ViewModifier {
    @Environment(MusicModel.self) private var model
    let start: (MusicSession) -> ArtworkRequest?
    @State private var request: ArtworkRequest?

    func body(content: Content) -> some View {
        content
            .task(id: model.state.artworkRevision) {
                guard !Task.isCancelled else { return }
                request = start(model.session)
            }
            .onDisappear { request = nil }
    }
}

extension View {
    func requestingArtwork(_ start: @escaping (MusicSession) -> ArtworkRequest?) -> some View {
        modifier(VisibleArtwork(start: start))
    }
}

/// Keep the lookup inside the lazy child. SwiftUI can count rows without
/// copying the entire album list across the bridge.
struct IndexedAlbum<Content: View>: View {
    let albums: AlbumList
    let index: Int
    @ViewBuilder let content: (ReleaseView) -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let album = albums.at(index: UInt32(index)) {
                content(album)
                    .requestingArtwork { session in
                        guard album.cover == nil else { return nil }
                        return session.requestAlbumArtwork(albums: albums, index: UInt32(index))
                    }
            }
        }
    }
}

struct LoadFailure: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    let message: String
    let retry: () -> Void

    var body: some View {
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 4))
            : AnyLayout(HStackLayout(spacing: 12))
        layout {
            Label(message, systemImage: "exclamationmark.circle")
                .font(.subheadline)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button("Retry", action: retry)
                .buttonStyle(.borderless)
                .frame(minWidth: 44, minHeight: 44)
        }
    }
}

struct LibraryView: View {
    @Environment(MusicModel.self) private var model
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var showSongs = false
    @State private var recentlyAdded = LibraryPosition()
    @State private var submittedSearch = false

    var body: some View {
        @Bindable var model = model
        let view = model.state
        let albumCount = Int(view.albums.count())
        let songCount = Int(view.results.count())
        let songsVisible = songCount > 0 && (showSongs || albumCount == 0)
        VStack(spacing: 0) {
            if songsVisible {
                List {
                    searchHeader(view, albums: albumCount, songs: songCount)
                        .listRowSeparator(.hidden)
                    ForEach(0..<songCount, id: \.self) { index in
                        IndexedSongRow(songs: view.results, index: index, source: .search)
                    }
                    if view.moreSongs {
                        nextPage("Load More Songs", error: view.moreSongsError, action: .moreSongs)
                    }
                }
                .listStyle(.plain)
                .id(view.query)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 16) {
                        searchHeader(view, albums: albumCount, songs: songCount)
                        if albumCount > 0 {
                            albumGrid(view.albums, count: albumCount)
                            if view.more {
                                nextPage("Load More Albums", error: view.moreError, action: .more)
                            }
                        } else if !view.libraryBusy && view.libraryError == nil {
                            if view.query.isEmpty {
                                ContentUnavailableView(
                                    "No Albums", systemImage: "square.stack",
                                    description: Text("Pull down to refresh your Navidrome library."))
                            } else {
                                ContentUnavailableView.search(text: view.query)
                            }
                        }
                    }
                    .padding(.horizontal).padding(.vertical, 12)
                }
                .scrollPosition(id: libraryPosition(count: albumCount), anchor: .top)
                .id(view.query)
            }
        }
        .scrollDismissesKeyboard(.interactively)
        .navigationTitle("Library")
        .searchable(
            text: $model.term, placement: .navigationBarDrawer(displayMode: .always),
            prompt: "Albums, artists and songs"
        )
        .onSubmit(of: .search) {
            submittedSearch = !model.term.isEmpty
            model.send(.library(query: model.term))
        }
        .onChange(of: view.query) { _, _ in showSongs = false }
        .onChange(of: albumCount) { _, count in
            if view.query.isEmpty { recentlyAdded.resized(count: count) }
        }
        .onChange(of: model.term) { _, value in
            // Clearing before Rust acknowledges Submit must still supersede
            // it. Clearing unsubmitted typing must leave loaded pages alone.
            if value.isEmpty && (submittedSearch || !view.query.isEmpty) {
                submittedSearch = false
                model.send(.library(query: ""))
            }
        }
        .refreshable {
            await model.refresh(.library(query: view.query)) { $0.libraryBusy }
        }
    }

    private func searchHeader(_ view: AppSnapshot, albums: Int, songs: Int) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if view.query.isEmpty {
                HStack(spacing: 10) {
                    Text("Recently Added").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                    if view.libraryBusy { ProgressView().accessibilityLabel("Updating library") }
                }
            } else {
                if albums > 0 && songs > 0 {
                    Picker("Search results", selection: $showSongs) {
                        Text(typeSize.isAccessibilitySize ? "Albums" : "Albums  \(albums)\(view.more ? "+" : "")")
                            .tag(false)
                        Text(typeSize.isAccessibilitySize ? "Songs" : "Songs  \(songs)\(view.moreSongs ? "+" : "")")
                            .tag(true)
                    }
                    .pickerStyle(.segmented)
                }
                HStack {
                    Button {
                        model.explore(view.query, byArtist: false)
                    } label: {
                        Label("Search in Discover", systemImage: "safari")
                            .font(.subheadline.weight(.medium))
                            .frame(minHeight: 44)
                    }
                    .buttonStyle(.borderless)
                    Spacer()
                    if view.libraryBusy { ProgressView().accessibilityLabel("Searching library") }
                }
            }
            if let message = view.libraryError {
                LoadFailure(message: message) { model.send(.library(query: view.query)) }
            }
        }
    }

    @ViewBuilder
    private func nextPage(_ title: String, error: String?, action: Action) -> some View {
        if let error {
            LoadFailure(message: error) { model.send(action) }.disabled(model.state.libraryBusy)
        } else {
            Button(model.state.libraryBusy ? "Loading…" : title) { model.send(action) }
                .frame(maxWidth: .infinity, minHeight: 44)
                .buttonStyle(.borderless)
                .disabled(model.state.libraryBusy)
        }
    }

    private func libraryPosition(count: Int) -> Binding<Int?> {
        guard model.state.query.isEmpty else { return .constant(nil) }
        return Binding(
            get: { recentlyAdded.target(count: count) },
            set: { if model.state.query.isEmpty { recentlyAdded.moved(to: $0) } }
        )
    }

    private func albumGrid(_ albums: AlbumList, count: Int) -> some View {
        LazyVGrid(
            columns: [
                GridItem(
                    .adaptive(minimum: typeSize.isAccessibilitySize ? 264 : 144, maximum: 280),
                    spacing: 16)
            ], alignment: .center, spacing: 20
        ) {
            ForEach(0..<count, id: \.self) { index in
                IndexedAlbum(albums: albums, index: index) { album in
                    let current = album.id == model.state.currentAlbumId
                    Button {
                        model.open(album.id)
                    } label: {
                        VStack(alignment: .leading, spacing: 3) {
                            AlbumImage(path: album.cover)
                                .overlay(alignment: .bottomLeading) {
                                    if current {
                                        Image(systemName: "waveform")
                                            .font(.subheadline.weight(.semibold)).dynamicTypeSize(...DynamicTypeSize.large)
                                            .foregroundStyle(.white)
                                            .frame(width: 30, height: 30)
                                            .background(.black.opacity(0.78), in: Circle())
                                            .padding(8)
                                    }
                                }
                                .padding(.bottom, 5)
                            Text(album.title).font(.body.weight(.medium))
                                .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
                            Text(album.artist).font(.subheadline).foregroundStyle(Color.supportingText)
                                .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("\(album.title), \(album.artist)")
                    .accessibilityAddTraits(current ? .isSelected : [])
                }
            }
        }
        .scrollTargetLayout()
    }
}

struct CollectionPlayButton: View {
    let label: LocalizedStringKey
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: "play.fill")
                Text("Play")
            }
            .font(.headline)
            .frame(minWidth: 112, minHeight: 26)
        }
        .musicPrimaryButton()
        .buttonBorderShape(.capsule)
        .accessibilityLabel(label)
        .frame(maxWidth: .infinity, alignment: .center)
    }
}

func collectionDuration(_ seconds: UInt64) -> String {
    if seconds < 600 { return timeLabel(UInt32(seconds)) }
    let total = seconds / 60 + (seconds % 60 >= 30 ? 1 : 0)
    let (hours, minutes) = (total / 60, total % 60)
    if hours == 0 { return "\(minutes) min" }
    return minutes == 0 ? "\(hours) hr" : "\(hours) hr \(minutes) min"
}

// Let the system animate the inline title into the navigation bar once
// the title below the cover has scrolled out of view.
private struct CollectionTitle: View {
    let title: String
    @Binding var collapsed: Bool

    var body: some View {
        let heading = Text(title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
        if #available(iOS 18.0, *) {
            heading.onScrollVisibilityChange(threshold: 0.5) { visible in
                collapsed = !visible
            }
        } else {
            heading.onAppear { collapsed = false }.onDisappear { collapsed = true }
        }
    }
}

struct CollectionHeader<Controls: View>: View {
    @Environment(MusicModel.self) private var model
    @Environment(\.verticalSizeClass) private var verticalSize
    let title: String
    let cover: String?
    let summary: String
    var artist: String?
    var readOnly = false
    @Binding var collapsed: Bool
    @ViewBuilder let controls: () -> Controls

    var body: some View {
        VStack(spacing: 16) {
            AlbumImage(path: cover, radius: 10)
                .frame(maxWidth: verticalSize == .compact ? 144 : 236)
                .shadow(color: .black.opacity(0.14), radius: 10, y: 5)
            VStack(spacing: 5) {
                CollectionTitle(title: title, collapsed: $collapsed)
                if let artist, !artist.isEmpty {
                    Button {
                        model.explore(artist)
                    } label: {
                        HStack(spacing: 4) {
                            Text(artist).font(.headline)
                            Image(systemName: "chevron.forward").font(.footnote.weight(.semibold))
                        }
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(artist)
                    .accessibilityHint("Find more releases by this artist")
                }
                if !summary.isEmpty {
                    Text(summary).font(.subheadline).foregroundStyle(Color.supportingText)
                }
                if readOnly {
                    Label("Read-Only", systemImage: "lock").font(.caption).foregroundStyle(Color.supportingText)
                }
            }
            .multilineTextAlignment(.center)
            controls()
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 12)
        .listRowSeparator(.hidden)
    }
}

struct AlbumDetail: View {
    @Environment(MusicModel.self) private var model
    @State private var collapsed = false
    @State private var outgoing: Page?
    let origin: MusicTab

    // The core closes a collection immediately. Keep only this destination's
    // display data until the navigation stack finishes removing its view.
    private struct Page {
        let album: ReleaseView
        let tracks: TrackList
        let duration: UInt64?
        let multipleDiscs: Bool
        let busy: Bool
        let error: String?
    }

    private func summary(_ page: Page) -> String {
        var parts: [String] = []
        if let year = page.album.year, year > 0 { parts.append(String(year)) }
        let count = page.tracks.count()
        if count > 0 {
            parts.append(count == 1 ? "1 track" : "\(count) tracks")
        }
        if let duration = page.duration { parts.append(collectionDuration(duration)) }
        return parts.joined(separator: " · ")
    }

    var body: some View {
        let view = model.state
        let live = model.showsAlbum(in: origin) ? view.detail.map {
            Page(album: $0, tracks: view.tracks, duration: view.albumDuration, multipleDiscs: view.multipleDiscs,
                 busy: view.albumBusy, error: view.albumError)
        } : nil
        let displayed = live ?? outgoing
        List {
            if let page = displayed {
                let album = page.album
                CollectionHeader(
                    title: album.title, cover: album.cover, summary: summary(page),
                    artist: album.artist, collapsed: $collapsed
                ) {
                    if page.tracks.count() > 0 {
                        CollectionPlayButton(label: "Play album") {
                            model.send(.playTrack(visible: page.tracks, index: 0))
                        }
                    } else if page.busy {
                        ProgressView().accessibilityLabel("Loading songs")
                    } else if let message = page.error {
                        LoadFailure(message: message) { model.send(.album(id: album.id)) }
                    } else {
                        Text("No tracks available").foregroundStyle(Color.supportingText)
                    }
                }
                ForEach(0..<Int(page.tracks.count()), id: \.self) { index in
                    IndexedSongRow(songs: page.tracks, index: index, source: .album(multipleDiscs: page.multipleDiscs))
                }
            }
        }
        .listStyle(.plain)
        .onChange(of: view.revision, initial: true) { _, _ in
            if let live { outgoing = live }
        }
        .allowsHitTesting(live != nil)
        .accessibilityHidden(live == nil)
        .navigationTitle(collapsed ? displayed?.album.title ?? "" : "")
        .navigationBarTitleDisplayMode(.inline)
    }
}

enum SongSource {
    case album(multipleDiscs: Bool)
    case search
    case queue
    case playlist(PlaylistView, current: UInt32?)
}

// Keep row lookup inside the lazy child. A long queue or playlist only
// needs to bridge the visible songs, even when speed or artwork changes.
struct IndexedSongRow: View {
    let songs: TrackList
    let index: Int
    let source: SongSource

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let track = songs.at(index: UInt32(index)) {
                SongRow(track: track, songs: songs, index: UInt32(index), source: source)
                    .id(track.id)
                    .requestingArtwork { session in
                        if case .album = source { return nil }
                        guard track.cover == nil else { return nil }
                        return session.requestTrackArtwork(songs: songs, index: UInt32(index))
                    }
            }
        }
        .listRowInsets(EdgeInsets(top: 10, leading: 16, bottom: 10, trailing: 8))
        .alignmentGuide(.listRowSeparatorLeading) { dimensions in
            if case .album = source { return dimensions[.leading] }
            return SongRow.coverSize + SongRow.textSpacing
        }
    }
}

struct SongRow: View {
    nonisolated static let coverSize: CGFloat = 48
    nonisolated static let textSpacing: CGFloat = 12

    @Environment(MusicModel.self) private var model
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var adding = false
    private struct Removal {
        let label: String
        let action: Action
    }

    @State private var removal: Removal?
    let track: TrackView
    let songs: TrackList
    let index: UInt32
    let source: SongSource

    private var subtitle: String {
        if track.artist.isEmpty { return track.album }
        switch source {
        case .album, .playlist: return track.artist
        case .search, .queue: return track.album.isEmpty ? track.artist : "\(track.artist) · \(track.album)"
        }
    }

    private var duration: some View {
        Text(timeLabel(track.duration)).font(.caption.monospacedDigit())
            .foregroundStyle(Color.supportingText).fixedSize()
    }

    private var songLabel: String {
        if case .playlist = source {
            return "song \(index + 1), “\(track.title)”"
        }
        return "“\(track.title)”"
    }

    private var current: Bool {
        switch source {
        case .queue: return index == model.state.current
        case .playlist(_, let playing): return index == playing
        case .album, .search: return model.state.nowPlaying?.id == track.id
        }
    }

    @ViewBuilder
    private var leadingContent: some View {
        if case .album(let multi) = source {
            let width: CGFloat = multi ? 46 : 28
            let number = track.number.flatMap { $0 > 0 ? $0 : nil } ?? (index + 1)
            let disc = max(1, track.disc ?? 1)
            let label = multi ? "Disc \(disc), track \(number)" : "Track \(number)"
            // Let the actual number keep its width when the waveform
            // replaces it, including multi-disc numbers at larger sizes.
            Text(multi ? String(format: "%u–%02u", disc, number) : String(number))
                .font(.subheadline).foregroundStyle(Color.supportingText)
                .monospacedDigit().fixedSize().frame(minWidth: width)
                .opacity(current ? 0 : 1)
                .overlay {
                    if current {
                        Image(systemName: "waveform").font(.subheadline)
                            .foregroundStyle(.tint).accessibilityHidden(true)
                    }
                }
                .accessibilityLabel(current ? "Current track, \(label)" : label)
        } else {
            AlbumImage(path: track.cover, maxPixelSize: 144)
                .frame(width: Self.coverSize, height: Self.coverSize)
                .overlay {
                    if current {
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .fill(.black.opacity(0.52))
                            .overlay {
                                Image(systemName: "waveform").font(.title3.weight(.semibold))
                                    .foregroundStyle(.white).accessibilityLabel("Current track")
                            }
                    }
                }
        }
    }

    var body: some View {
        HStack(spacing: 8) {
            Button {
                switch source {
                case .queue: model.send(.playQueue(visible: songs, index: index))
                case .playlist: model.send(.playPlaylist(visible: songs, index: index))
                case .album, .search: model.send(.playTrack(visible: songs, index: index))
                }
            } label: {
                HStack(spacing: Self.textSpacing) {
                    leadingContent
                    VStack(alignment: .leading, spacing: 3) {
                        Text(track.title).font(.body.weight(.medium))
                            .foregroundStyle(current ? Color.music : .primary)
                            .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                        if !subtitle.isEmpty {
                            Text(subtitle).font(.subheadline).foregroundStyle(Color.supportingText)
                                .lineLimit(typeSize.isAccessibilitySize ? 2 : 1)
                        }
                        if typeSize.isAccessibilitySize { duration }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if !typeSize.isAccessibilitySize { duration }
                }
                .frame(minHeight: 44).contentShape(Rectangle())
                .animation(reduceMotion ? nil : .playbackChange, value: current)
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(current ? .isSelected : [])
            .contextMenu { songActions }
            Menu {
                songActions
            } label: {
                Image(systemName: "ellipsis").font(.body.weight(.semibold))
                    .frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Actions for \(songLabel)")
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            if case .playlist(let playlist, _) = source, !playlist.readOnly {
                // Never let List infer a deletion. Only the confirmed server
                // response can replace the row or its position.
                Button("Remove", systemImage: "minus.circle") { confirmRemoval(from: playlist) }
                    .tint(.red)
                    .disabled(model.state.playlists.saving || model.state.playlists.loading)
            }
            if case .queue = source {
                addToPlaylist
            } else {
                addToQueue
            }
        }
        .sheet(isPresented: $adding) {
            PlaylistPicker(track: track)
        }
        .confirmationDialog(
            "Remove \(removal?.label ?? songLabel) from this playlist?",
            isPresented: Binding(get: { removal != nil }, set: { if !$0 { removal = nil } }),
            titleVisibility: .visible, presenting: removal
        ) { target in
            Button("Remove from Playlist", role: .destructive) {
                model.send(target.action)
            }
            .accessibilityLabel("Confirm removal of \(target.label) from playlist")
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("The song stays in your library and queue.")
        }
    }

    private var addToQueue: some View {
        Button("Add to Queue", systemImage: "text.append") {
            model.send(.enqueue(visible: songs, index: index))
        }
    }

    private var addToPlaylist: some View {
        Button("Add to Playlist", systemImage: "text.badge.plus") { adding = true }
            .disabled(model.state.playlists.saving)
    }

    @ViewBuilder private var songActions: some View {
        switch source {
        case .queue: EmptyView()
        default: addToQueue
        }
        addToPlaylist
        if case .playlist(let playlist, _) = source, !playlist.readOnly {
            Button(role: .destructive) {
                confirmRemoval(from: playlist)
            } label: {
                Label("Remove from Playlist", systemImage: "minus.circle")
            }
            .accessibilityLabel("Remove \(songLabel) from playlist")
            .disabled(model.state.playlists.saving || model.state.playlists.loading)
        }
    }

    private func confirmRemoval(from playlist: PlaylistView) {
        removal = Removal(
            label: songLabel,
            action: .removeFromPlaylist(id: playlist.id, index: index, track: track.id, visible: songs)
        )
    }
}

func timeLabel(_ seconds: UInt32) -> String {
    String(format: "%u:%02u", seconds / 60, seconds % 60)
}
