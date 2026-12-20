import SwiftUI

extension View {
    fileprivate func serverEntry() -> some View {
        textInputAutocapitalization(.never).autocorrectionDisabled()
            .keyboardType(.URL).textContentType(.URL)
    }
}

struct LoginView: View {
    @EnvironmentObject private var model: MusicModel
    @State private var server = ""
    @State private var user = ""
    @State private var secret = ""
    @State private var useKey = false

    var body: some View {
        Form {
            Section {
                TextField("https://music.example.com", text: $server)
                    .serverEntry().accessibilityLabel("Server address")
            } header: {
                Text("Navidrome server")
            } footer: {
                Text("Include the base path if your server uses one. Use HTTPS to protect your login.")
            }
            Section {
                Picker("Sign in with", selection: $useKey) {
                    Text("Password").tag(false)
                    Text("API key").tag(true)
                }
                .pickerStyle(.segmented)
                .onChange(of: useKey) { _, _ in secret = "" }
                if !useKey {
                    TextField("Username", text: $user)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                        .textContentType(.username)
                }
                SecureField(useKey ? "Navidrome API key" : "Password", text: $secret)
                    .textContentType(useKey ? nil : .password)
                    .submitLabel(.go).onSubmit(connect)
            }
            Section {
                Button(action: connect) {
                    HStack {
                        if model.state.connecting { ProgressView() }
                        Text(model.state.connecting ? "Connecting…" : "Connect")
                            .fontWeight(.semibold)
                    }
                    .frame(maxWidth: .infinity, minHeight: 44)
                }
                .disabled(model.state.connecting)
            }
            DiagnosticsSection(version: model.version)
        }
        .navigationTitle("Connect to Navidrome")
        .scrollDismissesKeyboard(.interactively)
    }

    private func connect() {
        guard !model.state.connecting else { return }
        model.session.login(server: server, username: useKey ? nil : user, secret: secret)
        secret = ""
    }
}

struct SettingsView: View {
    @EnvironmentObject private var model: MusicModel
    @State private var server = ""
    @State private var key = ""
    @State private var root = ""
    @State private var signingOut = false

    var body: some View {
        Form {
            Section {
                if model.state.lidarrConnected {
                    Label("Connected to Lidarr", systemImage: "checkmark.circle")
                    Button("Disconnect Lidarr", role: .destructive) { model.send(.disconnectLidarr) }
                } else {
                    TextField("https://lidarr.example.com", text: $server)
                        .serverEntry().accessibilityLabel("Lidarr server address")
                    SecureField("Lidarr API key", text: $key)
                    TextField("Root folder", text: $root)
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                    Button(model.state.lidarrConnecting ? "Connecting…" : "Connect Lidarr") {
                        model.session.connectLidarr(server: server, key: key, root: root)
                        key = ""
                    }.disabled(model.state.lidarrConnecting)
                }
            } header: {
                Text("Lidarr")
            } footer: {
                if !model.state.lidarrConnected {
                    Text(
                        "With multiple root folders, enter the full path as it appears in Lidarr. The folder’s default profiles apply to new artists."
                    )
                }
            }
            DiagnosticsSection(version: model.version)
            Section {
                Button("Sign out of Navidrome", role: .destructive) { signingOut = true }
            }
        }
        .navigationTitle("Settings")
        .scrollDismissesKeyboard(.interactively)
        .confirmationDialog("Sign out of Navidrome?", isPresented: $signingOut) {
            Button("Sign out", role: .destructive) { model.send(.signOut) }
        } message: {
            Text("Playback will stop and saved server credentials will be removed.")
        }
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

struct DiagnosticsView: View {
    @EnvironmentObject private var model: MusicModel
    @State private var events = ""
    @State private var filter = ""
    @State private var export: URL?

    private var display: String {
        events.split(separator: "\n").dropFirst(2).reversed()
            .filter { filter.isEmpty || $0.localizedCaseInsensitiveContains(filter) }
            .joined(separator: "\n")
    }

    var body: some View {
        ScrollView {
            Text(display).font(.system(.caption, design: .monospaced))
                .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding()
        }
        .navigationTitle("Diagnostics").navigationBarTitleDisplayMode(.inline)
        .searchable(text: $filter, prompt: "Filter events")
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button("Refresh", systemImage: "arrow.clockwise", action: refresh)
                if let export {
                    ShareLink(item: export) { Label("Export log", systemImage: "square.and.arrow.up") }
                } else {
                    ShareLink(item: events) { Label("Export log", systemImage: "square.and.arrow.up") }
                }
            }
        }
        .onAppear(perform: refresh)
    }

    private func refresh() {
        let text = model.session.diagnostics()
        events = text
        let file = URL.temporaryDirectory.appendingPathComponent("Unnamed-Music-Diagnostics.txt")
        export = nil
        Task {
            let saved = await Task.detached(priority: .utility) {
                do {
                    try text.write(to: file, atomically: true, encoding: .utf8)
                    return true
                } catch { return false }
            }.value
            if saved { export = file }
        }
    }
}
