import SwiftUI

extension View {
    fileprivate func serverEntry() -> some View {
        textInputAutocapitalization(.never).autocorrectionDisabled()
            .keyboardType(.URL).textContentType(.URL)
    }
}

struct LoginView: View {
    private enum Field { case server, user, secret }

    @Environment(MusicModel.self) private var model
    @FocusState private var focused: Field?
    @State private var server = ""
    @State private var user = ""
    @State private var secret = ""
    @State private var useKey = false

    private var heading: some View {
        HStack(spacing: 14) {
            RecordSleeve()
            Text("Connect to Navidrome")
                .font(.title2.bold()).foregroundStyle(.primary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
        }
        .textCase(nil)
    }

    var body: some View {
        let busy = model.state.connecting
        let saved = model.state.canRetryLogin
        Form {
            if saved {
                Section {
                    Button {
                        focused = nil
                        model.send(.retryLogin)
                    } label: {
                        Label("Retry saved sign-in", systemImage: "arrow.clockwise")
                    }
                    SignOutButton()
                } header: {
                    heading
                }
                .disabled(busy)
            }
            Section {
                TextField("https://music.example.com", text: $server)
                    .serverEntry().accessibilityLabel("Server address")
                    .focused($focused, equals: .server)
                    .submitLabel(.next).onSubmit { focused = useKey ? .secret : .user }
            } header: {
                VStack(alignment: .leading, spacing: 20) {
                    if !saved { heading }
                    Text("Server address")
                }
            } footer: {
                Text("Include any path after the server name. Use HTTPS to protect your login.")
            }
            .disabled(busy)
            Section {
                Picker("Sign in with", selection: $useKey) {
                    Text("Password").tag(false)
                    Text("API key").tag(true)
                }
                .pickerStyle(.segmented)
                .onChange(of: useKey) { _, _ in
                    secret = ""
                    if focused != nil && focused != .server {
                        focused = useKey ? .secret : .user
                    }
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
            Section {
                Button(action: connect) {
                    HStack {
                        if busy { ProgressView() }
                        Text(busy ? "Connecting…" : "Connect")
                            .fontWeight(.semibold)
                    }
                    .frame(maxWidth: .infinity, minHeight: 30)
                }
                .buttonStyle(.borderedProminent).buttonBorderShape(.capsule).controlSize(.large)
                .disabled(busy)
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
            }
            DiagnosticsSection(version: model.version)
        }
        .navigationTitle("Unnamed Music").navigationBarTitleDisplayMode(.inline)
        .scrollDismissesKeyboard(.interactively)
    }

    private func connect() {
        guard !model.state.connecting else { return }
        if server.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            focused = .server
            return
        }
        if !useKey && user.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            focused = .user
            return
        }
        if secret.isEmpty || (useKey && secret.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty) {
            focused = .secret
            return
        }
        focused = nil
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
        Button("Sign out of Navidrome", role: .destructive) { signingOut = true }
            .confirmationDialog("Sign out of Navidrome?", isPresented: $signingOut, titleVisibility: .visible) {
                Button("Sign out", role: .destructive) { model.send(.signOut) }
            } message: {
                Text(model.state.connected
                     ? "Playback will stop and saved server credentials will be removed."
                     : "Saved Navidrome and Lidarr credentials will be removed from this device.")
            }
    }
}

struct SettingsView: View {
    private enum Field { case server, key, root }

    @Environment(MusicModel.self) private var model
    @FocusState private var focused: Field?
    @State private var server = ""
    @State private var key = ""
    @State private var root = ""
    @State private var disconnecting = false

    private var disconnectButton: some View {
        let saved = model.state.canRetryLidarr
        return Button(saved ? "Forget saved connection" : "Disconnect Lidarr", role: .destructive) {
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
        Form {
            Section {
                if model.state.lidarrConnected {
                    Label("Connected to Lidarr", systemImage: "checkmark.circle.fill")
                    disconnectButton
                } else {
                    if model.state.canRetryLidarr {
                        Button {
                            focused = nil
                            model.send(.retryLidarr)
                        } label: {
                            Label("Retry saved connection", systemImage: "arrow.clockwise")
                        }
                        disconnectButton
                    }
                    TextField("https://lidarr.example.com", text: $server)
                        .serverEntry().accessibilityLabel("Lidarr server address")
                        .focused($focused, equals: .server)
                        .submitLabel(.next).onSubmit { focused = .key }
                    SecureField("Lidarr API key", text: $key)
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                        .focused($focused, equals: .key)
                        .submitLabel(.go).onSubmit(connect)
                    TextField("Root folder (if needed)", text: $root)
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                        .focused($focused, equals: .root)
                        .submitLabel(.go).onSubmit(connect)
                    Button(model.state.lidarrConnecting ? "Connecting…" : "Connect Lidarr", action: connect)
                }
            } header: {
                Text("Lidarr")
            } footer: {
                if !model.state.lidarrConnected {
                    Text(
                        "If you have multiple root folders, enter the full path from Lidarr. New artists use that folder’s default profiles."
                    )
                }
            }
            .disabled(model.state.lidarrConnecting)
            DiagnosticsSection(version: model.version)
            Section { SignOutButton() }
        }
        .navigationTitle("Settings")
        .onChange(of: model.state.lidarrConnected) { _, connected in
            if connected {
                server = ""
                root = ""
                key = ""
            }
        }
        .scrollDismissesKeyboard(.interactively)
    }

    private func connect() {
        guard !model.state.lidarrConnecting else { return }
        guard !server.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            focused = .server
            return
        }
        guard !key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            focused = .key
            return
        }
        focused = nil
        model.session.connectLidarr(server: server, key: key, root: root)
        key = ""
    }
}

private struct DiagnosticsSection: View {
    let version: String

    var body: some View {
        Section {
            NavigationLink {
                DiagnosticsView()
            } label: {
                Label("Diagnostics", systemImage: "doc.text.magnifyingglass")
            }
            LabeledContent("Version", value: version)
        }
    }
}
