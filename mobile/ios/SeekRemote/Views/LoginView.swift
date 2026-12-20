import SwiftUI

/// seekd is reachable but not logged in to the network. The password goes
/// to seekd, which keeps it on its own machine; the phone doesn't store it.
struct LoginView: View {
    @Environment(SessionModel.self) private var model
    @State private var username = ""
    @State private var password = ""

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    switch model.connection {
                    case .connecting:
                        Label("Logging in…", systemImage: "hourglass")
                    case .reconnecting(let retryInSecs, let reason):
                        Label("\(reason). Trying again in \(retryInSecs) s.", systemImage: "arrow.clockwise")
                    case .loggedOut(let reason?):
                        Label(reason, systemImage: "exclamationmark.triangle")
                    case .loggedOut(nil), .loggedIn:
                        Text("Your Seek server is running but not logged in.")
                    }
                }
                Section("Account") {
                    TextField("Username", text: $username)
                        .textContentType(.username)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    SecureField("Password", text: $password)
                        .textContentType(.password)
                    Button("Log in") {
                        model.logIn(username: username, password: password)
                        password = ""
                    }
                    .disabled(username.isEmpty || password.isEmpty || model.connection == .connecting)
                }
                Section {
                    Button("Choose another server") { model.switchServer() }
                }
            }
            .navigationTitle("Log in")
        }
    }
}
