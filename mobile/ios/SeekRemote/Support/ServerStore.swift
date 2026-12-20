import Foundation
import Security

/// A seekd this phone was paired with. The token is in the keychain.
struct ServerEntry: Codable, Hashable, Identifiable {
    var name: String
    /// The WebSocket URL, `ws://` or `wss://`.
    var url: String

    var id: String { url }
}

/// The paired servers and the one in use, in the user defaults; their
/// tokens in the keychain, readable only while the phone is unlocked.
@MainActor
final class ServerStore {
    private let defaults = UserDefaults.standard
    private let listKey = "servers"
    private let currentKey = "currentServer"
    private static let service = "org.soulseek-rs.SeekRemote.token"

    private(set) var all: [ServerEntry]

    init() {
        if let data = defaults.data(forKey: listKey),
           let saved = try? JSONDecoder().decode([ServerEntry].self, from: data) {
            all = saved
        } else {
            all = []
        }
    }

    var current: ServerEntry? {
        get {
            let url = defaults.string(forKey: currentKey)
            return all.first { $0.url == url }
        }
        set { defaults.set(newValue?.url, forKey: currentKey) }
    }

    func save(name: String, url: String, token: String) throws -> ServerEntry {
        try Self.setToken(token, for: url)
        let entry = ServerEntry(name: name, url: url)
        all.removeAll { $0.url == url }
        all.append(entry)
        persist()
        return entry
    }

    func remove(_ server: ServerEntry) {
        Self.deleteToken(for: server.url)
        all.removeAll { $0.url == server.url }
        if current == nil {
            defaults.removeObject(forKey: currentKey)
        }
        persist()
    }

    func token(for server: ServerEntry) -> String? {
        var query = Self.query(for: server.url)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: AnyObject?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let data = result as? Data else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }

    private func persist() {
        if let data = try? JSONEncoder().encode(all) {
            defaults.set(data, forKey: listKey)
        }
    }

    private static func query(for url: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: url,
        ]
    }

    private static func setToken(_ token: String, for url: String) throws {
        deleteToken(for: url)
        var item = query(for: url)
        item[kSecValueData as String] = Data(token.utf8)
        item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let status = SecItemAdd(item as CFDictionary, nil)
        guard status == errSecSuccess else {
            throw KeychainError(status: status)
        }
    }

    private static func deleteToken(for url: String) {
        SecItemDelete(query(for: url) as CFDictionary)
    }
}

struct KeychainError: LocalizedError {
    let status: OSStatus

    var errorDescription: String? {
        "The keychain refused to store the token (\(status))."
    }
}
