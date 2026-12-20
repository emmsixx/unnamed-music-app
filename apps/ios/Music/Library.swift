import ImageIO
import SwiftUI

struct AlbumImage: View {
    let path: String?
    var maxPixelSize = 640
    @State private var image: UIImage?
    @State private var loadedPath: String?

    // The core has already cached the authenticated response. Downsample off
    // the main actor and give system metadata the same local artwork.
    nonisolated static func load(_ path: String, maxPixelSize: Int = 640) async -> UIImage? {
        await Task.detached(priority: .userInitiated) {
            let url = URL(fileURLWithPath: path) as CFURL
            guard let source = CGImageSourceCreateWithURL(url, nil) else { return nil as UIImage? }
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
                kCGImageSourceShouldCacheImmediately: true,
            ]
            guard let thumbnail = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
            else { return nil }
            return UIImage(cgImage: thumbnail)
        }.value
    }

    var body: some View {
        Rectangle().fill(Color(uiColor: .secondarySystemFill))
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                if let image, loadedPath == path {
                    Image(uiImage: image).resizable().scaledToFill()
                } else {
                    Image(systemName: "opticaldisc").font(.title2).foregroundStyle(.secondary)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            .accessibilityHidden(true)
            .task(id: path) {
                guard let path else {
                    image = nil
                    loadedPath = nil
                    return
                }
                guard loadedPath != path else { return }
                let next = await Self.load(path, maxPixelSize: maxPixelSize)
                guard !Task.isCancelled else { return }
                image = next
                loadedPath = path
            }
    }
}

struct LibraryView: View {
    @EnvironmentObject private var model: MusicModel
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let view = model.state
        let resultCount = Int(view.results.count())
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                HStack {
                    Text(view.query.isEmpty ? "Recently added" : "Search results")
                        .font(.title2.bold()).accessibilityAddTraits(.isHeader)
                    if view.busy && view.detail == nil { ProgressView() }
                }
                if !view.busy && view.albums.isEmpty && resultCount == 0 {
                    if view.query.isEmpty {
                        ContentUnavailableView(
                            "No albums found", systemImage: "music.note.list",
                            description: Text("Pull down to refresh your Navidrome library."))
                    } else {
                        ContentUnavailableView.search(text: view.query)
                    }
                }
                LazyVGrid(
                    columns: [
                        GridItem(
                            .adaptive(minimum: typeSize.isAccessibilitySize ? 264 : 144, maximum: 280),
                            spacing: 16)
                    ], alignment: .leading, spacing: 20
                ) {
                    ForEach(view.albums, id: \.id) { album in
                        Button {
                            model.open(album.id)
                        } label: {
                            VStack(alignment: .leading, spacing: 3) {
                                AlbumImage(path: album.cover).padding(.bottom, 5)
                                Text(album.title).font(.headline).lineLimit(1)
                                Text(album.artist).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("\(album.title), \(album.artist)")
                    }
                }
                if view.more {
                    Button("Load more albums") { model.send(.more) }
                        .frame(maxWidth: .infinity, minHeight: 44).disabled(view.busy)
                }
                if resultCount > 0 {
                    Text("Songs").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                    ForEach(0..<resultCount, id: \.self) { index in
                        IndexedSongRow(songs: view.results, index: index, source: .search)
                    }
                }
            }
            .padding(.horizontal).padding(.vertical, 12)
        }
        .navigationTitle("Library")
        .searchable(
            text: $model.term, placement: .navigationBarDrawer(displayMode: .always),
            prompt: "Albums, artists and songs"
        )
        .onSubmit(of: .search) { model.send(.library(query: model.term)) }
        .onChange(of: model.term) { _, value in
            if value.isEmpty { model.send(.library(query: "")) }
        }
        .refreshable { model.send(.library(query: model.term)) }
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

struct AlbumDetail: View {
    @EnvironmentObject private var model: MusicModel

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
                    if let year = album.year, year > 0 {
                        Text(String(year)).font(.subheadline).foregroundStyle(.secondary)
                    }
                    if let first = view.tracks.first {
                        CollectionPlayButton(label: "Play album") {
                            model.send(.playTrack(id: first.id))
                        }
                    } else if view.busy {
                        ProgressView()
                    } else {
                        Text("No tracks available").foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity).listRowSeparator(.hidden)
                ForEach(view.tracks, id: \.id) { track in
                    SongRow(track: track)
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
    case queue(Int)
    case playlist(PlaylistView, Int)
}

// Keep row lookup inside the lazy child. A long queue or playlist only
// needs to bridge the visible songs, even when speed or artwork changes.
struct IndexedSongRow: View {
    @EnvironmentObject private var model: MusicModel
    let songs: TrackList
    let index: Int
    let source: SongSource

    var body: some View {
        if let track = songs.at(index: UInt32(index)) {
            SongRow(track: track, source: source)
                .alignmentGuide(.listRowSeparatorLeading) { _ in SongRow.coverSize + SongRow.textSpacing }
                .task(id: track.id) {
                    guard track.cover == nil, !Task.isCancelled else { return }
                    model.session.requestTrackArtwork(songs: songs, index: UInt32(index))
                }
        }
    }
}

struct SongRow: View {
    nonisolated static let coverSize: CGFloat = 48
    nonisolated static let textSpacing: CGFloat = 12

    @EnvironmentObject private var model: MusicModel
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var adding = false
    @State private var removing = false
    let track: TrackView
    var source = SongSource.album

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
        if case .playlist(_, let index) = source {
            return "song \(index + 1), “\(track.title)”"
        }
        return "“\(track.title)”"
    }

    private var current: Bool {
        switch source {
        case .queue(let index): return UInt32(index) == model.state.current
        case .playlist(_, let index): return UInt32(index) == model.state.playlists.current
        case .album, .search: return model.state.nowPlaying?.id == track.id
        }
    }

    @ViewBuilder
    private var leadingContent: some View {
        if case .album = source {
            if current {
                Image(systemName: "waveform").foregroundStyle(.tint)
                    .frame(width: 28).accessibilityLabel("Current track")
            } else if let number = track.number {
                Text(String(number)).font(.subheadline).foregroundStyle(.secondary)
                    .monospacedDigit().frame(minWidth: 28)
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
                case .queue(let index): model.send(.playQueue(index: UInt32(index)))
                case .playlist(let playlist, let index):
                    model.send(.playPlaylist(id: playlist.id, index: UInt32(index)))
                case .album, .search: model.send(.playTrack(id: track.id))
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
                        model.send(.enqueue(id: track.id))
                    }
                }
                Button("Add to Playlist", systemImage: "text.badge.plus") {
                    adding = true
                }
                .disabled(model.state.playlists.saving)
                if case .playlist(let playlist, _) = source, !playlist.readOnly {
                    Button(role: .destructive) {
                        removing = true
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
        .confirmationDialog("Remove \(songLabel) from this playlist?", isPresented: $removing,
                            titleVisibility: .visible) {
            if case .playlist(let playlist, let index) = source {
                Button("Remove from Playlist", role: .destructive) {
                    model.send(.removeFromPlaylist(id: playlist.id, index: UInt32(index), track: track.id))
                }
                .accessibilityLabel("Confirm removal of \(songLabel) from playlist")
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("The song stays in your library and queue.")
        }
    }
}

func timeLabel(_ seconds: UInt32) -> String {
    String(format: "%u:%02u", seconds / 60, seconds % 60)
}
