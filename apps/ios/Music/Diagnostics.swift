import CoreTransferable
import SwiftUI
import UniformTypeIdentifiers

// The share sheet consumes this immutable export on demand. No second
// refresh can replace a file that another activity is still reading.
private struct LogExport: Transferable {
    let log: LogSnapshot

    static var transferRepresentation: some TransferRepresentation {
        DataRepresentation(exportedContentType: .utf8PlainText) { item in
            Data(item.log.text().utf8)
        }
        .suggestedFileName("Unnamed-Music-Diagnostics.txt")
    }
}

private struct LogPage {
    let log: LogSnapshot
    var indices: [UInt32]

    init(log: LogSnapshot, filter: String) {
        self.log = log
        indices = log.matching(filter: filter)
    }
}

struct DiagnosticsView: View {
    @Environment(MusicModel.self) private var model
    @State private var page: LogPage?
    @State private var filter = ""

    var body: some View {
        List {
            if let page, !page.indices.isEmpty {
                Section {
                    ForEach(page.indices, id: \.self) { index in
                        DiagnosticRow(log: page.log, index: index)
                    }
                } header: {
                    let count = page.indices.count
                    ViewThatFits(in: .horizontal) {
                        HStack {
                            Text(count == 1 ? "1 event" : "\(count) events").fixedSize()
                            Spacer(minLength: 12)
                            Text("Newest first · UTC").fixedSize()
                        }
                        VStack(alignment: .leading, spacing: 3) {
                            Text(count == 1 ? "1 event" : "\(count) events")
                            Text("Newest first · UTC")
                        }
                    }
                    .textCase(nil)
                    .foregroundStyle(Color.supportingText)
                } footer: {
                    Text("Unnamed Music \(model.version)\nExports include the full log. Server addresses, credentials and track names are excluded.")
                        .foregroundStyle(Color.supportingText)
                }
            }
        }
        .listStyle(.plain)
        .overlay {
            if let page, page.indices.isEmpty {
                if filter.isEmpty {
                    ContentUnavailableView("No events yet", systemImage: "doc.text")
                } else {
                    ContentUnavailableView.search(text: filter)
                }
            }
        }
        .navigationTitle("Diagnostics")
        .navigationBarTitleDisplayMode(.inline)
        .scrollDismissesKeyboard(.interactively)
        .searchable(text: $filter, prompt: "Filter events")
        .onChange(of: filter) { _, query in
            if let log = page?.log {
                page?.indices = log.matching(filter: query)
            }
        }
        .refreshable { refresh() }
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button("Refresh", systemImage: "arrow.clockwise", action: refresh)
                if let page {
                    ShareLink(item: LogExport(log: page.log), preview: SharePreview("Unnamed Music Diagnostics")) {
                        Label("Export log", systemImage: "square.and.arrow.up")
                    }
                    .accessibilityHint("Shares all events, including those hidden by the filter.")
                }
            }
        }
        .onAppear(perform: refresh)
    }

    private func refresh() {
        page = LogPage(log: model.session.logSnapshot(), filter: filter)
    }
}

// Keep the list's identity and row count cheap. Only a visible row
// crosses the bridge for formatted strings, even with all 600 events.
private struct DiagnosticRow: View {
    let log: LogSnapshot
    let index: UInt32

    var body: some View {
        if let event = log.at(index: index) {
            VStack(alignment: .leading, spacing: 5) {
                let name = Text(event.title).font(.body.weight(.medium))
                if event.value.isEmpty {
                    name
                } else {
                    fitted(name, Text(event.value).font(.subheadline.monospacedDigit()))
                }
                fitted(
                    Text(event.service).font(.caption),
                    Text(event.utc).font(.system(.caption, design: .monospaced))
                )
                .foregroundStyle(Color.supportingText)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.vertical, 4)
            .textSelection(.enabled)
            .accessibilityElement(children: .combine)
        }
    }

    private func fitted(_ left: Text, _ right: Text) -> some View {
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                left.fixedSize()
                Spacer(minLength: 0)
                right.fixedSize()
            }
            VStack(alignment: .leading, spacing: 3) {
                left
                right
            }
            .fixedSize(horizontal: false, vertical: true)
        }
    }
}
