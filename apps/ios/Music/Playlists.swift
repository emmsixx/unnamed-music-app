import SwiftUI

struct PlaylistBrowser: View {
    @Environment(MusicModel.self) private var model

    var body: some View {
        PlaylistIndex()
            .navigationTitle("Playlists")
            .navigationDestination(isPresented: Binding(
                get: { model.state.playlists.selected != nil },
                set: { if !$0 { model.send(.closePlaylist) } }
            )) {
                PlaylistDetail()
            }
    }
}

struct PlaylistPicker: View {
    @Environment(MusicModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let track: TrackView

    var body: some View {
        NavigationStack {
            PlaylistIndex(track: track)
                .navigationTitle("Add to Playlist")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { dismiss() }.disabled(model.state.playlists.saving)
                    }
                }
        }
        .onAppear {
            // Opening the picker from another tab must not cancel a read
            // for a playlist that's still open in the Playlists tab.
            if !model.state.playlists.loading { model.send(.refreshPlaylists) }
        }
        .onChange(of: model.state.playlists.saved) { _, _ in dismiss() }
        .interactiveDismissDisabled(model.state.playlists.saving)
    }
}

private struct PlaylistIndex: View {
    @Environment(MusicModel.self) private var model
    @State private var creating = false
    @Environment(\.dynamicTypeSize) private var typeSize
    var track: TrackView?

    var body: some View {
        let lists = model.state.playlists
        let count = Int(lists.items.count())
        let empty = count == 0 && !lists.loading && !lists.saving && lists.error == nil
        List {
            if let track {
                HStack(spacing: 12) {
                    AlbumImage(path: track.cover, maxPixelSize: 144).frame(width: 48, height: 48)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(track.title).font(.headline).lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                        if !track.artist.isEmpty {
                            Text(track.artist).font(.subheadline).foregroundStyle(Color.supportingText)
                        }
                    }
                }
                .accessibilityElement(children: .combine)
                Button {
                    creating = true
                } label: {
                    Label("New Playlist", systemImage: "plus.circle.fill").frame(minHeight: 44)
                }
                .disabled(lists.saving)
            }
            ForEach(0..<count, id: \.self) { index in
                PlaylistIndexRow(items: lists.items, index: index, track: track)
                    // A cached playlist can be opened during refresh. An
                    // edit needs the server's latest permissions first.
                    .disabled(lists.saving || (track != nil && lists.loading))
            }
        }
        .listStyle(.plain)
        .modifier(PlaylistStatus { model.send(.refreshPlaylists) })
        .overlay {
            if empty && track == nil {
                ContentUnavailableView {
                    Label("No Playlists", systemImage: "music.note.list")
                } description: {
                    Text("Create a playlist to save it on Navidrome.")
                } actions: {
                    Button("New Playlist") { creating = true }
                        .musicPrimaryButton()
                }
            }
        }
        .toolbar {
            if track == nil && !empty {
                ToolbarItem(placement: .primaryAction) {
                    Button("New Playlist", systemImage: "plus") { creating = true }
                        .disabled(lists.saving)
                }
            }
        }
        .navigationDestination(isPresented: $creating) {
            NewPlaylist(track: track)
        }
        .refreshable {
            guard !lists.saving else { return }
            await model.refresh(.refreshPlaylists) { $0.playlists.loading }
        }
        .onChange(of: lists.saved) { _, _ in
            if track == nil { creating = false }
        }
    }
}

private struct NewPlaylist: View {
    @Environment(MusicModel.self) private var model
    @State private var name = ""
    @FocusState private var naming: Bool
    let track: TrackView?

    private var canCreate: Bool {
        !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !model.state.playlists.saving && !model.state.playlists.loading
    }

    var body: some View {
        let lists = model.state.playlists
        Form {
            Section {
                TextField(form: "Playlist name", text: $name)
                    .focused($naming).submitLabel(.done).onSubmit(create)
                    .disabled(lists.saving)
            } footer: {
                Group {
                    if let track {
                        Text("“\(track.title)” will be the first song.")
                    } else {
                        Text("This playlist will be saved on Navidrome.")
                    }
                }
                .foregroundStyle(Color.supportingText)
            }
        }
        .modifier(PlaylistStatus { model.send(.refreshPlaylists) })
        .navigationTitle("New Playlist").navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(lists.saving)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Create", action: create)
                    .accessibilityLabel(track == nil ? "Create playlist" : "Create and add song")
                    .disabled(!canCreate)
            }
        }
        .onAppear { naming = true }
    }

    private func create() {
        guard canCreate else { return }
        naming = false
        model.send(.createPlaylist(name: name, track: track?.id))
    }
}

private struct PlaylistIndexRow: View {
    @Environment(MusicModel.self) private var model
    @Environment(\.dynamicTypeSize) private var typeSize
    let items: PlaylistList
    let index: Int
    let track: TrackView?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let item = items.at(index: UInt32(index)) {
                Button {
                    if let track {
                        model.send(.addToPlaylist(id: item.id, track: track.id))
                    } else {
                        model.send(.openPlaylist(id: item.id))
                    }
                } label: {
                    HStack(spacing: 12) {
                        AlbumImage(path: item.cover, maxPixelSize: 168).frame(width: 56, height: 56)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(item.name).font(.body.weight(.medium))
                                .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                            Text(playlistSummary(item)).font(.subheadline).foregroundStyle(Color.supportingText)
                        }
                        Spacer(minLength: 4)
                        if item.readOnly {
                            Image(systemName: "lock").foregroundStyle(.secondary).accessibilityLabel("Read-only")
                        } else {
                            Image(systemName: track == nil ? "chevron.forward" : "plus")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(track == nil ? Color(uiColor: .tertiaryLabel) : .music)
                                .accessibilityHidden(true)
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(track != nil && item.readOnly)
                .id(item.id)
                .requestingArtwork { session in
                    guard item.cover == nil else { return nil }
                    return session.requestPlaylistArtwork(playlists: items, index: UInt32(index))
                }
            }
        }
    }
}

private func playlistSummary(_ item: PlaylistView) -> String {
    var parts = [item.songCount == 1 ? "1 song" : "\(item.songCount) songs"]
    if item.duration > 0 { parts.append(collectionDuration(UInt64(item.duration))) }
    if let owner = item.owner, !owner.isEmpty { parts.append(owner) }
    return parts.joined(separator: " · ")
}

// Keep the rows in place as a read finishes and selection becomes enabled.
// A failed save stays in reach even at the bottom of a long playlist.
private struct PlaylistStatus: ViewModifier {
    @Environment(MusicModel.self) private var model
    let refresh: () -> Void

    func body(content: Content) -> some View {
        let lists = model.state.playlists
        content
            .toolbar {
                if lists.loading || lists.saving {
                    ToolbarItem(placement: .topBarTrailing) {
                        ProgressView().controlSize(.small)
                            .accessibilityLabel(lists.saving ? "Saving to Navidrome" : "Loading playlists")
                            .accessibilityIdentifier("playlist.progress")
                    }
                }
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if let error = lists.error {
                    HStack(spacing: 12) {
                        Text(error).font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
                            .accessibilityIdentifier("playlist.error")
                        Button("Refresh", action: refresh)
                            .frame(minHeight: 44)
                            .disabled(lists.saving || lists.loading)
                    }
                    .padding(.horizontal).padding(.vertical, 4)
                    .background(.bar)
                }
            }
    }
}

private struct PlaylistDetail: View {
    @Environment(MusicModel.self) private var model
    @State private var collapsed = false
    @State private var outgoing: Page?

    private struct Page {
        let playlist: PlaylistView
        let tracks: TrackList
        let current: UInt32?
        let empty: Bool
    }

    var body: some View {
        let lists = model.state.playlists
        let live = lists.selected.map {
            Page(playlist: $0, tracks: lists.tracks, current: lists.current,
                 empty: !lists.loading && lists.error == nil && lists.tracks.count() == 0)
        }
        let displayed = live ?? outgoing
        List {
            if let page = displayed {
                let playlist = page.playlist
                CollectionHeader(
                    title: playlist.name, cover: playlist.cover, summary: playlistSummary(playlist),
                    readOnly: playlist.readOnly, collapsed: $collapsed
                ) {
                    if page.tracks.count() > 0 {
                        CollectionPlayButton(label: "Play playlist") {
                            model.send(.playPlaylist(visible: page.tracks, index: 0))
                        }
                    } else if page.empty {
                        Text(playlist.readOnly
                             ? "This playlist is empty."
                             : "Open a song’s menu and choose Add to Playlist.")
                            .foregroundStyle(Color.supportingText).multilineTextAlignment(.center)
                    }
                }
                ForEach(0..<Int(page.tracks.count()), id: \.self) { index in
                    IndexedSongRow(songs: page.tracks, index: index, source: .playlist(playlist, current: page.current))
                }
            }
        }
        .listStyle(.plain)
        .modifier(PlaylistStatus {
            if let playlist = lists.selected { model.send(.openPlaylist(id: playlist.id)) }
        })
        .onChange(of: model.state.revision, initial: true) { _, _ in
            if let live { outgoing = live }
        }
        .allowsHitTesting(live != nil)
        .accessibilityHidden(live == nil)
        .navigationTitle(collapsed ? displayed?.playlist.name ?? "" : "")
        .navigationBarTitleDisplayMode(.inline)
        .refreshable {
            guard let playlist = lists.selected, !lists.saving else { return }
            await model.refresh(.openPlaylist(id: playlist.id)) { $0.playlists.loading }
        }
    }
}
