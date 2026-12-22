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
        .onAppear { model.send(.refreshPlaylists) }
        .onChange(of: model.state.playlists.saved) { _, _ in dismiss() }
        .interactiveDismissDisabled(model.state.playlists.saving)
    }
}

private struct PlaylistIndex: View {
    @Environment(MusicModel.self) private var model
    @State private var creating = false
    @State private var name = ""
    @FocusState private var naming: Bool
    var track: TrackView?

    private var canCreate: Bool {
        !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !model.state.playlists.saving && !model.state.playlists.loading
    }

    private func create() {
        guard canCreate else { return }
        model.send(.createPlaylist(name: name, track: track?.id))
    }

    var body: some View {
        let lists = model.state.playlists
        List {
            if let track {
                HStack(spacing: 12) {
                    AlbumImage(path: track.cover, maxPixelSize: 144).frame(width: 48, height: 48)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(track.title).font(.headline).lineLimit(2)
                        Text(track.artist).font(.subheadline).foregroundStyle(.secondary)
                    }
                }
                .accessibilityElement(children: .combine)
            }
            if creating {
                VStack(alignment: .leading, spacing: 8) {
                    TextField("Playlist name", text: $name)
                        .textFieldStyle(.roundedBorder).focused($naming)
                        .submitLabel(.done).onSubmit(create)
                        .disabled(lists.saving)
                    HStack {
                        Button("Cancel") { creating = false; name = "" }
                            .buttonStyle(.borderless).frame(minHeight: 44).disabled(lists.saving)
                        Spacer()
                        Button(track == nil ? "Create" : "Create and Add", action: create)
                            .buttonStyle(.borderedProminent).controlSize(.large).disabled(!canCreate)
                    }
                }
                .onAppear { naming = true }
            } else {
                Button {
                    creating = true
                } label: {
                    Label("New Playlist", systemImage: "plus.circle.fill")
                        .font(.headline).frame(minHeight: 44)
                }
                .disabled(lists.saving)
            }
            PlaylistStatus { model.send(.refreshPlaylists) }
            if lists.items.count() == 0 && !lists.loading && lists.error == nil && !creating {
                ContentUnavailableView(
                    "No playlists yet", systemImage: "music.note.list",
                    description: Text("Create your first playlist to save it on Navidrome."))
                    .listRowSeparator(.hidden)
            }
            ForEach(0..<Int(lists.items.count()), id: \.self) { index in
                PlaylistIndexRow(items: lists.items, index: index, track: track)
                    .disabled(lists.saving || lists.loading)
            }
        }
        .listStyle(.plain)
        .refreshable { model.send(.refreshPlaylists) }
        .onChange(of: lists.saved) { _, _ in
            creating = false
            name = ""
        }
    }
}

private struct PlaylistIndexRow: View {
    @Environment(MusicModel.self) private var model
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
                            Text(item.name).font(.headline).lineLimit(2)
                            Text(playlistSummary(item)).font(.subheadline).foregroundStyle(.secondary)
                        }
                        Spacer(minLength: 4)
                        if item.readOnly {
                            Image(systemName: "lock").accessibilityLabel("Read-only")
                        } else {
                            Image(systemName: track == nil ? "chevron.forward" : "plus")
                                .accessibilityHidden(true)
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(track != nil && item.readOnly)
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

private struct PlaylistStatus: View {
    @Environment(MusicModel.self) private var model
    let refresh: () -> Void

    var body: some View {
        let lists = model.state.playlists
        if lists.loading || lists.saving {
            HStack {
                ProgressView()
                Text(lists.saving ? "Saving to Navidrome…" : "Loading…").foregroundStyle(.secondary)
            }
        } else if let error = lists.error {
            VStack(alignment: .leading) {
                Text(error).font(.subheadline)
                Button("Refresh", action: refresh).frame(minHeight: 44).buttonStyle(.borderless)
            }
        }
    }
}

private struct PlaylistDetail: View {
    @Environment(MusicModel.self) private var model

    var body: some View {
        let lists = model.state.playlists
        List {
            if let playlist = lists.selected {
                VStack(spacing: 16) {
                    AlbumImage(path: playlist.cover).frame(maxWidth: 186)
                    VStack(spacing: 4) {
                        Text(playlist.name).font(.title2.bold()).accessibilityAddTraits(.isHeader)
                        Text(playlistSummary(playlist)).font(.subheadline).foregroundStyle(.secondary)
                        if playlist.readOnly {
                            Label("Read-only", systemImage: "lock").font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    .multilineTextAlignment(.center)
                    if lists.tracks.count() > 0 {
                        CollectionPlayButton(label: "Play playlist") {
                            model.send(.playPlaylist(visible: lists.tracks, index: 0))
                        }
                    } else if !lists.loading && lists.error == nil {
                        Text(playlist.readOnly
                             ? "This playlist is empty."
                             : "Open a song’s menu and choose Add to Playlist.")
                            .foregroundStyle(.secondary).multilineTextAlignment(.center)
                    }
                }
                .frame(maxWidth: .infinity).listRowSeparator(.hidden)
                PlaylistStatus { model.send(.openPlaylist(id: playlist.id)) }
                ForEach(0..<Int(lists.tracks.count()), id: \.self) { index in
                    IndexedSongRow(songs: lists.tracks, index: index, source: .playlist(playlist))
                        .listRowInsets(EdgeInsets(top: 12, leading: 16, bottom: 12, trailing: 8))
                }
            }
        }
        .listStyle(.plain)
        .navigationTitle("Playlist")
        .navigationBarTitleDisplayMode(.inline)
        .refreshable {
            if let playlist = lists.selected { model.send(.openPlaylist(id: playlist.id)) }
        }
    }
}
