package app.seekremote.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.seekremote.Phase
import app.seekremote.SessionViewModel
import uniffi.seek_remote.Connection
import uniffi.seek_remote.LimitsView

@Composable
fun SettingsScreen(model: SessionViewModel) {
    val limits = model.limits
    var slots by remember(limits) { mutableStateOf(limits?.uploadSlots?.toString().orEmpty()) }
    var up by remember(limits) { mutableStateOf(limits?.maxUploadKibS?.toString().orEmpty()) }
    var down by remember(limits) { mutableStateOf(limits?.maxDownloadKibS?.toString().orEmpty()) }
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("Settings", style = MaterialTheme.typography.headlineMedium)
        val demo = model.phase == Phase.Demo
        if (demo) Text("This is the demo. Results, transfers and chats are made up, and nothing is downloaded.")
        (model.phase as? Phase.Connected)?.let { Text("Connected to ${it.server.name}") }
        (model.connection as? Connection.LoggedIn)?.let { Text("Logged in as ${it.username}") }
        if (!demo) OutlinedButton(onClick = { model.logOut() }) { Text("Log out of the network") }
        OutlinedButton(onClick = model::switchServer) { Text(if (demo) "Leave the demo" else "Switch server") }

        if (limits != null) {
            HorizontalDivider()
            Text("Speed", style = MaterialTheme.typography.titleSmall)
            val number = KeyboardOptions(keyboardType = KeyboardType.Number)
            OutlinedTextField(slots, { slots = it }, Modifier.fillMaxWidth(), label = { Text("Upload slots") }, keyboardOptions = number)
            OutlinedTextField(up, { up = it }, Modifier.fillMaxWidth(), label = { Text("Upload limit (KiB/s, empty for none)") }, keyboardOptions = number)
            OutlinedTextField(down, { down = it }, Modifier.fillMaxWidth(), label = { Text("Download limit (KiB/s, empty for none)") }, keyboardOptions = number)
            Button(onClick = {
                model.setLimits(
                    LimitsView(
                        uploadSlots = slots.toUIntOrNull()?.coerceIn(1u, 50u) ?: limits.uploadSlots,
                        maxUploadKibS = up.toUIntOrNull(),
                        maxDownloadKibS = down.toUIntOrNull(),
                    ),
                )
            }) { Text("Save") }
            Text("Shares and folders are set on the server.", style = MaterialTheme.typography.bodySmall)
        }
        HorizontalDivider()
        Text(
            "Seek Remote controls a Seek server you run yourself. Searching and transfers happen on that server, not on this phone.",
            style = MaterialTheme.typography.bodySmall,
        )
    }
}
