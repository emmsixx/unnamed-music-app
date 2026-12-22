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
                NavigationLink {
                    LidarrSettings()
                } label: {
                    Label(setupTitle, systemImage: "arrow.down.circle")
                }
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
                LidarrConnectionButton(setupTitle: "Set Up Lidarr")
            } else if view.requestsUnavailable {
                RequestHistoryFailure()
            }
            if let message = view.discoveryError {
                LoadFailure(message: message) { model.send(.retryDiscovery) }
                    .disabled(view.discovering)
                    .listRowSeparator(.hidden)
            }
            if view.discoveryQuery.isEmpty {
                artists(view)
            } else if resultCount > 0 {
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
        }
        .listStyle(.plain)
        .id(view.discoveryQuery)
        .overlay {
            if resultCount == 0 && !view.discoveryQuery.isEmpty && view.discoveryError == nil {
                if view.discovering {
                    ProgressView("Looking for albums…")
                } else {
                    ContentUnavailableView.search(text: view.discoveryQuery)
                        .allowsHitTesting(false)
                }
            }
        }
        .scrollDismissesKeyboard(.interactively)
        .navigationTitle("Discover")
        .searchable(
            text: $model.discoveryTerm, placement: .navigationBarDrawer(displayMode: .always),
            prompt: "Albums and artists"
        )
        .onSubmit(of: .search) {
            model.send(.discover(query: model.discoveryTerm, byArtist: false))
        }
        .onChange(of: model.discoveryTerm) { _, value in
            if value.isEmpty { model.send(.discover(query: "", byArtist: false)) }
        }
    }

    @ViewBuilder private func artists(_ view: AppSnapshot) -> some View {
        let count = Int(view.artistSeeds.count())
        Section {
            if count > 0 {
                ForEach(0..<count, id: \.self) { index in
                    IndexedAlbum(albums: view.artistSeeds, index: index) { album in
                        Button {
                            model.explore(album.artist)
                        } label: {
                            HStack(spacing: 12) {
                                AlbumImage(path: album.cover, maxPixelSize: 168)
                                    .frame(width: 56, height: 56)
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(album.artist).font(.body.weight(.medium))
                                    Text(album.title).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                                }
                                Spacer(minLength: 4)
                                Image(systemName: "magnifyingglass")
                                    .foregroundStyle(.secondary).accessibilityHidden(true)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Find more albums by \(album.artist)")
                    }
                }
            } else {
                ContentUnavailableView(
                    "Discover Music", systemImage: "safari",
                    description: Text("Search for an album or artist to find releases outside your library."))
                    .listRowSeparator(.hidden)
            }
        } header: {
            if count > 0 {
                Text("Artists in Your Library").font(.title2.bold()).textCase(nil).foregroundStyle(.primary)
            }
        } footer: {
            Text("Only searches you submit and artists you choose are sent to MusicBrainz and your connected Lidarr server.")
        }
    }
}

struct RequestsView: View {
    @Environment(MusicModel.self) private var model

    var body: some View {
        let view = model.state
        let count = Int(view.requests.count())
        List {
            if view.lidarrConnected && !view.requestsUnavailable {
                ForEach(0..<count, id: \.self) { index in
                    IndexedDiscoveryRow(items: view.requests, index: index)
                }
            }
        }
        .listStyle(.plain)
        .overlay {
            if !view.lidarrConnected {
                if view.lidarrConnecting {
                    ProgressView("Connecting to Lidarr…")
                } else {
                    ContentUnavailableView {
                        Label(view.canRetryLidarr ? "Lidarr Unavailable" : "Album Requests",
                              systemImage: "arrow.down.circle")
                    } description: {
                        Text(view.canRetryLidarr
                             ? "Reconnect to check your album requests."
                             : "Connect Lidarr to request albums and follow imports.")
                    } actions: {
                        LidarrConnectionButton(setupTitle: "Set Up Lidarr")
                            .buttonStyle(.borderedProminent).controlSize(.large)
                    }
                }
            } else if view.requestsUnavailable {
                ContentUnavailableView {
                    Label("Requests Unavailable", systemImage: "exclamationmark.circle")
                } description: {
                    Text("Reload your saved requests before adding an album.")
                } actions: {
                    Button("Retry") { model.send(.refreshRequests) }
                        .buttonStyle(.borderedProminent).controlSize(.large)
                        .disabled(view.refreshingRequests)
                }
            } else if count == 0 {
                ContentUnavailableView {
                    Label("No Requests", systemImage: "arrow.down.circle")
                } description: {
                    Text("Choose an album in Discover to add it to your library.")
                } actions: {
                    Button("Discover Music") { model.tab = .discover }
                        .buttonStyle(.borderedProminent).controlSize(.large)
                }
            }
        }
        .navigationTitle("Requests")
        .toolbar {
            if view.refreshingRequests {
                ToolbarItem(placement: .topBarTrailing) {
                    ProgressView().accessibilityLabel("Checking requests")
                }
            }
        }
        .onAppear { model.send(.refreshRequests) }
        .refreshable {
            guard view.lidarrConnected else { return }
            await model.refresh(.refreshRequests) { $0.refreshingRequests }
        }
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
            Text(item.title).font(.body.weight(.medium))
                .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
            Text(item.year.map { "\(item.artist) · \($0)" } ?? item.artist)
                .font(.subheadline).foregroundStyle(.secondary)
            if item.albumId != nil {
                Label("In library", systemImage: "checkmark.circle")
                    .font(.footnote.weight(.medium)).foregroundStyle(.secondary)
            } else if let status = item.status {
                Label(status, systemImage: item.retry ? "exclamationmark.circle" : "clock")
                    .font(.footnote.weight(.medium))
                    .foregroundStyle(item.retry ? Color.music : Color.secondary)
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
            .buttonStyle(.bordered).buttonBorderShape(.capsule).controlSize(.large)
            .accessibilityLabel("\(item.retry ? "Retry" : "Request") \(item.title) by \(item.artist)")
        }
    }

    @ViewBuilder private var cover: some View {
        if !typeSize.isAccessibilitySize {
            AlbumImage(path: item.cover, maxPixelSize: 168)
                .frame(width: 56, height: 56)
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
                        Image(systemName: "chevron.forward").font(.subheadline.weight(.semibold)).foregroundStyle(.tertiary)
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
