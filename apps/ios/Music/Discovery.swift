import SwiftUI

private struct LidarrConnectionButton: View {
    @Environment(MusicModel.self) private var model
    let setupTitle: String

    var body: some View {
        Group {
            if model.state.lidarrConnecting {
                HStack(spacing: 10) {
                    ProgressView().controlSize(.small)
                    Text("Connecting to Lidarr…").foregroundStyle(.secondary)
                }
            } else if model.state.canRetryLidarr {
                Button { model.send(.retryLidarr) } label: {
                    Label("Retry Lidarr", systemImage: "arrow.clockwise")
                }
                .accessibilityLabel("Retry saved Lidarr connection")
            } else {
                Button(setupTitle) { model.tab = .settings }
            }
        }
        .frame(minHeight: 44)
    }
}

private struct RequestHistoryFailure: View {
    @Environment(MusicModel.self) private var model

    var body: some View {
        LoadFailure(message: "Couldn’t load saved requests. Retry before adding an album.") {
            model.send(.refreshRequests)
        }
        .disabled(model.state.refreshingRequests)
        .listRowSeparator(.hidden)
    }
}

struct DiscoverView: View {
    @Environment(MusicModel.self) private var model

    var body: some View {
        @Bindable var model = model
        let view = model.state
        let resultCount = Int(view.suggestions.count())
        List {
            if !view.lidarrConnected {
                LidarrConnectionButton(setupTitle: "Connect Lidarr to request albums")
            } else if view.requestsUnavailable {
                RequestHistoryFailure()
            }
            if let message = view.discoveryError {
                LoadFailure(message: message) { model.send(.retryDiscovery) }
                    .disabled(view.discovering)
                    .listRowSeparator(.hidden)
            }
            if view.discovering && resultCount == 0 {
                HStack {
                    ProgressView()
                    Text("Looking for albums…")
                }
            } else if !view.discoveryQuery.isEmpty {
                if resultCount == 0 {
                    if view.discoveryError == nil {
                        ContentUnavailableView.search(text: view.discoveryQuery)
                    }
                } else {
                    ForEach(0..<resultCount, id: \.self) { index in
                        IndexedDiscoveryRow(items: view.suggestions, index: index)
                    }
                    if view.discovering {
                        HStack(spacing: 10) {
                            ProgressView().controlSize(.small)
                            Text(view.discoveryError == nil ? "Checking for more albums…" : "Checking your library…")
                                .font(.subheadline).foregroundStyle(.secondary)
                        }
                        .listRowSeparator(.hidden)
                    }
                }
            } else {
                Section {
                    Text(
                        "Search MusicBrainz and your connected Lidarr server. Only searches and artists you choose are sent to the catalog."
                    )
                    .font(.subheadline).foregroundStyle(.secondary)
                }
                if view.artistSeeds.count() > 0 {
                    Section("More from artists in your library") {
                        ForEach(0..<Int(view.artistSeeds.count()), id: \.self) { index in
                            IndexedAlbum(albums: view.artistSeeds, index: index) { album in
                                Button {
                                    model.explore(album.artist)
                                } label: {
                                    HStack(spacing: 12) {
                                        AlbumImage(path: album.cover, maxPixelSize: 144).frame(width: 48)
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
    @Environment(MusicModel.self) private var model

    var body: some View {
        List {
            if !model.state.lidarrConnected {
                if model.state.lidarrConnecting {
                    LidarrConnectionButton(setupTitle: "Open Settings")
                } else {
                    ContentUnavailableView {
                        Label(model.state.canRetryLidarr ? "Lidarr unavailable" : "Connect Lidarr",
                              systemImage: "arrow.down.circle")
                    } description: {
                        Text(model.state.canRetryLidarr
                             ? "Reconnect to check your album requests."
                             : "Link your server to request albums and follow imports.")
                    } actions: {
                        LidarrConnectionButton(setupTitle: "Open Settings")
                    }
                }
            } else if model.state.requestsUnavailable {
                RequestHistoryFailure()
            } else if model.state.requests.count() == 0 {
                ContentUnavailableView {
                    Label("No requests yet", systemImage: "arrow.down.circle")
                } description: {
                    Text("Find an album in Discover to add it to your library.")
                } actions: {
                    Button("Discover music") { model.tab = .discover }.frame(minHeight: 44)
                }
            } else {
                ForEach(0..<Int(model.state.requests.count()), id: \.self) { index in
                    IndexedDiscoveryRow(items: model.state.requests, index: index)
                }
            }
        }
        .listStyle(.plain)
        .navigationTitle("Requests")
        .toolbar {
            if model.state.refreshingRequests {
                ToolbarItem(placement: .topBarTrailing) {
                    ProgressView().accessibilityLabel("Checking requests")
                }
            }
        }
        .onAppear { model.send(.refreshRequests) }
        .refreshable { model.send(.refreshRequests) }
    }
}

private struct IndexedDiscoveryRow: View {
    let items: DiscoveryList
    let index: Int

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let item = items.at(index: UInt32(index)) {
                DiscoveryRow(item: item, visible: items, index: UInt32(index))
                    .id(item.group)
                    .requestingArtwork { session in
                        guard item.albumId != nil, item.cover == nil else { return nil }
                        return session.requestDiscoveryArtwork(items: items, index: UInt32(index))
                    }
            }
        }
    }
}

private struct DiscoveryRow: View {
    private struct Selection {
        let title: String
        let artist: String
        let visible: DiscoveryList
        let index: UInt32
    }

    @Environment(MusicModel.self) private var model
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var confirmation: Selection?
    let item: DiscoveryView
    let visible: DiscoveryList
    let index: UInt32

    private var description: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(item.title).font(.headline)
                .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
            Text(item.year.map { "\(item.artist) · \($0)" } ?? item.artist)
                .font(.subheadline).foregroundStyle(.secondary)
            if item.albumId != nil {
                Label("In library", systemImage: "checkmark.circle")
                    .font(.footnote.weight(.medium)).foregroundStyle(.secondary)
            } else if let status = item.status {
                Label(status, systemImage: item.retry ? "exclamationmark.circle" : "clock")
                    .font(.footnote.weight(.medium))
                    .foregroundStyle(item.retry ? Color(uiColor: .systemRed) : Color.secondary)
                    .padding(.top, 2)
            }
        }
        .accessibilityElement(children: .combine)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private var action: some View {
        if model.state.lidarrConnected && !model.state.requestsUnavailable && (item.status == nil || item.retry) {
            Button(item.retry ? "Retry" : "Request") {
                confirmation = Selection(title: item.title, artist: item.artist, visible: visible, index: index)
            }
            .buttonStyle(.bordered)
            .accessibilityLabel("\(item.retry ? "Retry" : "Request") \(item.title) by \(item.artist)")
        }
    }

    @ViewBuilder private var cover: some View {
        if !typeSize.isAccessibilitySize {
            AlbumImage(path: item.cover, maxPixelSize: 168)
                .frame(width: 52, height: 52)
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            if let id = item.albumId {
                Button {
                    model.open(id)
                } label: {
                    HStack(spacing: 12) {
                        cover
                        description
                        Image(systemName: "chevron.forward").foregroundStyle(.tertiary)
                            .accessibilityHidden(true)
                    }
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Open \(item.title) by \(item.artist) in your library")
            } else {
                HStack(spacing: 12) {
                    cover
                    description
                    if !typeSize.isAccessibilitySize {
                        action.fixedSize().frame(minHeight: 44)
                    }
                }
                if typeSize.isAccessibilitySize {
                    action.frame(minHeight: 44)
                }
            }
            if let detail = item.detail {
                Text(detail).font(.footnote).foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 6)
        .confirmationDialog(
            "Request \(confirmation?.title ?? item.title)?",
            isPresented: Binding(
                get: { confirmation != nil },
                set: { if !$0 { confirmation = nil } }
            ),
            titleVisibility: .visible,
            presenting: confirmation
        ) { choice in
            Button("Send to Lidarr") {
                model.send(.request(visible: choice.visible, index: choice.index))
            }
        } message: { choice in
            Text("Lidarr will monitor and search for this album by \(choice.artist).")
        }
    }
}
