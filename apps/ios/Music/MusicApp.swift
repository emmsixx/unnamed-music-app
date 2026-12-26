import SwiftUI

@main
@MainActor
struct MusicApp: App {
    @State private var model = MusicModel()
    @AppStorage(AppAppearance.key) private var appearance = AppAppearance.system
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            MusicRoot()
                .environment(model)
                .tint(.music)
                .preferredColorScheme(appearance.scheme)
                .task { await model.observe() }
                // A notice can appear in both a sheet and its parent. Announce
                // each new failure once without moving VoiceOver focus.
                .onChange(of: model.state.error, initial: true) { _, error in
                    if let error { AccessibilityNotification.Announcement(error).post() }
                }
                .onChange(of: model.state.playlists.error) { _, error in
                    if let error { AccessibilityNotification.Announcement(error).post() }
                }
                .onChange(of: phase) { _, next in
                    if next != .inactive { model.send(.foreground(active: next == .active)) }
                }
        }
    }
}

extension Color {
    // Use the more legible system red for small titles and tinted controls.
    static let music = Color(uiColor: UIColor { traits in
        UIColor.systemRed.resolvedColor(with: traits.modifyingTraits { $0.accessibilityContrast = .high })
    })
    // Prominent buttons have white labels in both appearances.
    static let musicFill = Color(uiColor: UIColor.systemRed.resolvedColor(with: UITraitCollection { traits in
        traits.userInterfaceStyle = .light
        traits.accessibilityContrast = .high
    }))

    // System placeholders can be hard to read on a grouped form. Keep
    // prompts and small details distinct from both entered text and dimmed
    // controls, including when Increase Contrast is enabled.
    static let supportingText = Color(uiColor: UIColor { traits in
        UIColor.label.resolvedColor(with: traits)
            .withAlphaComponent(traits.accessibilityContrast == .high ? 0.80 : 0.62)
    })
}

extension View {
    func musicPrimaryButton() -> some View {
        buttonStyle(.borderedProminent).controlSize(.large).tint(.musicFill)
    }
}

extension TextField where Label == Text {
    init(form title: LocalizedStringKey, text: Binding<String>, example: LocalizedStringKey? = nil) {
        self.init(title, text: text, prompt: Text(example ?? title).foregroundStyle(Color.supportingText))
    }
}

extension SecureField where Label == Text {
    init(form title: LocalizedStringKey, text: Binding<String>) {
        self.init(title, text: text, prompt: Text(title).foregroundStyle(Color.supportingText))
    }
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

    /// Shows what the core confirmed and sends what the listener picks.
    func setting<Value>(
        _ current: KeyPath<AppSnapshot, Value>, _ change: @escaping (Value) -> Action
    ) -> Binding<Value> {
        Binding(get: { self.state[keyPath: current] }, set: { self.send(change($0)) })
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
    @Namespace private var playerTransition
    @State private var artwork = PlayerArtwork()
    @State private var asking = false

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
            .sheet(item: $model.playerSource) { source in
                if #available(iOS 18.0, *), !reduceMotion {
                    PlayerSheet()
                        .presentationDragIndicator(.visible)
                        .navigationTransition(.zoom(sourceID: source, in: playerTransition))
                } else {
                    PlayerSheet().presentationDragIndicator(.visible)
                }
            }
            .environment(artwork)
            .task(id: model.state.nowPlaying?.cover) {
                await artwork.load(model.state.nowPlaying?.cover)
            }
            .safeAreaInset(edge: .top, spacing: 0) { ErrorNotice() }
            .onChange(of: model.state.replacing) { _, question in asking = question != nil }
            .alert("Replace Your Queue?", isPresented: $asking) {
                Button("Replace") { answerReplace(true) }
                Button("Cancel", role: .cancel) { answerReplace(false) }
            } message: {
                Text("The songs you added to it will be removed.")
            }
    }

    // A second tap can replace the question while the alert opens, and an
    // open alert keeps its buttons. Answer whichever is current.
    private func answerReplace(_ replace: Bool) {
        guard let question = model.state.replacing else { return }
        model.send(.replaceQueue(question: question, replace: replace))
    }

    @ViewBuilder private var playerTabs: some View {
        // The enabled overload preserves tab and navigation identity when
        // playback starts. An empty accessory would still reserve space.
        #if compiler(>=6.2.1)
        if #available(iOS 26.1, *) {
            tabs(legacyPlayer: false)
                .tabBarMinimizeBehavior(typeSize.isAccessibilitySize || reduceMotion ? .never : .onScrollDown)
                .tabViewBottomAccessory(isEnabled: model.state.nowPlaying != nil) {
                    if let track = model.state.nowPlaying {
                        PlayerAccessory(track: track, namespace: playerTransition)
                    }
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
                    AlbumDetail(origin: tab)
                }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if legacyPlayer, let track = model.state.nowPlaying {
                MiniPlayer(track: track, source: .bar(tab), namespace: playerTransition)
                    .padding(.vertical, 6)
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
