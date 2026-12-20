package app.seekremote.ui

import java.text.DateFormat
import java.util.Date

fun formatBytes(count: ULong): String {
    val units = listOf("B", "KB", "MB", "GB", "TB")
    var value = count.toDouble()
    var unit = 0
    while (value >= 1000 && unit < units.lastIndex) {
        value /= 1000
        unit++
    }
    return if (unit == 0) "${count} B" else String.format("%.1f %s", value, units[unit])
}

fun formatDuration(seconds: UInt): String = "%d:%02d".format((seconds / 60u).toInt(), (seconds % 60u).toInt())

fun formatTime(millis: ULong): String =
    DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(millis.toLong()))
