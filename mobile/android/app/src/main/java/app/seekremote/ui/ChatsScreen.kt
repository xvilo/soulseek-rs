package app.seekremote.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.Button
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.seekremote.SessionViewModel
import uniffi.seek_remote.ChatView

@Composable
fun ChatsScreen(model: SessionViewModel) {
    var room by rememberSaveable { mutableStateOf<String?>(null) }
    var user by rememberSaveable { mutableStateOf<String?>(null) }
    var askUser by rememberSaveable { mutableStateOf(false) }
    var directory by rememberSaveable { mutableStateOf(false) }

    room?.let {
        BackHandler { room = null }
        Conversation(model, title = it, isRoom = true) { room = null }
        return
    }
    user?.let {
        BackHandler { user = null }
        Conversation(model, title = it, isRoom = false) { user = null }
        return
    }
    if (directory) {
        BackHandler { directory = false }
        RoomDirectory(model, back = { directory = false }) { name ->
            directory = false
            model.join(name)
            room = name
        }
        return
    }

    LazyColumn(Modifier.fillMaxSize()) {
        item { Header("Rooms") }
        items(model.rooms, key = { "room:" + it.name }) { chat ->
            ChatRow(chat, "${chat.members} people") { room = chat.name }
        }
        item {
            TextButton(onClick = { model.refreshRoomList(); directory = true }, Modifier.padding(horizontal = 8.dp)) {
                Text("Join a room…")
            }
        }
        item { Header("Private messages") }
        items(model.privateChats, key = { "user:" + it.name }) { chat ->
            ChatRow(chat, null) { user = chat.name }
        }
        item {
            TextButton(onClick = { askUser = true }, Modifier.padding(horizontal = 8.dp)) { Text("Message someone…") }
        }
    }

    if (askUser) {
        var name by rememberSaveable { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { askUser = false },
            title = { Text("Message someone") },
            text = { OutlinedTextField(name, { name = it }, label = { Text("Username") }, singleLine = true) },
            confirmButton = {
                TextButton(onClick = {
                    askUser = false
                    if (name.isNotBlank()) user = name.trim()
                }) { Text("Open") }
            },
            dismissButton = { TextButton(onClick = { askUser = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun Header(text: String) {
    Text(text, Modifier.padding(start = 16.dp, top = 16.dp), style = MaterialTheme.typography.titleSmall)
}

@Composable
private fun ChatRow(chat: ChatView, detail: String?, open: () -> Unit) {
    ListItem(
        modifier = Modifier.clickable(onClick = open),
        headlineContent = {
            Text(chat.name, fontWeight = if (chat.unread > 0u) FontWeight.SemiBold else FontWeight.Normal)
        },
        supportingContent = {
            val line = chat.lastLine
            Text(
                if (line != null) "${line.username}: ${line.text}" else detail.orEmpty(),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        },
        trailingContent = { if (chat.unread > 0u) Badge { Text("${chat.unread}") } },
    )
}

@Composable
private fun Conversation(model: SessionViewModel, title: String, isRoom: Boolean, back: () -> Unit) {
    @Suppress("UNUSED_VARIABLE") val revision = model.revision
    val lines = if (isRoom) model.roomMessages(title) else model.privateMessages(title)
    var draft by rememberSaveable { mutableStateOf("") }
    val listState = rememberLazyListState()
    LaunchedEffect(lines.size) {
        if (lines.isNotEmpty()) listState.animateScrollToItem(lines.size - 1)
    }
    Column(Modifier.fillMaxSize().imePadding()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = back) { Text("‹ Chats") }
            Text(title, style = MaterialTheme.typography.titleMedium)
            if (isRoom) {
                TextButton(onClick = { model.leave(title); back() }) { Text("Leave") }
            }
        }
        LazyColumn(Modifier.weight(1f).padding(horizontal = 12.dp), state = listState) {
            itemsIndexed(lines) { _, line ->
                Column(Modifier.padding(vertical = 4.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            line.username,
                            style = MaterialTheme.typography.labelMedium,
                            color = if (line.incoming) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Text(formatTime(line.timeMs), style = MaterialTheme.typography.labelSmall)
                    }
                    Text(line.text)
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            OutlinedTextField(draft, { draft = it }, Modifier.weight(1f), placeholder = { Text("Message") }, maxLines = 4)
            Button(
                onClick = {
                    val text = draft.trim()
                    if (text.isNotEmpty()) {
                        if (isRoom) model.say(text, title) else model.send(text, title)
                        draft = ""
                    }
                },
                modifier = Modifier.padding(start = 8.dp),
            ) { Text("Send") }
        }
    }
}

@Composable
private fun RoomDirectory(model: SessionViewModel, back: () -> Unit, join: (String) -> Unit) {
    @Suppress("UNUSED_VARIABLE") val revision = model.revision
    var filter by rememberSaveable { mutableStateOf("") }
    val rooms = model.roomList()
        .filter { filter.isBlank() || it.name.contains(filter, ignoreCase = true) }
        .sortedByDescending { it.userCount }
    Column(Modifier.fillMaxSize()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = back) { Text("‹ Chats") }
            Text("Rooms", style = MaterialTheme.typography.titleMedium)
        }
        OutlinedTextField(
            filter, { filter = it },
            Modifier.fillMaxWidth().padding(horizontal = 12.dp),
            placeholder = { Text("Find a room") }, singleLine = true,
        )
        LazyColumn {
            items(rooms, key = { it.name }) { room ->
                ListItem(
                    modifier = Modifier.clickable { join(room.name) },
                    headlineContent = { Text(room.name) },
                    trailingContent = { Text("${room.userCount}") },
                )
            }
        }
    }
}
