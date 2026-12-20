package app.seekremote.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.List
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Snackbar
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.seekremote.Phase
import app.seekremote.SessionViewModel
import kotlinx.coroutines.delay
import uniffi.seek_remote.Connection
import uniffi.seek_remote.TransferStatus
import uniffi.seek_remote.parsePairingLink

@Composable
fun Root(model: SessionViewModel) {
    model.offeredLink?.let { link ->
        val host = android.net.Uri.parse(parsePairingLink(link).url).host ?: link
        AlertDialog(
            onDismissRequest = { model.answerOffer(false) },
            title = { Text("Connect to $host?") },
            text = { Text("Only connect to a Seek server you run yourself. It sees your password when you log in.") },
            confirmButton = { TextButton(onClick = { model.answerOffer(true) }) { Text("Connect") } },
            dismissButton = { TextButton(onClick = { model.answerOffer(false) }) { Text("Cancel") } },
        )
    }
    when (val phase = model.phase) {
        Phase.Unpaired -> PairScreen(model)
        is Phase.Connecting -> Centered {
            CircularProgressIndicator()
            Text("Connecting to ${phase.server.name}…")
        }
        is Phase.Failed -> Centered {
            Text("Can't reach ${phase.server.name}", style = MaterialTheme.typography.titleLarge)
            Text(phase.message, textAlign = TextAlign.Center)
            Button(onClick = model::retry) { Text("Try again") }
            TextButton(onClick = model::switchServer) { Text("Choose another server") }
        }
        is Phase.Connected -> if (model.connection is Connection.LoggedIn) Main(model) else LoginScreen(model)
        Phase.Demo -> if (model.connection is Connection.LoggedIn) {
            Main(model)
        } else {
            Centered {
                CircularProgressIndicator()
                Text("Starting the demo…")
            }
        }
    }
}

@Composable
fun Centered(content: @Composable () -> Unit) {
    Column(
        Modifier.fillMaxSize().padding(32.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) { content() }
}

private enum class Tab(val label: String) { Search("Search"), Transfers("Transfers"), Chats("Chats"), Settings("Settings") }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Main(model: SessionViewModel) {
    var tab by rememberSaveable { mutableStateOf(Tab.Search) }
    val activeTransfers = model.transfers.count {
        !it.upload && it.status !is TransferStatus.Completed && it.status !is TransferStatus.Failed
    }
    val unread = (model.rooms + model.privateChats).sumOf { it.unread.toInt() }
    Scaffold(
        bottomBar = {
            NavigationBar {
                Tab.entries.forEach { item ->
                    NavigationBarItem(
                        selected = tab == item,
                        onClick = { tab = item },
                        label = { Text(item.label) },
                        icon = {
                            val count = when (item) {
                                Tab.Transfers -> activeTransfers
                                Tab.Chats -> unread
                                else -> 0
                            }
                            BadgedBox(badge = { if (count > 0) Badge { Text("$count") } }) {
                                Icon(
                                    when (item) {
                                        Tab.Search -> Icons.Filled.Search
                                        Tab.Transfers -> Icons.Filled.List
                                        Tab.Chats -> Icons.Filled.Email
                                        Tab.Settings -> Icons.Filled.Settings
                                    },
                                    contentDescription = item.label,
                                )
                            }
                        },
                    )
                }
            }
        },
    ) { padding ->
        Box(Modifier.padding(padding).fillMaxSize()) {
            when (tab) {
                Tab.Search -> SearchScreen(model)
                Tab.Transfers -> TransfersScreen(model)
                Tab.Chats -> ChatsScreen(model)
                Tab.Settings -> SettingsScreen(model)
            }
            model.notice?.let { notice ->
                LaunchedEffect(notice) {
                    delay(5_000)
                    model.dismissNotice()
                }
                Snackbar(
                    modifier = Modifier.align(Alignment.BottomCenter).padding(12.dp),
                    action = { TextButton(onClick = model::dismissNotice) { Text("OK") } },
                ) { Text(notice.text) }
            }
        }
    }
}
