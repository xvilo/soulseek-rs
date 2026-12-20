import SwiftUI

struct SettingsScreen: View {
    @Environment(SessionModel.self) private var model
    @State private var uploadSlots = 3
    @State private var uploadLimit = ""
    @State private var downloadLimit = ""

    var body: some View {
        NavigationStack {
            Form {
                if model.phase == .demo {
                    Section {
                        if case .loggedIn(let username, _) = model.connection {
                            LabeledContent("Logged in as", value: username)
                        }
                        Button("Leave the demo") { model.switchServer() }
                    } header: {
                        Text("Demo")
                    } footer: {
                        Text("Results, transfers and chats in the demo are made up. Nothing is downloaded.")
                    }
                } else {
                    Section("Server") {
                        if case .connected(let server) = model.phase {
                            LabeledContent("Connected to", value: server.name)
                        }
                        if case .loggedIn(let username, _) = model.connection {
                            LabeledContent("Logged in as", value: username)
                        }
                        Button("Log out of the network") { model.logOut() }
                        Button("Switch server") { model.switchServer() }
                    }
                }
                if model.limits != nil {
                    Section {
                        Stepper("Upload slots: \(uploadSlots)", value: $uploadSlots, in: 1...50)
                        TextField("Upload limit (KiB/s)", text: $uploadLimit)
                            .keyboardType(.numberPad)
                        TextField("Download limit (KiB/s)", text: $downloadLimit)
                            .keyboardType(.numberPad)
                        Button("Save") {
                            model.setLimits(LimitsView(
                                uploadSlots: UInt32(uploadSlots),
                                maxUploadKibS: UInt32(uploadLimit),
                                maxDownloadKibS: UInt32(downloadLimit)
                            ))
                        }
                    } header: {
                        Text("Speed")
                    } footer: {
                        Text("Leave a limit empty for none. Shares and folders are set on the server.")
                    }
                }
                Section {
                    Text("Seek Remote controls a Seek server you run yourself. Searching and transfers happen on that server, not on this phone.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
            }
            .navigationTitle("Settings")
            .onAppear(perform: load)
            .onChange(of: model.limits) { load() }
        }
    }

    private func load() {
        guard let limits = model.limits else { return }
        uploadSlots = Int(limits.uploadSlots)
        uploadLimit = limits.maxUploadKibS.map(String.init) ?? ""
        downloadLimit = limits.maxDownloadKibS.map(String.init) ?? ""
    }
}
