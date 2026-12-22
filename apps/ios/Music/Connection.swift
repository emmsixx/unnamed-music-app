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
        .buttonStyle(.borderedProminent)
        .controlSize(.large)
        .buttonBorderShape(.capsule)
        .disabled(connecting || !ready)
        .listRowInsets(EdgeInsets())
        .listRowBackground(Color.clear)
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
        Form {
            Section {
                VStack(spacing: 6) {
                    if verticalSize != .compact { RecordSleeve().padding(.bottom, 6) }
                    Text("Unnamed Music").font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
                    Text("Sign in to Navidrome").font(.body).foregroundStyle(.secondary)
                }
                .multilineTextAlignment(.center)
                .frame(maxWidth: .infinity)
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
            }
            if model.state.canRetryLogin {
                Section("Saved Account") {
                    Button {
                        focused = nil
                        model.send(.retryLogin)
                    } label: {
                        Label("Retry Saved Sign-In", systemImage: "arrow.clockwise")
                    }
                    SignOutButton()
                }
                .disabled(busy)
            }
            Section {
                TextField("https://music.example.com", text: $server)
                    .serverEntry().accessibilityLabel("Server address")
                    .focused($focused, equals: .server)
                    .submitLabel(.next).onSubmit { focused = useKey ? .secret : .user }
            } header: {
                Text("Server Address")
            } footer: {
                Text("Use HTTPS and include the path if your server has one.")
            }
            .disabled(busy)
            Section {
                if typeSize.isAccessibilitySize {
                    method.pickerStyle(.inline)
                } else {
                    method.pickerStyle(.segmented)
                }
                if !useKey {
                    TextField("Username", text: $user)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                        .textContentType(.username)
                        .focused($focused, equals: .user)
                        .submitLabel(.next).onSubmit { focused = .secret }
                }
                SecureField(useKey ? "Navidrome API key" : "Password", text: $secret)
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
        .safeAreaInset(edge: .top, spacing: 0) { ErrorNotice() }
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
            .confirmationDialog("Sign out of Navidrome?", isPresented: $signingOut, titleVisibility: .visible) {
                Button("Sign Out", role: .destructive) { model.send(.signOut) }
            } message: {
                Text(model.state.connected
                     ? "Playback will stop and saved server credentials will be removed."
                     : "Saved Navidrome and Lidarr credentials will be removed from this device.")
            }
    }
}

struct SettingsView: View {
    @Environment(MusicModel.self) private var model

    private var lidarrStatus: String {
        if model.state.lidarrConnecting { return "Connecting…" }
        if model.state.lidarrConnected { return "Connected" }
        if model.state.canRetryLidarr { return "Unavailable" }
        return "Set Up"
    }

    var body: some View {
        Form {
            Section("Servers") {
                LabeledContent {
                    Text("Connected")
                } label: {
                    Label("Navidrome", systemImage: "music.note.house")
                }
                NavigationLink {
                    LidarrSettings()
                } label: {
                    LabeledContent {
                        Text(lidarrStatus)
                    } label: {
                        Label("Lidarr", systemImage: "arrow.down.circle")
                    }
                }
            }
            Section("Unnamed Music") {
                NavigationLink {
                    DiagnosticsView()
                } label: {
                    Label("Diagnostics", systemImage: "doc.text.magnifyingglass")
                }
                LabeledContent {
                    Text(model.version).monospacedDigit().textSelection(.enabled)
                } label: {
                    Label("Version", systemImage: "info.circle")
                }
            }
            Section { SignOutButton() }
        }
        .navigationTitle("Settings")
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
                }
                Section { disconnectButton }
            } else {
                if model.state.canRetryLidarr {
                    Section("Saved Connection") {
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
                    TextField("https://lidarr.example.com", text: $server)
                        .serverEntry().accessibilityLabel("Lidarr server address")
                        .focused($focused, equals: .server)
                        .submitLabel(.next).onSubmit { focused = .key }
                    SecureField("Lidarr API key", text: $key)
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                        .focused($focused, equals: .key)
                        .submitLabel(.go).onSubmit(connect)
                } header: {
                    Text("Server Address and API Key")
                } footer: {
                    Text("Connect Lidarr to request albums from Discover.")
                }
                .disabled(busy)
                Section {
                    TextField("Folder path", text: $root)
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                        .focused($focused, equals: .root)
                        .submitLabel(.go).onSubmit(connect)
                } header: {
                    Text("Root Folder")
                } footer: {
                    Text("If Lidarr has more than one root folder, enter the full path. New artists use that folder’s default profiles.")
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
