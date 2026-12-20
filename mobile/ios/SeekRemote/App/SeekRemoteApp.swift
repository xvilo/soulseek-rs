import SwiftUI

@main
struct SeekRemoteApp: App {
    @State private var model = SessionModel()
    @State private var linkError: String?
    @State private var offered: OfferedLink?

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(model)
                // seek://pair?… links from a QR code app, a message or Safari.
                // A link from a stranger would point the app at their seekd,
                // which sees the password at the next login, so it asks first.
                .onOpenURL { url in
                    do {
                        let pairing = try parsePairingLink(link: url.absoluteString)
                        offered = OfferedLink(link: url.absoluteString,
                                              host: URL(string: pairing.url)?.host() ?? pairing.url)
                    } catch {
                        linkError = (error as? SeekError)?.message ?? error.localizedDescription
                    }
                }
                .alert(item: $offered) { offer in
                    Alert(
                        title: Text("Connect to \(offer.host)?"),
                        message: Text("Only connect to a Seek server you run yourself. It sees your password when you log in."),
                        primaryButton: .default(Text("Connect")) {
                            do {
                                try model.pair(link: offer.link)
                            } catch {
                                linkError = (error as? SeekError)?.message ?? error.localizedDescription
                            }
                        },
                        secondaryButton: .cancel()
                    )
                }
                .alert("That link won't do", isPresented: .constant(linkError != nil)) {
                    Button("OK") { linkError = nil }
                } message: {
                    Text(linkError ?? "")
                }
        }
    }
}

struct OfferedLink: Identifiable {
    let link: String
    let host: String
    var id: String { link }
}

struct RootView: View {
    @Environment(SessionModel.self) private var model

    var body: some View {
        switch model.phase {
        case .unpaired:
            PairView()
        case .connecting(let server):
            ProgressView("Connecting to \(server.name)…")
        case .failed(let server, let message):
            ContentUnavailableView {
                Label("Can't reach \(server.name)", systemImage: "wifi.exclamationmark")
            } description: {
                Text(message)
            } actions: {
                Button("Try again") { model.retry() }
                    .buttonStyle(.borderedProminent)
                Button("Choose another server") { model.switchServer() }
            }
        case .connected:
            if case .loggedIn = model.connection {
                MainView()
            } else {
                LoginView()
            }
        case .demo:
            if case .loggedIn = model.connection {
                MainView()
            } else {
                ProgressView("Starting the demo…")
            }
        }
    }
}

struct MainView: View {
    @Environment(SessionModel.self) private var model

    var body: some View {
        TabView {
            SearchScreen()
                .tabItem { Label("Search", systemImage: "magnifyingglass") }
            TransfersScreen()
                .tabItem { Label("Transfers", systemImage: "arrow.down.circle") }
                .badge(model.transfers.filter(\.isActive).count)
            ChatsScreen()
                .tabItem { Label("Chats", systemImage: "bubble.left.and.bubble.right") }
                .badge(Int(model.rooms.map(\.unread).reduce(0, +) + model.privateChats.map(\.unread).reduce(0, +)))
            SettingsScreen()
                .tabItem { Label("Settings", systemImage: "gearshape") }
        }
        .overlay(alignment: .top) { NoticeBanner() }
    }
}

struct NoticeBanner: View {
    @Environment(SessionModel.self) private var model

    var body: some View {
        if let notice = model.latestNotice {
            Text(notice.text)
                .font(.footnote)
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .background(notice.level == .error ? Color.red.opacity(0.9) : Color.secondary.opacity(0.9),
                            in: Capsule())
                .foregroundStyle(.white)
                .padding(.top, 8)
                .onTapGesture { model.dismissNotice() }
                .task(id: notice.text) {
                    try? await Task.sleep(for: .seconds(5))
                    model.dismissNotice()
                }
        }
    }
}
