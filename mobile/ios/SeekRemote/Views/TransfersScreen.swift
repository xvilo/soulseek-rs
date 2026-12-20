import SwiftUI

struct TransfersScreen: View {
    @Environment(SessionModel.self) private var model
    @State private var uploads = false

    private var shown: [TransferView] {
        model.transfers.filter { $0.upload == uploads }
    }

    var body: some View {
        NavigationStack {
            List(shown, id: \.id) { transfer in
                TransferRow(transfer: transfer)
                    .swipeActions {
                        Button("Remove", role: .destructive) { model.remove(transfer) }
                        switch transfer.status {
                        case .failed:
                            Button("Retry") { model.retry(transfer) }.tint(.blue)
                        case .paused:
                            Button("Resume") { model.resume(transfer) }.tint(.green)
                        case .completed:
                            EmptyView()
                        default:
                            Button("Pause") { model.pause(transfer) }.tint(.orange)
                        }
                    }
            }
            .overlay {
                if shown.isEmpty {
                    ContentUnavailableView(uploads ? "No uploads" : "No downloads",
                                           systemImage: uploads ? "arrow.up.circle" : "arrow.down.circle")
                }
            }
            .toolbar {
                ToolbarItem(placement: .principal) {
                    Picker("Direction", selection: $uploads) {
                        Text("Downloads").tag(false)
                        Text("Uploads").tag(true)
                    }
                    .pickerStyle(.segmented)
                }
                ToolbarItem(placement: .primaryAction) {
                    Button("Clear finished") { model.clearFinished() }
                }
            }
        }
    }
}

struct TransferRow: View {
    let transfer: TransferView

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(transfer.file.name).lineLimit(1)
            ProgressView(value: transfer.fraction)
                .tint(tint)
            HStack {
                Text(transfer.username)
                Spacer()
                Text(statusText)
            }
            .font(.caption)
            .foregroundStyle(.secondary)
        }
    }

    private var statusText: String {
        switch transfer.status {
        case .queued(let place):
            return place.map { "Queued, #\($0)" } ?? "Queued"
        case .connecting:
            return "Connecting"
        case .inProgress(let bytesPerSec):
            return "\(Format.bytes(transfer.bytesDone)) of \(Format.bytes(transfer.file.size)) · \(Format.bytes(bytesPerSec))/s"
        case .paused:
            return "Paused"
        case .completed:
            return "Done"
        case .failed(let reason):
            return reason
        }
    }

    private var tint: Color {
        switch transfer.status {
        case .completed: .green
        case .failed: .red
        case .paused: .orange
        default: .accentColor
        }
    }
}

extension TransferView {
    var fraction: Double {
        file.size == 0 ? 0 : min(1, Double(bytesDone) / Double(file.size))
    }

    var isActive: Bool {
        switch status {
        case .completed, .failed: false
        default: !upload
        }
    }
}
