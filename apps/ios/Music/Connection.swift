import SwiftUI

private extension View {
    func serverEntry() -> some View {
        textInputAutocapitalization(.never).autocorrectionDisabled()
            .keyboardType(.URL).textContentType(.URL)
    }
}

private struct ConnectButton: View {
    let title: String
    let connecting: Bool
    let ready: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                if connecting { ProgressView().controlSize(.small) }
                Text(connecting ? "Connecting…" : title).font(.headline)
            }
            .frame(maxWidth: .infinity, minHeight: 30)
        }
        .musicPrimaryButton()
        .buttonBorderShape(.capsule)
        .disabled(connecting || !ready)
        .listRowInsets(EdgeInsets())
        .listRowBackground(Color.clear)
    }
}

private struct FormHeader: View {
    let title: LocalizedStringKey
    init(_ title: LocalizedStringKey) { self.title = title }
    var body: some View { Text(title).foregroundStyle(Color.supportingText) }
}

private extension Section where Parent == FormHeader, Content: View, Footer == EmptyView {
    init(form title: LocalizedStringKey, @ViewBuilder content: () -> Content) {
        self.init(content: content) { FormHeader(title) }
    }
}

// The system's destructive red is too light for text on a white row.
private struct DestructiveText: ViewModifier {
    @Environment(\.isEnabled) private var enabled

    func body(content: Content) -> some View {
        content.foregroundStyle(enabled ? AnyShapeStyle(Color.music) : AnyShapeStyle(.secondary))
    }
}

private extension View {
    func destructiveText() -> some View { modifier(DestructiveText()) }
}

/// Gives the title the whole row at accessibility sizes. Beside or above it
/// an icon breaks long names and leaves later lines out of line.
private struct RowLabel: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    let title: LocalizedStringKey
    let systemImage: String

    init(_ title: LocalizedStringKey, systemImage: String) {
        self.title = title
        self.systemImage = systemImage
    }

    var body: some View {
        if typeSize.isAccessibilitySize {
            Text(title)
        } else {
            Label(title, systemImage: systemImage)
        }
    }
}

struct LoginView: View {
    private enum Field { case server, user, secret }

    @Environment(MusicModel.self) private var model
    @Environment(\.verticalSizeClass) private var verticalSize
    @Environment(\.dynamicTypeSize) private var typeSize
    @FocusState private var focused: Field?
    @State private var server = ""
    @State private var user = ""
    @State private var secret = ""
    @State private var useKey = false

    private var missing: Field? {
        if server.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return .server }
        if !useKey && user.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return .user }
        if secret.isEmpty || (useKey && secret.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty) {
            return .secret
        }
        return nil
    }

    var body: some View {
        let busy = model.state.connecting
        let saved = model.state.canRetryLogin
        Group {
            if busy && !saved && server.isEmpty {
                VStack(spacing: 18) {
                    if verticalSize != .compact { RecordSleeve() }
                    ProgressView("Connecting to Navidrome…")
                        .multilineTextAlignment(.center)
                        .accessibilityIdentifier("login.restoring")
                }
                .padding()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Color(uiColor: .systemGroupedBackground).ignoresSafeArea())
            } else {
                form(busy: busy, saved: saved)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { ErrorNotice() }
        .navigationTitle(saved ? "Sign in to Navidrome" : "")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                NavigationLink {
                    DiagnosticsView()
                } label: {
                    Label("Diagnostics", systemImage: "doc.text.magnifyingglass")
                }
            }
        }
        .scrollDismissesKeyboard(.interactively)
    }

    private func form(busy: Bool, saved: Bool) -> some View {
        Form {
            if saved {
                // Make room for the error and both recovery actions. Keep
                // fresh sign-in in the same form, with the title in the bar.
                Section(form: "Saved Account") {
                    Button {
                        focused = nil
                        model.send(.retryLogin)
                    } label: {
                        Label("Retry Saved Sign-In", systemImage: "arrow.clockwise")
                    }
                    SignOutButton()
                }
                .disabled(busy)
            } else {
                Section {
                    VStack(spacing: 6) {
                        if verticalSize != .compact { RecordSleeve().padding(.bottom, 6) }
                        Text("Unnamed Music").font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
                        Text("Sign in to Navidrome").font(.body).foregroundStyle(Color.supportingText)
                    }
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity)
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(Color.clear)
                }
            }
            Section {
                TextField(form: "Server address", text: $server, example: "https://music.example.com")
                    .serverEntry().accessibilityLabel("Server address")
                    .focused($focused, equals: .server)
                    .submitLabel(.next).onSubmit { focused = useKey ? .secret : .user }
            } header: {
                FormHeader("Server Address")
            } footer: {
                Text("Use HTTPS and include the path if your server has one.")
                    .foregroundStyle(Color.supportingText)
            }
            .disabled(busy)
            Section {
                if typeSize.isAccessibilitySize {
                    method.pickerStyle(.inline)
                } else {
                    method.pickerStyle(.segmented)
                }
                if !useKey {
                    TextField(form: "Username", text: $user)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                        .textContentType(.username)
                        .focused($focused, equals: .user)
                        .submitLabel(.next).onSubmit { focused = .secret }
                }
                SecureField(form: useKey ? "Navidrome API key" : "Password", text: $secret)
                    .textContentType(useKey ? nil : .password)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    .focused($focused, equals: .secret)
                    .submitLabel(.go).onSubmit(connect)
            }
            .disabled(busy)
            .onChange(of: useKey) { _, _ in
                secret = ""
                if focused != nil && focused != .server {
                    focused = useKey ? .secret : .user
                }
            }
            Section {
                ConnectButton(title: "Connect", connecting: busy, ready: missing == nil, action: connect)
            }
        }
    }

    private var method: some View {
        Picker("Sign in with", selection: $useKey) {
            Text("Password").tag(false)
            Text("API Key").tag(true)
        }
    }

    private func connect() {
        guard !model.state.connecting else { return }
        focused = missing
        guard missing == nil else { return }
        model.session.login(server: server, username: useKey ? nil : user, secret: secret)
        secret = ""
    }
}

private struct RecordSleeve: View {
    var body: some View {
        ZStack(alignment: .trailing) {
            Circle().fill(Color(white: 0.11))
                .overlay {
                    ForEach(0..<6) { band in
                        Circle().strokeBorder(.white.opacity(0.16), lineWidth: 0.5)
                            .padding(CGFloat(2 + band * 2))
                    }
                    Circle().fill(.tint).frame(width: 16)
                }
                .frame(width: 48, height: 48)
            RoundedRectangle(cornerRadius: 5, style: .continuous)
                .fill(Color(uiColor: .systemRed).gradient)
                .overlay {
                    Image(systemName: "waveform").font(.system(size: 24, weight: .bold))
                        .foregroundStyle(.white)
                }
                .frame(width: 50, height: 50)
                .padding(.trailing, 19)
        }
        .rotationEffect(.degrees(-12))
        .frame(width: 72, height: 64)
        .accessibilityHidden(true)
    }
}

private struct SignOutButton: View {
    @Environment(MusicModel.self) private var model
    @State private var signingOut = false

    var body: some View {
        Button("Sign Out of Navidrome", role: .destructive) { signingOut = true }
            .destructiveText()
            .confirmationDialog("Sign out of Navidrome?", isPresented: $signingOut, titleVisibility: .visible) {
                Button("Sign Out", role: .destructive) { model.send(.signOut) }
            } message: {
                Text(model.state.connected
                     ? "Playback will stop and saved server credentials will be removed."
                     : "Saved Navidrome and Lidarr credentials will be removed from this device.")
            }
    }
}

/// Belongs to this iPhone, so sign-in follows it before there is an account.
enum AppAppearance: String, CaseIterable {
    static let key = "appearance"
    case system = "System", light = "Light", dark = "Dark"

    var scheme: ColorScheme? {
        switch self {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}

private extension QualityOption {
    var title: String { kbps.map { "\($0) kbps" } ?? "Original" }
}

private extension AppSnapshot {
    /// Counted like the limits, so a full cache reads the same as its limit.
    var savedCovers: String {
        if clearingCovers { return "Clearing…" }
        guard let coverBytes else { return "Measuring…" }
        return coverBytes == 0 ? "None" : Int64(coverBytes).formatted(.byteCount(style: .memory))
    }
}

struct SettingsView: View {
    @Environment(MusicModel.self) private var model
    @AppStorage(AppAppearance.key) private var appearance = AppAppearance.system

    private var lidarrStatus: String {
        if model.state.lidarrConnecting { return "Connecting…" }
        if model.state.lidarrConnected { return "Connected" }
        if model.state.canRetryLidarr { return "Unavailable" }
        return "Set Up"
    }

    var body: some View {
        Form {
            Section(form: "Appearance") {
                Picker(selection: $appearance) {
                    ForEach(AppAppearance.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                } label: {
                    RowLabel("Light or Dark", systemImage: "circle.lefthalf.filled")
                }
            }
            Section {
                Picker(selection: model.setting(\.quality) { .quality(quality: $0) }) {
                    ForEach(model.qualities, id: \.quality) { Text($0.title).tag($0.quality) }
                } label: {
                    RowLabel("Streaming Quality", systemImage: "waveform")
                }
                Picker(selection: model.setting(\.leveling) { .leveling(mode: $0) }) {
                    Text("Off").tag(VolumeLeveling.off)
                    Text("Song").tag(VolumeLeveling.song)
                    Text("Album").tag(VolumeLeveling.album)
                } label: {
                    RowLabel("Volume Leveling", systemImage: "speaker.wave.2")
                }
                Toggle(isOn: model.setting(\.askReplace) { .askReplace(on: $0) }) {
                    RowLabel("Ask Before Replacing Queue", systemImage: "list.bullet")
                }
                Toggle(isOn: model.setting(\.reportPlays) { .reportPlays(on: $0) }) {
                    RowLabel("Count Plays on Navidrome", systemImage: "chart.bar")
                }
            } header: {
                FormHeader("Playback")
            } footer: {
                Text("From the next song, Navidrome converts files above your limit to MP3. Leveling uses ReplayGain tags. Album keeps the volume differences between songs. The queue warning protects songs you added. Plays count after half a song or four minutes. Navidrome shares them with linked services such as Last.fm.")
                    .foregroundStyle(Color.supportingText)
            }
            Section(form: "Servers") {
                NavigationLink {
                    NavidromeSettings()
                } label: {
                    LabeledContent {
                        Text("Connected").foregroundStyle(Color.supportingText)
                    } label: {
                        RowLabel("Navidrome", systemImage: "music.note.house")
                    }
                }
                NavigationLink {
                    LidarrSettings()
                } label: {
                    LabeledContent {
                        Text(lidarrStatus).foregroundStyle(Color.supportingText)
                    } label: {
                        RowLabel("Lidarr", systemImage: "arrow.down.circle")
                    }
                }
            }
            Section(form: "Storage") {
                NavigationLink {
                    CoverSettings()
                } label: {
                    LabeledContent {
                        Text(model.state.savedCovers).foregroundStyle(Color.supportingText)
                    } label: {
                        RowLabel("Saved Covers", systemImage: "photo.stack")
                    }
                }
            }
            Section(form: "Unnamed Music") {
                NavigationLink {
                    DiagnosticsView()
                } label: {
                    RowLabel("Diagnostics", systemImage: "doc.text.magnifyingglass")
                }
                LabeledContent {
                    Text(model.version).monospacedDigit().foregroundStyle(Color.supportingText)
                        .textSelection(.enabled)
                } label: {
                    RowLabel("Version", systemImage: "info.circle")
                }
            }
            Section { SignOutButton() }
        }
        .navigationTitle("Settings")
        .onAppear { model.send(.measureCovers) }
    }
}

private struct NavidromeSettings: View {
    @Environment(MusicModel.self) private var model

    private func detail(_ title: LocalizedStringKey, _ value: String) -> some View {
        LabeledContent(title) {
            Text(value).foregroundStyle(Color.supportingText).textSelection(.enabled)
        }
    }

    var body: some View {
        Form {
            if let account = model.state.account {
                Section {
                    detail("Address", account.server)
                    if let username = account.username {
                        detail("Username", username)
                    } else {
                        detail("Signed In With", "API Key")
                    }
                    if let version = account.version { detail("Version", version) }
                }
            }
        }
        .navigationTitle("Navidrome").navigationBarTitleDisplayMode(.inline)
    }
}

private struct CoverSettings: View {
    @Environment(MusicModel.self) private var model

    var body: some View {
        Form {
            Section {
                LabeledContent("On This iPhone") {
                    Text(model.state.savedCovers).foregroundStyle(Color.supportingText)
                }
                Button("Clear Saved Covers", role: .destructive) { model.send(.clearCovers) }
                    .destructiveText()
                    .disabled(model.state.clearingCovers || (model.state.coverBytes ?? 0) == 0)
            } footer: {
                Text("Covers load from Navidrome again when you need them.")
                    .foregroundStyle(Color.supportingText)
            }
            Section {
                Picker("Space for Covers", selection: model.setting(\.coverLimit) { .coverLimit(mib: $0) }) {
                    ForEach(model.coverLimits, id: \.self) { mib in
                        Text(mib < 1024 ? "\(mib) MB" : "\(mib / 1024) GB").tag(mib)
                    }
                }
                .pickerStyle(.inline).labelsHidden()
            } header: {
                FormHeader("Space for Covers")
            } footer: {
                Text("Covers you haven’t seen for longest go first when it is full.")
                    .foregroundStyle(Color.supportingText)
            }
        }
        .navigationTitle("Saved Covers").navigationBarTitleDisplayMode(.inline)
    }
}

// Settings, Discover and Requests all push this same editor. Back returns
// to the screen where the listener needed Lidarr.
struct LidarrSettings: View {
    private enum Field { case server, key, root }

    @Environment(MusicModel.self) private var model
    @FocusState private var focused: Field?
    @State private var server = ""
    @State private var key = ""
    @State private var root = ""
    @State private var disconnecting = false

    private var disconnectButton: some View {
        let saved = model.state.canRetryLidarr
        return Button(saved ? "Forget Saved Connection" : "Disconnect Lidarr", role: .destructive) {
            disconnecting = true
        }
        .destructiveText()
        .confirmationDialog(saved ? "Forget saved Lidarr connection?" : "Disconnect Lidarr?",
                            isPresented: $disconnecting, titleVisibility: .visible) {
            Button(saved ? "Forget" : "Disconnect", role: .destructive) { model.send(.disconnectLidarr) }
        } message: {
            Text("The saved key will be removed. Requests already sent to Lidarr will keep running.")
        }
    }

    var body: some View {
        let busy = model.state.lidarrConnecting
        Form {
            if model.state.lidarrConnected {
                Section {
                    Label("Connected to Lidarr", systemImage: "checkmark.circle")
                } footer: {
                    Text("Choose an album in Discover and follow its progress in Requests.")
                        .foregroundStyle(Color.supportingText)
                }
                Section { disconnectButton }
            } else {
                if model.state.canRetryLidarr {
                    Section(form: "Saved Connection") {
                        Button {
                            focused = nil
                            model.send(.retryLidarr)
                        } label: {
                            Label("Retry Connection", systemImage: "arrow.clockwise")
                        }
                        disconnectButton
                    }
                    .disabled(busy)
                }
                Section {
                    TextField(form: "Lidarr server address", text: $server, example: "https://lidarr.example.com")
                        .serverEntry().accessibilityLabel("Lidarr server address")
                        .focused($focused, equals: .server)
                        .submitLabel(.next).onSubmit { focused = .key }
                    SecureField(form: "Lidarr API key", text: $key)
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                        .focused($focused, equals: .key)
                        .submitLabel(.go).onSubmit(connect)
                } header: {
                    FormHeader("Server Address and API Key")
                } footer: {
                    Text("Connect Lidarr to request albums from Discover.")
                        .foregroundStyle(Color.supportingText)
                }
                .disabled(busy)
                Section {
                    TextField(form: "Folder path", text: $root)
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                        .focused($focused, equals: .root)
                        .submitLabel(.go).onSubmit(connect)
                } header: {
                    FormHeader("Root Folder")
                } footer: {
                    Text("If Lidarr has more than one root folder, enter the full path. New artists use that folder’s default profiles.")
                        .foregroundStyle(Color.supportingText)
                }
                .disabled(busy)
                Section {
                    ConnectButton(title: "Connect Lidarr", connecting: busy, ready: missing == nil, action: connect)
                }
            }
        }
        .navigationTitle("Lidarr").navigationBarTitleDisplayMode(.inline)
        .onChange(of: model.state.lidarrConnected) { _, connected in
            if connected {
                server = ""
                root = ""
                key = ""
            }
        }
        .scrollDismissesKeyboard(.interactively)
    }

    private var missing: Field? {
        if server.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return .server }
        if key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return .key }
        return nil
    }

    private func connect() {
        guard !model.state.lidarrConnecting else { return }
        focused = missing
        guard missing == nil else { return }
        model.session.connectLidarr(server: server, key: key, root: root)
        key = ""
    }
}
