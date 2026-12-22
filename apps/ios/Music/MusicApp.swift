import SwiftUI

@main
@MainActor
struct MusicApp: App {
    @State private var model = MusicModel()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            MusicRoot()
                .environment(model)
                .tint(.music)
                .task { await model.observe() }
                .onChange(of: phase) { _, next in
                    if next != .inactive { model.send(.foreground(active: next == .active)) }
                }
        }
    }
}

extension Color {
    static let music = Color(uiColor: .systemRed)
}

extension MusicModel {
    convenience init() {
        let root = URL.applicationSupportDirectory.appendingPathComponent("Music", isDirectory: true)
        let session = MusicSession(dataDir: root.path, outputRate: AudioHost.rate)
        let audio = session.takeOutput().map { AudioHost(session: session, handle: $0) }
        self.init(session: session) { audio?.apply($0) }
        // AudioHost reports readiness only after AVAudioEngine starts.
        if audio == nil { session.send(action: .outputError) }
    }

    func detailBinding(for origin: MusicTab) -> Binding<Bool> {
        Binding(
            get: { self.showsAlbum(in: origin) },
            set: { if !$0 { self.closeAlbum(from: origin) } }
        )
    }
}

struct MusicRoot: View {
    @Environment(MusicModel.self) private var model

    var body: some View {
        if model.state.connected {
            MusicTabs()
        } else {
            NavigationStack { LoginView() }
        }
    }
}

private struct MusicTabs: View {
    @Environment(MusicModel.self) private var model
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        @Bindable var model = model
        playerTabs
            .onChange(of: model.tab) { _, current in
                // A tab switch isn't a back gesture. Keep the selected
                // playlist and album, including their scroll positions.
                if current == .playlists && model.state.playlists.selected == nil {
                    model.send(.refreshPlaylists)
                }
            }
            .sheet(isPresented: $model.showingPlayer) {
                PlayerSheet().presentationDragIndicator(.visible)
            }
            .safeAreaInset(edge: .top, spacing: 0) { ErrorNotice() }
    }

    @ViewBuilder private var playerTabs: some View {
        // The enabled overload preserves tab and navigation identity when
        // playback starts. An empty accessory would still reserve space.
        #if compiler(>=6.2.1)
        if #available(iOS 26.1, *) {
            tabs(legacyPlayer: false)
                .tabBarMinimizeBehavior(typeSize.isAccessibilitySize || reduceMotion ? .never : .onScrollDown)
                .tabViewBottomAccessory(isEnabled: model.state.nowPlaying != nil) {
                    if let track = model.state.nowPlaying { PlayerAccessory(track: track) }
                }
        } else {
            tabs(legacyPlayer: true)
        }
        #else
        tabs(legacyPlayer: true)
        #endif
    }

    private func tabs(legacyPlayer: Bool) -> some View {
        @Bindable var model = model
        return TabView(selection: $model.tab) {
            section(.library, "Library", "square.stack", legacyPlayer) { LibraryView() }
            section(.playlists, "Playlists", "music.note.list", legacyPlayer) { PlaylistBrowser() }
            section(.discover, "Discover", "safari", legacyPlayer) { DiscoverView() }
            section(.requests, "Requests", "arrow.down.circle", legacyPlayer) { RequestsView() }
            section(.settings, "Settings", "gearshape", legacyPlayer) { SettingsView() }
        }
    }

    private func section<Content: View>(
        _ tab: MusicTab, _ title: LocalizedStringKey, _ icon: String, _ legacyPlayer: Bool,
        @ViewBuilder content: () -> Content
    ) -> some View {
        NavigationStack {
            content()
                .navigationDestination(isPresented: model.detailBinding(for: tab)) {
                    AlbumDetail()
                }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if legacyPlayer, let track = model.state.nowPlaying {
                MiniPlayer(track: track)
                    .padding(.horizontal, 16).padding(.vertical, 8)
                    .background(.bar)
                    .overlay(alignment: .top) { Divider() }
            }
        }
        .tabItem { Label(title, systemImage: icon) }
        .tag(tab)
    }
}

struct ErrorNotice: View {
    @Environment(MusicModel.self) private var model
    var body: some View {
        if let message = model.state.error {
            HStack(spacing: 12) {
                Image(systemName: "exclamationmark.circle").foregroundStyle(.tint).accessibilityHidden(true)
                Text(message).font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
                Button {
                    model.send(.dismissError)
                } label: {
                    Image(systemName: "xmark").frame(width: 44, height: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Dismiss")
            }
            .padding(.leading).padding(.trailing, 4).padding(.vertical, 4)
            .background(.bar)
        }
    }
}
