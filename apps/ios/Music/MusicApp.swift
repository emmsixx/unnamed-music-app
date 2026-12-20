import SwiftUI

@main
@MainActor
struct MusicApp: App {
    @StateObject private var model = MusicModel()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            MusicRoot()
                .environmentObject(model)
                .tint(Color(uiColor: .systemRed))
                .task { await model.observe() }
                .onChange(of: phase) { _, next in
                    if next != .inactive { model.send(.foreground(active: next == .active)) }
                }
        }
    }
}

enum MusicTab: Hashable { case library, playlists, discover, requests, settings }

@MainActor
final class MusicModel: ObservableObject {
    let session: MusicSession
    let limits: RateLimits
    let version: String
    private let audio: AudioHost?
    @Published private(set) var state: AppSnapshot
    @Published var tab = MusicTab.library
    @Published var showingPlayer = false
    @Published var term = ""
    @Published var discoveryTerm = ""
    @Published private var albumOrigin: MusicTab?

    init() {
        let root = URL.applicationSupportDirectory.appendingPathComponent("Music", isDirectory: true)
        let session = MusicSession(dataDir: root.path, outputRate: AudioHost.rate)
        self.session = session
        limits = session.limits()
        version = session.version()
        state = session.snapshot(after: nil)!
        audio = session.takeOutput().map { AudioHost(session: session, handle: $0) }
        session.send(action: audio == nil ? .outputError : .outputReady)
    }

    func observe() async {
        audio?.apply(state)
        while !Task.isCancelled {
            let next = await session.nextSnapshot(after: state.revision)
            guard !Task.isCancelled else { return }
            if state.connected && !next.connected {
                showingPlayer = false
                albumOrigin = nil
                tab = .library
                term = ""
                discoveryTerm = ""
            }
            state = next
            audio?.apply(next)
        }
    }

    func send(_ action: Action) { session.send(action: action) }

    func open(_ id: String) {
        albumOrigin = tab
        send(.album(id: id))
    }

    func closeAlbum() {
        albumOrigin = nil
        send(.closeAlbum)
    }

    func detailBinding(for origin: MusicTab) -> Binding<Bool> {
        Binding(
            get: { self.albumOrigin == origin && self.state.detail != nil },
            set: { if !$0 && self.albumOrigin == origin { self.closeAlbum() } }
        )
    }

    func explore(_ artist: String) {
        albumOrigin = nil
        discoveryTerm = artist
        tab = .discover
        send(.discover(query: artist, byArtist: true))
    }
}

extension AppSnapshot {
    var multiplier: Double { Double(speed) / 100 }
}

struct MusicRoot: View {
    @EnvironmentObject private var model: MusicModel

    var body: some View {
        Group {
            if model.state.connected {
                TabView(selection: $model.tab) {
                    section(.library, "Library", "square.stack.fill") { LibraryView() }
                    section(.playlists, "Playlists", "music.note.list") { PlaylistBrowser() }
                    section(.discover, "Discover", "safari.fill") { DiscoverView() }
                    section(.requests, "Requests", "arrow.down.circle.fill") { RequestsView() }
                    section(.settings, "Settings", "gearshape.fill") { SettingsView() }
                }
                .onChange(of: model.tab) { previous, current in
                    if model.state.detail != nil { model.closeAlbum() }
                    if previous == .playlists { model.send(.closePlaylist) }
                    if current == .playlists { model.send(.refreshPlaylists) }
                }
                .sheet(isPresented: $model.showingPlayer) {
                    PlayerSheet().presentationDragIndicator(.visible)
                }
            } else {
                NavigationStack { LoginView() }
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { ErrorNotice() }
    }

    private func section<Content: View>(
        _ tab: MusicTab, _ title: LocalizedStringKey, _ icon: String, @ViewBuilder content: () -> Content
    ) -> some View {
        NavigationStack {
            content()
                .navigationDestination(isPresented: model.detailBinding(for: tab)) {
                    AlbumDetail()
                }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if let track = model.state.nowPlaying { MiniPlayer(track: track) }
        }
        .tabItem { Label(title, systemImage: icon) }
        .tag(tab)
    }
}

struct ErrorNotice: View {
    @EnvironmentObject private var model: MusicModel
    var body: some View {
        if let message = model.state.error {
            HStack(spacing: 12) {
                Image(systemName: "exclamationmark.circle").foregroundStyle(.tint)
                Text(message).font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
                Button {
                    model.send(.dismissError)
                } label: {
                    Image(systemName: "xmark").frame(width: 44, height: 44)
                }
                .accessibilityLabel("Dismiss")
            }
            .padding(.leading).padding(.trailing, 4).padding(.vertical, 4)
            .background(.regularMaterial)
        }
    }
}
