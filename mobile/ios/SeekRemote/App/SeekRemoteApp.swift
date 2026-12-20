import SwiftUI

@main
struct SeekRemoteApp: App {
    @State private var model = SessionModel()
    @State private var linkError: String?

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(model)
                // seek://pair?… links from a QR code app, a message or Safari.
                .onOpenURL { url in
                    do {
                        try model.pair(link: url.absoluteString)
                    } catch {
                        linkError = (error as? SeekError)?.message ?? error.localizedDescription
                    }
                }
                .alert("That link won't do", isPresented: .constant(linkError != nil)) {
                    Button("OK") { linkError = nil }
                } message: {
                    Text(linkError ?? "")
                }
        }
    }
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
