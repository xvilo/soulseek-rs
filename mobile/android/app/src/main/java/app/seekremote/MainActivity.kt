package app.seekremote

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import app.seekremote.ui.Root
import uniffi.seek_remote.SeekException

class MainActivity : ComponentActivity() {
    private val model: SessionViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // After a rotation the activity still holds the same intent.
        if (savedInstanceState == null) openLink(intent)
        setContent {
            val accent = Color(0xFFF2B33D)
            val colors = if (isSystemInDarkTheme()) {
                darkColorScheme(primary = accent, onPrimary = Color.Black)
            } else {
                lightColorScheme(primary = Color(0xFF8A5A00))
            }
            MaterialTheme(colorScheme = colors) {
                Root(model)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openLink(intent)
    }

    /**
     * seek://pair?… from a QR code app, a message or the browser. A link from
     * a stranger would point the app at their seekd, which sees the password
     * at the next login, so the user is asked first.
     */
    private fun openLink(intent: Intent?) {
        val link = intent?.data?.toString() ?: return
        if (!link.startsWith("seek://")) return
        try {
            model.offer(link)
        } catch (_: SeekException) {
            // A broken link leaves the app where it was.
        }
    }
}
