package app.seekremote

import android.content.Context
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import org.json.JSONArray
import org.json.JSONObject

/** A seekd this phone was paired with. `url` is its WebSocket. */
data class ServerEntry(val name: String, val url: String)

/**
 * The paired servers and the one in use. Everything, tokens included, sits
 * in preferences encrypted with a key from the Android Keystore.
 */
class ServerStore(context: Context) {
    private val prefs = EncryptedSharedPreferences.create(
        context,
        "servers",
        MasterKey.Builder(context).setKeyScheme(MasterKey.KeyScheme.AES256_GCM).build(),
        EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
        EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM,
    )

    val all: List<ServerEntry>
        get() {
            val array = JSONArray(prefs.getString(LIST, "[]"))
            return (0 until array.length()).map {
                val item = array.getJSONObject(it)
                ServerEntry(item.getString("name"), item.getString("url"))
            }
        }

    var current: ServerEntry?
        get() {
            val url = prefs.getString(CURRENT, null) ?: return null
            return all.firstOrNull { it.url == url }
        }
        set(value) {
            prefs.edit().putString(CURRENT, value?.url).apply()
        }

    fun save(name: String, url: String, token: String): ServerEntry {
        val entry = ServerEntry(name, url)
        val servers = all.filter { it.url != url } + entry
        prefs.edit()
            .putString(LIST, JSONArray(servers.map { JSONObject().put("name", it.name).put("url", it.url) }).toString())
            .putString(TOKEN + url, token)
            .apply()
        return entry
    }

    fun remove(server: ServerEntry) {
        val servers = all.filter { it.url != server.url }
        val editor = prefs.edit()
            .putString(LIST, JSONArray(servers.map { JSONObject().put("name", it.name).put("url", it.url) }).toString())
            .remove(TOKEN + server.url)
        if (prefs.getString(CURRENT, null) == server.url) editor.remove(CURRENT)
        editor.apply()
    }

    fun token(server: ServerEntry): String? = prefs.getString(TOKEN + server.url, null)

    private companion object {
        const val LIST = "servers"
        const val CURRENT = "current"
        const val TOKEN = "token:"
    }
}
