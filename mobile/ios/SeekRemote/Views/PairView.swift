import SwiftUI

/// The first screen: scan seekd's pairing code, paste its link, or type an
/// address and token by hand. Also lists servers paired before.
struct PairView: View {
    @Environment(SessionModel.self) private var model
    @State private var scanning = false
    @State private var link = ""
    @State private var name = ""
    @State private var address = ""
    @State private var token = ""
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text("Seek Remote controls your own Seek server (seekd). Open its web page, go to Settings → Pair a device, and scan the code.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    if QRScanner.isAvailable {
                        Button {
                            scanning = true
                        } label: {
                            Label("Scan pairing code", systemImage: "qrcode.viewfinder")
                        }
                    }
                }
                Section {
                    Button("Try the demo") { attempt { try model.startDemo() } }
                } footer: {
                    Text("No server needed. Everything in the demo is made up, and nothing is saved.")
                }
                if !model.servers.all.isEmpty {
                    Section("Paired servers") {
                        ForEach(model.servers.all) { server in
                            Button {
                                model.connect(to: server)
                            } label: {
                                VStack(alignment: .leading) {
                                    Text(server.name)
                                    Text(server.url).font(.caption).foregroundStyle(.secondary)
                                }
                            }
                            .swipeActions {
                                Button("Forget", role: .destructive) { model.forget(server) }
                            }
                        }
                    }
                }
                Section("Paste a pairing link") {
                    TextField("seek://pair?…", text: $link, axis: .vertical)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    Button("Connect") { attempt { try model.pair(link: link) } }
                        .disabled(link.isEmpty)
                }
                Section("Or enter it by hand") {
                    TextField("Name (optional)", text: $name)
                    TextField("Address, like https://seek.example.com", text: $address)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                        .keyboardType(.URL)
                    SecureField("Access token", text: $token)
                    Button("Connect") {
                        attempt { try model.addServer(name: name, address: address, token: token) }
                    }
                    .disabled(address.isEmpty || token.isEmpty)
                }
                if let error {
                    Section { Text(error).foregroundStyle(.red) }
                }
            }
            .navigationTitle("Seek Remote")
            .sheet(isPresented: $scanning) {
                QRScanner { code in
                    scanning = false
                    attempt { try model.pair(link: code) }
                }
                .ignoresSafeArea()
            }
        }
    }

    private func attempt(_ action: () throws -> Void) {
        do {
            try action()
            error = nil
        } catch {
            self.error = (error as? SeekError)?.message ?? error.localizedDescription
        }
    }
}
