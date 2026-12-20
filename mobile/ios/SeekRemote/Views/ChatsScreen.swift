import SwiftUI

enum ChatTarget: Hashable {
    case room(String)
    case user(String)
}

struct ChatsScreen: View {
    @Environment(SessionModel.self) private var model
    @State private var path: [ChatTarget] = []
    @State private var newChat = ""
    @State private var askingForUser = false
    @State private var browsingRooms = false

    var body: some View {
        NavigationStack(path: $path) {
            List {
                Section("Rooms") {
                    ForEach(model.rooms, id: \.name) { room in
                        NavigationLink(value: ChatTarget.room(room.name)) {
                            ChatSummaryRow(chat: room, detail: "\(room.members) people")
                        }
                        .swipeActions {
                            Button("Leave", role: .destructive) { model.leave(room: room.name) }
                        }
                    }
                    Button("Join a room…") {
                        model.refreshRoomList()
                        browsingRooms = true
                    }
                }
                Section("Private messages") {
                    ForEach(model.privateChats, id: \.name) { chat in
                        NavigationLink(value: ChatTarget.user(chat.name)) {
                            ChatSummaryRow(chat: chat, detail: nil)
                        }
                    }
                    Button("Message someone…") { askingForUser = true }
                }
            }
            .navigationTitle("Chats")
            .navigationDestination(for: ChatTarget.self) { target in
                ConversationScreen(target: target)
            }
            .alert("Message someone", isPresented: $askingForUser) {
                TextField("Username", text: $newChat)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                Button("Open") {
                    let user = newChat.trimmingCharacters(in: .whitespaces)
                    newChat = ""
                    if !user.isEmpty { path = [.user(user)] }
                }
                Button("Cancel", role: .cancel) { newChat = "" }
            }
            .sheet(isPresented: $browsingRooms) {
                RoomDirectory { room in
                    browsingRooms = false
                    model.join(room: room)
                    path = [.room(room)]
                }
            }
        }
    }
}

struct ChatSummaryRow: View {
    let chat: ChatView
    let detail: String?

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(chat.name).fontWeight(chat.unread > 0 ? .semibold : .regular)
                if let line = chat.lastLine {
                    Text("\(line.username): \(line.text)").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                } else if let detail {
                    Text(detail).font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer()
            if chat.unread > 0 {
                Text("\(chat.unread)")
                    .font(.caption.weight(.semibold))
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(Color.accentColor, in: Capsule())
                    .foregroundStyle(.white)
            }
        }
    }
}

struct ConversationScreen: View {
    @Environment(SessionModel.self) private var model
    let target: ChatTarget
    @State private var draft = ""

    private var lines: [ChatLineView] {
        _ = model.revision
        switch target {
        case .room(let room): return model.roomMessages(room)
        case .user(let user): return model.privateMessages(user)
        }
    }

    private var title: String {
        switch target {
        case .room(let room), .user(let room): room
        }
    }

    var body: some View {
        let lines = lines
        ScrollViewReader { scroller in
            List(Array(lines.enumerated()), id: \.offset) { index, line in
                VStack(alignment: .leading, spacing: 2) {
                    HStack {
                        Text(line.username).font(.caption.weight(.semibold))
                            .foregroundStyle(line.incoming ? Color.accentColor : .secondary)
                        Spacer()
                        Text(Format.time(line.timeMs)).font(.caption2).foregroundStyle(.secondary)
                    }
                    Text(line.text)
                }
                .id(index)
                .listRowSeparator(.hidden)
            }
            .listStyle(.plain)
            .onChange(of: lines.count, initial: true) { _, count in
                if count > 0 { scroller.scrollTo(count - 1, anchor: .bottom) }
            }
        }
        .safeAreaInset(edge: .bottom) {
            HStack {
                TextField("Message", text: $draft, axis: .vertical)
                    .textFieldStyle(.roundedBorder)
                    .lineLimit(1...4)
                Button {
                    send()
                } label: {
                    Image(systemName: "arrow.up.circle.fill").font(.title2)
                }
                .disabled(draft.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            .padding(10)
            .background(.bar)
        }
        .navigationTitle(title)
    }

    private func send() {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        draft = ""
        switch target {
        case .room(let room): model.say(text, in: room)
        case .user(let user): model.send(text, to: user)
        }
    }
}

struct RoomDirectory: View {
    @Environment(SessionModel.self) private var model
    @State private var filter = ""
    let join: (String) -> Void

    private var rooms: [RoomListing] {
        _ = model.revision
        let all = model.roomList().sorted { $0.userCount > $1.userCount }
        return filter.isEmpty ? all : all.filter { $0.name.localizedCaseInsensitiveContains(filter) }
    }

    var body: some View {
        NavigationStack {
            List(rooms, id: \.name) { room in
                Button {
                    join(room.name)
                } label: {
                    HStack {
                        Text(room.name)
                        Spacer()
                        Text("\(room.userCount)").foregroundStyle(.secondary).monospacedDigit()
                    }
                }
            }
            .overlay {
                if rooms.isEmpty { ProgressView() }
            }
            .searchable(text: $filter)
            .navigationTitle("Rooms")
        }
    }
}
