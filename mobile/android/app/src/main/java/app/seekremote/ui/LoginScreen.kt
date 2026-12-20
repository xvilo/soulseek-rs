package app.seekremote.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.seekremote.SessionViewModel
import uniffi.seek_remote.Connection

/**
 * seekd is reachable but not logged in to the network. The password goes
 * to seekd, which keeps it on its own machine; the phone doesn't store it.
 */
@Composable
fun LoginScreen(model: SessionViewModel) {
    var username by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    val status = when (val connection = model.connection) {
        Connection.Connecting -> "Logging in…"
        is Connection.Reconnecting -> "${connection.reason}. Trying again in ${connection.retryInSecs} s."
        is Connection.LoggedOut -> connection.reason ?: "Your Seek server is running but not logged in."
        is Connection.LoggedIn -> ""
    }
    Column(
        Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("Log in", style = MaterialTheme.typography.headlineMedium)
        Text(status)
        OutlinedTextField(username, { username = it }, Modifier.fillMaxWidth(), label = { Text("Username") })
        OutlinedTextField(
            password, { password = it }, Modifier.fillMaxWidth(),
            label = { Text("Password") }, visualTransformation = PasswordVisualTransformation(),
        )
        Button(
            onClick = {
                model.logIn(username.trim(), password)
                password = ""
            },
            enabled = username.isNotBlank() && password.isNotEmpty() && model.connection != Connection.Connecting,
        ) { Text("Log in") }
        TextButton(onClick = model::switchServer) { Text("Choose another server") }
    }
}
