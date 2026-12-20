package app.seekremote.ui

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import app.seekremote.SessionViewModel
import uniffi.seek_remote.SeekException

/** Scan seekd's pairing code, paste its link, or type an address and token. */
@Composable
fun PairScreen(model: SessionViewModel) {
    val context = LocalContext.current
    var scanning by remember { mutableStateOf(false) }
    var link by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var address by remember { mutableStateOf("") }
    var token by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    val askCamera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) scanning = true else error = "Seek Remote needs the camera to scan the code."
    }

    fun attempt(action: () -> Unit) {
        try {
            action()
            error = null
        } catch (failure: SeekException) {
            error = failure.message
        }
    }

    if (scanning) {
        QrScanner(
            onFound = { code ->
                scanning = false
                attempt { model.pair(code) }
            },
            onCancel = { scanning = false },
        )
        return
    }

    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("Seek Remote", style = MaterialTheme.typography.headlineMedium)
        Text(
            "Seek Remote controls your own Seek server (seekd). Open its web page, go to Settings → Pair a device, and scan the code.",
            style = MaterialTheme.typography.bodyMedium,
        )
        Button(
            modifier = Modifier.fillMaxWidth(),
            onClick = {
                val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                    PackageManager.PERMISSION_GRANTED
                if (granted) scanning = true else askCamera.launch(Manifest.permission.CAMERA)
            },
        ) { Text("Scan pairing code") }
        OutlinedButton(
            modifier = Modifier.fillMaxWidth(),
            onClick = { attempt { model.startDemo() } },
        ) { Text("Try the demo") }
        Text(
            "No server needed. Everything in the demo is made up, and nothing is saved.",
            style = MaterialTheme.typography.bodySmall,
        )

        if (model.savedServers.isNotEmpty()) {
            Text("Paired servers", style = MaterialTheme.typography.titleSmall)
            model.savedServers.forEach { server ->
                ListItem(
                    modifier = Modifier.clickable { model.connect(server) },
                    headlineContent = { Text(server.name) },
                    supportingContent = { Text(server.url) },
                    trailingContent = { TextButton(onClick = { model.forget(server) }) { Text("Forget") } },
                )
            }
        }

        HorizontalDivider()
        Text("Paste a pairing link", style = MaterialTheme.typography.titleSmall)
        OutlinedTextField(link, { link = it }, Modifier.fillMaxWidth(), placeholder = { Text("seek://pair?…") })
        OutlinedButton(onClick = { attempt { model.pair(link.trim()) } }, enabled = link.isNotBlank()) {
            Text("Connect")
        }

        HorizontalDivider()
        Text("Or enter it by hand", style = MaterialTheme.typography.titleSmall)
        OutlinedTextField(name, { name = it }, Modifier.fillMaxWidth(), label = { Text("Name (optional)") })
        OutlinedTextField(
            address, { address = it }, Modifier.fillMaxWidth(),
            label = { Text("Address") }, placeholder = { Text("https://seek.example.com") },
        )
        OutlinedTextField(
            token, { token = it }, Modifier.fillMaxWidth(),
            label = { Text("Access token") }, visualTransformation = PasswordVisualTransformation(),
        )
        OutlinedButton(
            onClick = { attempt { model.addServer(name.trim(), address.trim(), token.trim()) } },
            enabled = address.isNotBlank() && token.isNotBlank(),
        ) { Text("Connect") }

        error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
    }
}
