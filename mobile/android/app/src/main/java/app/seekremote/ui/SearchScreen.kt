package app.seekremote.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.seekremote.SessionViewModel
import uniffi.seek_remote.FileView
import uniffi.seek_remote.Quality
import uniffi.seek_remote.ResultView

@Composable
fun SearchScreen(model: SessionViewModel) {
    var query by rememberSaveable { mutableStateOf("") }
    var open by rememberSaveable { mutableStateOf<Long?>(null) }
    val openId = open?.toUInt()
    if (openId != null) {
        BackHandler { open = null }
        ResultsScreen(model, openId) { open = null }
        return
    }
    Column(Modifier.fillMaxSize()) {
        OutlinedTextField(
            query, { query = it },
            Modifier.fillMaxWidth().padding(12.dp),
            placeholder = { Text("Artist, album or file") },
            singleLine = true,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = {
                val trimmed = query.trim()
                if (trimmed.isNotEmpty()) {
                    model.search(trimmed)?.let { open = it.toLong() }
                    query = ""
                }
            }),
        )
        if (model.searches.isEmpty()) {
            Text(
                "Results come in for a while after you search.",
                Modifier.padding(24.dp),
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        LazyColumn {
            items(model.searches.reversed(), key = { it.id.toLong() }) { search ->
                ListItem(
                    modifier = Modifier.combinedClickableCompat(
                        onClick = { open = search.id.toLong() },
                        onLongClick = { model.closeSearch(search.id) },
                    ),
                    headlineContent = { Text(search.query) },
                    trailingContent = { Text("${search.resultCount}") },
                    supportingContent = { Text("Hold to close") },
                )
            }
        }
    }
}

@Composable
private fun ResultsScreen(model: SessionViewModel, id: UInt, back: () -> Unit) {
    var losslessOnly by rememberSaveable { mutableStateOf(false) }
    var freeOnly by rememberSaveable { mutableStateOf(false) }
    @Suppress("UNUSED_VARIABLE") val revision = model.revision
    val results = model.results(id)
        .filter { !losslessOnly || it.file.quality == Quality.LOSSLESS }
        .filter { !freeOnly || it.slotFree }
        .sortedWith(compareByDescending<ResultView> { it.slotFree }.thenByDescending { it.avgSpeed })
    val title = model.searches.firstOrNull { it.id == id }?.query ?: "Results"
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.padding(horizontal = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(onClick = back) { Text("‹ Searches") }
            Text(title, Modifier.padding(top = 12.dp), style = MaterialTheme.typography.titleMedium)
        }
        Row(Modifier.padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(losslessOnly, { losslessOnly = !losslessOnly }, label = { Text("Lossless") })
            FilterChip(freeOnly, { freeOnly = !freeOnly }, label = { Text("Free slot") })
        }
        if (results.isEmpty()) Text("No results yet.", Modifier.padding(24.dp))
        LazyColumn {
            items(results, key = { it.username + it.file.path }) { result ->
                ResultRow(model, result)
            }
        }
    }
}

@Composable
private fun ResultRow(model: SessionViewModel, result: ResultView) {
    var menu by remember { mutableStateOf(false) }
    ListItem(
        modifier = Modifier.combinedClickableCompat(onClick = { menu = true }, onLongClick = { menu = true }),
        headlineContent = { Text(result.file.name, maxLines = 2, overflow = TextOverflow.Ellipsis) },
        supportingContent = {
            Text(
                listOfNotNull(
                    qualityLabel(result.file),
                    formatBytes(result.file.size),
                    result.file.durationSecs?.let(::formatDuration),
                    result.username,
                    if (result.slotFree) "free slot" else "queue ${result.queueLength}",
                ).joinToString(" · "),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        },
        overlineContent = { Text(result.file.folder, maxLines = 1, overflow = TextOverflow.Ellipsis) },
    )
    DropdownMenu(menu, { menu = false }) {
        DropdownMenuItem({ Text("Download") }, onClick = { model.download(result); menu = false })
        DropdownMenuItem({ Text("Download folder") }, onClick = { model.downloadFolder(result); menu = false })
    }
}

fun qualityLabel(file: FileView): String = when (file.quality) {
    Quality.LOSSLESS -> {
        val depth = file.bitDepth
        val rate = file.sampleRate
        if (depth != null && rate != null) "$depth/${rate / 1000u}k" else "Lossless"
    }
    Quality.HIGH, Quality.LOW -> file.bitrate?.let { "${it}k" } ?: "?"
    Quality.UNKNOWN -> "?"
}

@OptIn(ExperimentalFoundationApi::class)
fun Modifier.combinedClickableCompat(onClick: () -> Unit, onLongClick: () -> Unit): Modifier =
    combinedClickable(onClick = onClick, onLongClick = onLongClick)
