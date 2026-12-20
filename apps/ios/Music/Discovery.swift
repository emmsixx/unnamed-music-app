import SwiftUI

struct DiscoverView: View {
    @EnvironmentObject private var model: MusicModel

    var body: some View {
        let view = model.state
        List {
            if !view.lidarrConnected {
                Button("Connect Lidarr to request albums") { model.tab = .settings }
                    .frame(minHeight: 44)
            }
            if view.discovering {
                HStack {
                    ProgressView()
                    Text("Looking for albums…")
                }
            } else if let message = view.discoveryError {
                Label(message, systemImage: "exclamationmark.circle")
                    .foregroundStyle(.secondary)
            } else if !view.discoveryQuery.isEmpty {
                if view.suggestions.isEmpty {
                    ContentUnavailableView.search(text: view.discoveryQuery)
                } else {
                    ForEach(view.suggestions, id: \.group) { item in
                        DiscoveryRow(item: item)
                    }
                }
            } else {
                Section {
                    Text(
                        "Search MusicBrainz and your connected Lidarr server. Only searches and artists you choose are sent to the catalog."
                    )
                    .font(.subheadline).foregroundStyle(.secondary)
                }
                if !view.artistSeeds.isEmpty {
                    Section("More from artists in your library") {
                        ForEach(view.artistSeeds, id: \.id) { album in
                            Button {
                                model.explore(album.artist)
                            } label: {
                                HStack(spacing: 12) {
                                    AlbumImage(path: album.cover).frame(width: 48)
                                    Text(album.artist).font(.headline)
                                    Spacer()
                                    Image(systemName: "chevron.forward").foregroundStyle(.tertiary)
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
        }
        .listStyle(.plain)
        .navigationTitle("Discover")
        .searchable(
            text: $model.discoveryTerm, placement: .navigationBarDrawer(displayMode: .always),
            prompt: "Find an album or artist"
        )
        .onSubmit(of: .search) {
            model.send(.discover(query: model.discoveryTerm, byArtist: false))
        }
        .onChange(of: model.discoveryTerm) { _, value in
            if value.isEmpty { model.send(.discover(query: "", byArtist: false)) }
        }
    }
}

struct RequestsView: View {
    @EnvironmentObject private var model: MusicModel

    var body: some View {
        List {
            if !model.state.lidarrConnected {
                ContentUnavailableView {
                    Label("Connect Lidarr", systemImage: "arrow.down.circle")
                } description: {
                    Text("Link your server to request albums and follow imports.")
                } actions: {
                    Button("Open Settings") { model.tab = .settings }.frame(minHeight: 44)
                }
            } else if model.state.requests.isEmpty {
                ContentUnavailableView {
                    Label("No requests yet", systemImage: "arrow.down.circle")
                } description: {
                    Text("Find an album in Discover to add it to your library.")
                } actions: {
                    Button("Discover music") { model.tab = .discover }.frame(minHeight: 44)
                }
            } else {
                ForEach(model.state.requests, id: \.group) { item in
                    DiscoveryRow(item: item)
                }
            }
        }
        .listStyle(.plain)
        .navigationTitle("Requests")
        .onAppear { model.send(.refreshRequests) }
        .refreshable { model.send(.refreshRequests) }
    }
}

private struct DiscoveryRow: View {
    @EnvironmentObject private var model: MusicModel
    @State private var confirming = false
    let item: DiscoveryView

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(item.title).font(.headline)
            HStack(spacing: 6) {
                Text(item.artist)
                if let year = item.year {
                    Text("·")
                    Text(String(year))
                }
            }.font(.subheadline).foregroundStyle(.secondary)
            if let detail = item.detail {
                Text(detail).font(.footnote).foregroundStyle(.secondary)
            }
            if item.status != nil || item.albumId != nil || model.state.lidarrConnected {
                HStack {
                    if let status = item.status {
                        Text(status).font(.subheadline.weight(.medium))
                    }
                    Spacer(minLength: 0)
                    if let id = item.albumId {
                        Button("Open album") { model.open(id) }
                    } else if item.status == nil || item.retry {
                        Button(item.retry ? "Retry" : "Request") { confirming = true }
                    }
                }
                .frame(minHeight: 44)
                .buttonStyle(.borderless)
            }
        }
        .padding(.top, 6)
        .confirmationDialog("Request \(item.title)?", isPresented: $confirming, titleVisibility: .visible) {
            Button("Send to Lidarr") { model.send(.request(group: item.group)) }
        } message: {
            Text("Lidarr will monitor and search for this album by \(item.artist).")
        }
    }
}
