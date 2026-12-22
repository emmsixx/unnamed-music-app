import ImageIO
import SwiftUI

// Rust owns the file cache. Share decoded thumbnails with other visible rows
// and Now Playing. One off-main actor also bounds simultaneous image decodes.
private actor CoverDecoder {
    static let shared = CoverDecoder()
    private let images = NSCache<NSString, UIImage>()

    init() {
        images.totalCostLimit = 32 * 1024 * 1024
        images.countLimit = 160
    }

    func image(at path: String, maxPixelSize: Int) -> UIImage? {
        guard !Task.isCancelled else { return nil }
        let key = "\(maxPixelSize):\(path)" as NSString
        if let cached = images.object(forKey: key) { return cached }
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
        images.setObject(image, forKey: key, cost: thumbnail.bytesPerRow * thumbnail.height)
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
    @State private var loaded: (request: Request, image: UIImage)?

    nonisolated static func load(_ path: String, maxPixelSize: Int = 420) async -> UIImage? {
        await CoverDecoder.shared.image(at: path, maxPixelSize: maxPixelSize)
    }

    var body: some View {
        let request = path.map { Request(path: $0, pixels: maxPixelSize) }
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        Rectangle().fill(Color(uiColor: .secondarySystemFill))
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                if let loaded, loaded.request == request {
                    Image(uiImage: loaded.image).resizable().scaledToFill()
                } else {
                    Image(systemName: "opticaldisc").font(.title2).foregroundStyle(.secondary)
                        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                }
            }
            .clipShape(shape)
            .overlay { shape.strokeBorder(.primary.opacity(0.08), lineWidth: 0.5) }
            .accessibilityHidden(true)
            .task(id: request) {
                guard let request else {
                    loaded = nil
                    return
                }
                guard loaded?.request != request else { return }
                loaded = nil
                let next = await Self.load(request.path, maxPixelSize: request.pixels)
                guard !Task.isCancelled else { return }
                loaded = next.map { (request, $0) }
            }
            // Lazy containers can keep a row's state after it leaves the
            // screen. Let the shared cache decide how long to keep the image.
            .onDisappear { loaded = nil }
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
                .frame(minHeight: 44)
        }
        .padding(.horizontal, 12).padding(.vertical, 4)
        .background(Color(uiColor: .secondarySystemFill), in: RoundedRectangle(cornerRadius: 10))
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
        let mixed = albumCount > 0 && songCount > 0
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                HStack {
                    Text(view.query.isEmpty ? "Recently added" : "Search results")
                        .font(.title2.bold()).accessibilityAddTraits(.isHeader)
                    if view.busy && view.detail == nil { ProgressView() }
                }
                if mixed {
                    Picker("Search results", selection: $showSongs) {
                        Text("Albums  \(albumCount)\(view.more ? "+" : "")").tag(false)
                        Text("Songs  \(songCount)\(view.moreSongs ? "+" : "")").tag(true)
                    }
                    .pickerStyle(.segmented)
                }
                if !view.query.isEmpty {
                    Button {
                        model.explore(view.query, byArtist: false)
                    } label: {
                        Label("Search outside my library", systemImage: "safari")
                            .font(.subheadline.weight(.medium))
                            .frame(minHeight: 44)
                    }
                }
                if let message = view.libraryError {
                    LoadFailure(message: message) { model.send(.library(query: view.query)) }
                } else if !view.busy && albumCount == 0 && songCount == 0 {
                    if view.query.isEmpty {
                        ContentUnavailableView(
                            "No albums found", systemImage: "music.note.list",
                            description: Text("Pull down to refresh your Navidrome library."))
                    } else {
                        ContentUnavailableView.search(text: view.query)
                    }
                }
                if songCount > 0 && (showSongs || albumCount == 0) {
                    ForEach(0..<songCount, id: \.self) { index in
                        IndexedSongRow(songs: view.results, index: index, source: .search)
                    }
                    if view.moreSongs {
                        nextPage("Load more songs", error: view.moreSongsError, action: .moreSongs)
                    }
                } else if albumCount > 0 {
                    albumGrid(view.albums, count: albumCount)
                    if view.more {
                        nextPage("Load more albums", error: view.moreError, action: .more)
                    }
                }
            }
            .padding(.horizontal).padding(.vertical, 12)
        }
        .scrollPosition(id: libraryPosition(count: albumCount), anchor: .top)
        .id(view.query)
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
        .refreshable { model.send(.library(query: view.query)) }
    }

    @ViewBuilder
    private func nextPage(_ title: String, error: String?, action: Action) -> some View {
        if let error {
            LoadFailure(message: error) { model.send(action) }.disabled(model.state.busy)
        } else {
            Button(model.state.busy ? "Loading…" : title) { model.send(action) }
                .frame(maxWidth: .infinity, minHeight: 44)
                .disabled(model.state.busy)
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
            ], alignment: .leading, spacing: 20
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
                                            .font(.system(size: 16, weight: .semibold))
                                            .foregroundStyle(.white)
                                            .frame(width: 30, height: 30)
                                            .background(.black.opacity(0.78), in: Circle())
                                            .padding(8)
                                    }
                                }
                                .padding(.bottom, 5)
                            Text(album.title).font(.headline)
                                .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
                            Text(album.artist).font(.subheadline).foregroundStyle(.secondary)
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
        .buttonStyle(.borderedProminent)
        .buttonBorderShape(.capsule)
        .controlSize(.large)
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

struct AlbumDetail: View {
    @Environment(MusicModel.self) private var model

    private func summary(_ album: ReleaseView, _ view: AppSnapshot) -> String {
        var parts: [String] = []
        if let year = album.year, year > 0 { parts.append(String(year)) }
        let count = view.tracks.count()
        if count > 0 {
            parts.append(count == 1 ? "1 track" : "\(count) tracks")
        }
        if let duration = view.albumDuration { parts.append(collectionDuration(duration)) }
        return parts.joined(separator: " · ")
    }

    var body: some View {
        let view = model.state
        List {
            if let album = view.detail {
                VStack(spacing: 10) {
                    AlbumImage(path: album.cover).frame(maxWidth: 262)
                    Text(album.title).font(.title2.bold()).multilineTextAlignment(.center)
                    if !album.artist.isEmpty {
                        Button {
                            model.explore(album.artist)
                        } label: {
                            Label(album.artist, systemImage: "chevron.forward")
                                .labelStyle(.titleOnly).font(.headline).frame(minHeight: 44)
                        }
                        .buttonStyle(.borderless)
                        .accessibilityHint("Find more releases by this artist")
                    }
                    let metadata = summary(album, view)
                    if !metadata.isEmpty {
                        Text(metadata).font(.subheadline).foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                    }
                    if view.tracks.count() > 0 {
                        CollectionPlayButton(label: "Play album") {
                            model.send(.playTrack(visible: view.tracks, index: 0))
                        }
                    } else if view.busy {
                        ProgressView()
                    } else if let message = view.albumError {
                        LoadFailure(message: message) { model.send(.album(id: album.id)) }
                    } else {
                        Text("No tracks available").foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity).listRowSeparator(.hidden)
                ForEach(0..<Int(view.tracks.count()), id: \.self) { index in
                    IndexedSongRow(songs: view.tracks, index: index, source: .album)
                }
            }
        }
        .listStyle(.plain)
        .navigationTitle("Album").navigationBarTitleDisplayMode(.inline)
    }
}

enum SongSource {
    case album
    case search
    case queue
    case playlist(PlaylistView)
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
            .foregroundStyle(.secondary).fixedSize()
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
        case .playlist: return index == model.state.playlists.current
        case .album, .search: return model.state.nowPlaying?.id == track.id
        }
    }

    @ViewBuilder
    private var leadingContent: some View {
        if case .album = source {
            let multi = model.state.multipleDiscs
            let width: CGFloat = multi ? 46 : 28
            let number = track.number.flatMap { $0 > 0 ? $0 : nil } ?? (index + 1)
            let disc = max(1, track.disc ?? 1)
            if current {
                Image(systemName: "waveform").foregroundStyle(.tint)
                    .frame(width: width).accessibilityLabel("Current track")
            } else {
                Text(multi ? String(format: "%u–%02u", disc, number) : String(number))
                    .font(.subheadline).foregroundStyle(.secondary)
                    .monospacedDigit().fixedSize().frame(minWidth: width)
                    .accessibilityLabel(multi ? "Disc \(disc), track \(number)" : "Track \(number)")
            }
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
                            .foregroundColor(current ? .accentColor : .primary)
                            .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                        if !subtitle.isEmpty {
                            Text(subtitle).font(.subheadline).foregroundStyle(.secondary)
                                .lineLimit(typeSize.isAccessibilitySize ? 2 : 1)
                        }
                        if typeSize.isAccessibilitySize { duration }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if !typeSize.isAccessibilitySize { duration }
                }
                .frame(minHeight: 44).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(current ? .isSelected : [])
            Menu {
                switch source {
                case .queue: EmptyView()
                default:
                    Button("Add to Queue", systemImage: "text.append") {
                        model.send(.enqueue(visible: songs, index: index))
                    }
                }
                Button("Add to Playlist", systemImage: "text.badge.plus") {
                    adding = true
                }
                .disabled(model.state.playlists.saving)
                if case .playlist(let playlist) = source, !playlist.readOnly {
                    Button(role: .destructive) {
                        removal = Removal(
                            label: songLabel,
                            action: .removeFromPlaylist(
                                id: playlist.id, index: index, track: track.id, visible: songs
                            )
                        )
                    } label: {
                        Label("Remove from Playlist", systemImage: "minus.circle")
                    }
                    .accessibilityLabel("Remove \(songLabel) from playlist")
                    .disabled(model.state.playlists.saving || model.state.playlists.loading)
                }
            } label: {
                Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Actions for \(songLabel)")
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
}

func timeLabel(_ seconds: UInt32) -> String {
    String(format: "%u:%02u", seconds / 60, seconds % 60)
}
