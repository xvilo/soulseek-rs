import Foundation
import Observation

/// The connection to one seekd and what the screens show from it. The Rust
/// core keeps the state; this copies the parts that changed onto the main
/// actor so SwiftUI redraws them.
@MainActor
@Observable
final class SessionModel {
    enum Phase: Equatable {
        case unpaired
        case connecting(ServerEntry)
        case connected(ServerEntry)
        case failed(ServerEntry, String)
        case demo
    }

    private(set) var phase: Phase = .unpaired
    private(set) var connection: Connection = .loggedOut(reason: nil)
    private(set) var searches: [SearchView] = []
    private(set) var transfers: [TransferView] = []
    private(set) var rooms: [ChatView] = []
    private(set) var privateChats: [ChatView] = []
    private(set) var limits: LimitsView?
    private(set) var latestNotice: NoticeView?
    /// Bumped on every change, so open chats and result lists reload.
    private(set) var revision = 0

    let servers = ServerStore()
    private var session: RemoteSession?
    private var seenNotices = 0
    /// Bumped by every connect or switch, so an older attempt that answers
    /// late is dropped instead of replacing the newer one.
    private var attempt = 0

    init() {
        if let server = servers.current {
            connect(to: server)
        }
    }

    // MARK: Pairing and connecting

    /// Saves the server a pairing link names and connects to it.
    func pair(link: String) throws {
        let pairing = try parsePairingLink(link: link)
        let entry = try servers.save(
            name: pairing.name ?? URL(string: pairing.url)?.host() ?? "seekd",
            url: pairing.url,
            token: pairing.token
        )
        connect(to: entry)
    }

    func addServer(name: String, address: String, token: String) throws {
        let entry = try servers.save(
            name: name.isEmpty ? address : name,
            url: websocketUrlFor(address: address),
            token: token
        )
        connect(to: entry)
    }

    func connect(to server: ServerEntry) {
        session?.disconnect()
        session = nil
        attempt += 1
        let attempt = attempt
        phase = .connecting(server)
        servers.current = server
        guard let token = servers.token(for: server) else {
            phase = .failed(server, "The token for \(server.name) is missing. Pair again.")
            return
        }
        let listener = Listener(model: self)
        Task.detached {
            do {
                let session = try RemoteSession.connect(url: server.url, token: token, listener: listener)
                await self.attached(session, to: server, attempt: attempt)
            } catch {
                await self.failed(server, error, attempt: attempt)
            }
        }
    }

    func retry() {
        switch phase {
        case .failed(let server, _), .connecting(let server), .connected(let server):
            connect(to: server)
        case .unpaired, .demo:
            break
        }
    }

    /// Starts a session with a pretend server behind it. Nothing is saved,
    /// so leaving it, or reopening the app, goes back to pairing.
    func startDemo() throws {
        attempt += 1
        session?.disconnect()
        session = nil
        servers.current = nil
        session = try RemoteSession.demo(listener: Listener(model: self))
        phase = .demo
        refresh(Set(Area.allCases))
    }

    func forget(_ server: ServerEntry) {
        if servers.current == server {
            switchServer()
        }
        servers.remove(server)
    }

    func switchServer() {
        attempt += 1
        session?.disconnect()
        session = nil
        servers.current = nil
        phase = .unpaired
    }

    private func attached(_ session: RemoteSession, to server: ServerEntry, attempt: Int) {
        guard attempt == self.attempt else {
            session.disconnect()
            return
        }
        self.session = session
        phase = .connected(server)
        refresh(Set(Area.allCases))
    }

    private func failed(_ server: ServerEntry, _ error: Error, attempt: Int) {
        guard attempt == self.attempt else { return }
        phase = .failed(server, (error as? SeekError).map(\.message) ?? error.localizedDescription)
    }

    // MARK: Reading the state

    func refresh(_ areas: Set<Area>) {
        guard let session else { return }
        revision += 1
        if areas.contains(.connection) { connection = session.connection() }
        if areas.contains(.searches) { searches = session.searches() }
        if areas.contains(.transfers) { transfers = session.transfers() }
        if areas.contains(.rooms) { rooms = session.rooms() }
        if areas.contains(.privateChats) { privateChats = session.privateChats() }
        if areas.contains(.settings) { limits = session.limits() }
        if areas.contains(.notices) {
            let notices = session.notices()
            if notices.count > seenNotices, let last = notices.last {
                latestNotice = last
            }
            seenNotices = notices.count
        }
    }

    func dismissNotice() {
        latestNotice = nil
    }

    func results(for search: UInt32) -> [ResultView] {
        session?.searchResults(id: search) ?? []
    }

    func roomMessages(_ room: String) -> [ChatLineView] {
        session?.roomMessages(room: room) ?? []
    }

    func privateMessages(_ user: String) -> [ChatLineView] {
        session?.privateMessages(username: user) ?? []
    }

    func roomList() -> [RoomListing] {
        session?.roomList() ?? []
    }

    // MARK: Commands

    func logIn(username: String, password: String) {
        session?.logIn(username: username, password: password)
    }

    func logOut() { session?.logOut() }

    @discardableResult
    func search(_ query: String) -> UInt32? {
        guard let session else { return nil }
        let id = session.search(query: query)
        searches = session.searches()
        return id
    }

    func closeSearch(_ id: UInt32) {
        session?.closeSearch(id: id)
        searches = session?.searches() ?? []
    }

    func download(_ result: ResultView) {
        session?.download(username: result.username, file: result.file)
    }

    func downloadFolder(_ result: ResultView) {
        session?.downloadFolder(username: result.username, folder: result.file.folder)
    }

    func pause(_ transfer: TransferView) { session?.pauseTransfer(id: transfer.id) }
    func resume(_ transfer: TransferView) { session?.resumeTransfer(id: transfer.id) }
    func retry(_ transfer: TransferView) { session?.retryTransfer(id: transfer.id) }
    func remove(_ transfer: TransferView) { session?.removeTransfer(id: transfer.id) }
    func clearFinished() { session?.clearFinishedTransfers() }

    func refreshRoomList() { session?.refreshRoomList() }
    func join(room: String) { session?.joinRoom(room: room) }
    func leave(room: String) { session?.leaveRoom(room: room) }
    func say(_ text: String, in room: String) { session?.sayInRoom(room: room, text: text) }

    func send(_ text: String, to user: String) {
        session?.sendPrivateMessage(username: user, text: text)
        privateChats = session?.privateChats() ?? []
    }

    func setLimits(_ limits: LimitsView) { session?.setLimits(limits: limits) }
}

/// Hears from the Rust core on its own thread and hands the news to the
/// model on the main actor.
private final class Listener: StateListener, @unchecked Sendable {
    private weak var model: SessionModel?

    init(model: SessionModel) {
        self.model = model
    }

    func changed(areas: [Area]) {
        let areas = Set(areas)
        Task { @MainActor [weak model] in
            model?.refresh(areas)
        }
    }
}

extension SeekError {
    var message: String {
        switch self {
        case .BadLink(let message), .Unreachable(let message):
            return message
        }
    }
}

extension Area: CaseIterable {
    public static var allCases: [Area] {
        [.connection, .searches, .transfers, .rooms, .privateChats, .notices, .settings]
    }
}
