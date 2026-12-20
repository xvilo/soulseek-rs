package app.seekremote.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.seekremote.SessionViewModel
import uniffi.seek_remote.TransferStatus
import uniffi.seek_remote.TransferView

@Composable
fun TransfersScreen(model: SessionViewModel) {
    var uploads by rememberSaveable { mutableStateOf(false) }
    val shown = model.transfers.filter { it.upload == uploads }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
            SingleChoiceSegmentedButtonRow(Modifier.weight(1f)) {
                listOf(false, true).forEachIndexed { index, upload ->
                    SegmentedButton(
                        selected = uploads == upload,
                        onClick = { uploads = upload },
                        shape = SegmentedButtonDefaults.itemShape(index, 2),
                    ) { Text(if (upload) "Uploads" else "Downloads") }
                }
            }
            Spacer(Modifier.padding(4.dp))
            TextButton(onClick = { model.clearFinished() }) { Text("Clear done") }
        }
        if (shown.isEmpty()) Text(if (uploads) "No uploads." else "No downloads.", Modifier.padding(24.dp))
        LazyColumn {
            items(shown, key = { it.id.toLong() }) { transfer -> TransferRow(model, transfer) }
        }
    }
}

@Composable
private fun TransferRow(model: SessionViewModel, transfer: TransferView) {
    var menu by remember { mutableStateOf(false) }
    ListItem(
        modifier = Modifier.combinedClickableCompat(onClick = { menu = true }, onLongClick = { menu = true }),
        headlineContent = { Text(transfer.file.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = {
            Column {
                val size = transfer.file.size.toDouble()
                LinearProgressIndicator(
                    progress = { if (size == 0.0) 0f else (transfer.bytesDone.toDouble() / size).toFloat().coerceIn(0f, 1f) },
                    modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
                )
                Text("${transfer.username} · ${statusText(transfer)}", maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        },
    )
    DropdownMenu(menu, { menu = false }) {
        when (transfer.status) {
            is TransferStatus.Failed -> DropdownMenuItem({ Text("Retry") }, onClick = { model.retry(transfer); menu = false })
            TransferStatus.Paused -> DropdownMenuItem({ Text("Resume") }, onClick = { model.resume(transfer); menu = false })
            TransferStatus.Completed -> Unit
            else -> DropdownMenuItem({ Text("Pause") }, onClick = { model.pause(transfer); menu = false })
        }
        DropdownMenuItem({ Text("Remove") }, onClick = { model.remove(transfer); menu = false })
    }
}

private fun statusText(transfer: TransferView): String = when (val status = transfer.status) {
    is TransferStatus.Queued -> status.place?.let { "Queued, #$it" } ?: "Queued"
    TransferStatus.Connecting -> "Connecting"
    is TransferStatus.InProgress ->
        "${formatBytes(transfer.bytesDone)} of ${formatBytes(transfer.file.size)} · ${formatBytes(status.bytesPerSec)}/s"
    TransferStatus.Paused -> "Paused"
    TransferStatus.Completed -> "Done"
    is TransferStatus.Failed -> status.reason
}
