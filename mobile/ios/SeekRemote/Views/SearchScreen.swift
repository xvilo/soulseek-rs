import SwiftUI

struct SearchScreen: View {
    @Environment(SessionModel.self) private var model
    @State private var query = ""
    @State private var path: [UInt32] = []

    var body: some View {
        NavigationStack(path: $path) {
            List {
                ForEach(model.searches.reversed(), id: \.id) { search in
                    NavigationLink(value: search.id) {
                        HStack {
                            Text(search.query)
                            Spacer()
                            Text("\(search.resultCount)").foregroundStyle(.secondary).monospacedDigit()
                        }
                    }
                    .swipeActions {
                        Button("Close", role: .destructive) { model.closeSearch(search.id) }
                    }
                }
            }
            .overlay {
                if model.searches.isEmpty {
                    ContentUnavailableView("Search the network", systemImage: "magnifyingglass",
                                           description: Text("Results come in for a while after you search."))
                }
            }
            .searchable(text: $query, prompt: "Artist, album or file")
            .onSubmit(of: .search) {
                let trimmed = query.trimmingCharacters(in: .whitespaces)
                guard !trimmed.isEmpty, let id = model.search(trimmed) else { return }
                query = ""
                path = [id]
            }
            .navigationTitle("Search")
            .navigationDestination(for: UInt32.self) { id in
                ResultsScreen(searchId: id)
            }
        }
    }
}

struct ResultsScreen: View {
    @Environment(SessionModel.self) private var model
    let searchId: UInt32
    @State private var losslessOnly = false
    @State private var freeSlotsOnly = false

    private var results: [ResultView] {
        _ = model.revision
        return model.results(for: searchId)
            .filter { !losslessOnly || $0.file.quality == .lossless }
            .filter { !freeSlotsOnly || $0.slotFree }
            .sorted { ($0.slotFree ? 1 : 0, $0.avgSpeed) > ($1.slotFree ? 1 : 0, $1.avgSpeed) }
    }

    private var title: String {
        model.searches.first { $0.id == searchId }?.query ?? "Results"
    }

    var body: some View {
        List(results, id: \.self) { result in
            ResultRow(result: result)
                .contextMenu {
                    Button("Download", systemImage: "arrow.down") { model.download(result) }
                    Button("Download folder", systemImage: "folder") { model.downloadFolder(result) }
                }
                .swipeActions(edge: .trailing) {
                    Button("Download", systemImage: "arrow.down") { model.download(result) }
                        .tint(.accentColor)
                }
        }
        .overlay {
            if results.isEmpty {
                ContentUnavailableView("No results yet", systemImage: "hourglass")
            }
        }
        .toolbar {
            Menu {
                Toggle("Lossless only", isOn: $losslessOnly)
                Toggle("Free upload slot", isOn: $freeSlotsOnly)
            } label: {
                Image(systemName: "line.3.horizontal.decrease.circle")
            }
        }
        .navigationTitle(title)
    }
}

struct ResultRow: View {
    let result: ResultView

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(result.file.name).lineLimit(2)
            Text(result.file.folder).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            HStack(spacing: 8) {
                QualityTag(file: result.file)
                Text(Format.bytes(result.file.size))
                if let duration = result.file.durationSecs {
                    Text(Format.duration(duration))
                }
                Spacer()
                Text(result.username).lineLimit(1)
                Image(systemName: result.slotFree ? "circle.fill" : "clock")
                    .foregroundStyle(result.slotFree ? .green : .orange)
                    .imageScale(.small)
            }
            .font(.caption)
            .foregroundStyle(.secondary)
        }
    }
}

struct QualityTag: View {
    let file: FileView

    var body: some View {
        Text(label)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 5)
            .padding(.vertical, 1)
            .background(color.opacity(0.2), in: RoundedRectangle(cornerRadius: 4))
            .foregroundStyle(color)
    }

    private var label: String {
        switch file.quality {
        case .lossless:
            if let depth = file.bitDepth, let rate = file.sampleRate {
                return "\(depth)/\(rate / 1000)k"
            }
            return "Lossless"
        case .high, .low:
            return file.bitrate.map { "\($0)k" } ?? "?"
        case .unknown:
            return "?"
        }
    }

    private var color: Color {
        switch file.quality {
        case .lossless: .purple
        case .high: .green
        case .low: .orange
        case .unknown: .gray
        }
    }
}
