package app.seekremote

import android.app.Application
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.seek_remote.Area
import uniffi.seek_remote.ChatLineView
import uniffi.seek_remote.ChatView
import uniffi.seek_remote.Connection
import uniffi.seek_remote.LimitsView
import uniffi.seek_remote.NoticeView
import uniffi.seek_remote.RemoteSession
import uniffi.seek_remote.ResultView
import uniffi.seek_remote.RoomListing
import uniffi.seek_remote.SearchView
import uniffi.seek_remote.SeekException
import uniffi.seek_remote.StateListener
import uniffi.seek_remote.TransferView
import uniffi.seek_remote.parsePairingLink
import uniffi.seek_remote.websocketUrlFor

sealed interface Phase {
    data object Unpaired : Phase
    data class Connecting(val server: ServerEntry) : Phase
    data class Connected(val server: ServerEntry) : Phase
    data class Failed(val server: ServerEntry, val message: String) : Phase
    data object Demo : Phase
}

/**
 * The connection to one seekd and what the screens show from it. The Rust
 * core keeps the state; this copies what changed into Compose state on the
 * main thread.
 */
class SessionViewModel(application: Application) : AndroidViewModel(application) {
    val servers = ServerStore(application)
    private var session: RemoteSession? = null
    private var seenNotices = 0
    /** Bumped by every connect or switch, so an older attempt that answers late is dropped. */
    private var attempt = 0

    var phase by mutableStateOf<Phase>(Phase.Unpaired)
        private set
    var connection by mutableStateOf<Connection>(Connection.LoggedOut(null))
        private set
    var searches by mutableStateOf(emptyList<SearchView>())
        private set
    var transfers by mutableStateOf(emptyList<TransferView>())
        private set
    var rooms by mutableStateOf(emptyList<ChatView>())
        private set
    var privateChats by mutableStateOf(emptyList<ChatView>())
        private set
    var limits by mutableStateOf<LimitsView?>(null)
        private set
    var notice by mutableStateOf<NoticeView?>(null)
        private set
    /** Bumped on every change, so open chats and result lists reload. */
    var revision by mutableIntStateOf(0)
        private set
    var savedServers by mutableStateOf(servers.all)
        private set
    /** A pairing link another app opened, waiting for the user to accept it. */
    var offeredLink by mutableStateOf<String?>(null)
        private set

    fun offer(link: String) {
        parsePairingLink(link)
        offeredLink = link
    }

    fun answerOffer(accept: Boolean) {
        val link = offeredLink ?: return
        offeredLink = null
        if (accept) {
            try {
                pair(link)
            } catch (_: SeekException) {
                // It parsed when offered; a store failure leaves things as they were.
            }
        }
    }

    init {
        servers.current?.let(::connect)
    }

    fun pair(link: String) {
        val pairing = parsePairingLink(link)
        val name = pairing.name ?: Uri.parse(pairing.url).host ?: "seekd"
        connect(servers.save(name, pairing.url, pairing.token))
    }

    fun addServer(name: String, address: String, token: String) {
        connect(servers.save(name.ifBlank { address }, websocketUrlFor(address), token))
    }

    fun connect(server: ServerEntry) {
        session?.disconnect()
        session = null
        val mine = ++attempt
        savedServers = servers.all
        servers.current = server
        phase = Phase.Connecting(server)
        val token = servers.token(server)
        if (token == null) {
            phase = Phase.Failed(server, "The token for ${server.name} is missing. Pair again.")
            return
        }
        viewModelScope.launch {
            try {
                val connected = withContext(Dispatchers.IO) {
                    RemoteSession.connect(server.url, token, listener())
                }
                if (mine != attempt) {
                    connected.disconnect()
                    return@launch
                }
                session = connected
                phase = Phase.Connected(server)
                refresh(Area.entries.toSet())
            } catch (error: SeekException) {
                if (mine == attempt) phase = Phase.Failed(server, error.message ?: "seekd can't be reached.")
            }
        }
    }

    fun retry() {
        when (val current = phase) {
            is Phase.Connecting -> connect(current.server)
            is Phase.Connected -> connect(current.server)
            is Phase.Failed -> connect(current.server)
            Phase.Unpaired, Phase.Demo -> Unit
        }
    }

    /** Starts a session with a pretend server behind it. Nothing is saved, so leaving it goes back to pairing. */
    fun startDemo() {
        session?.disconnect()
        session = null
        attempt++
        servers.current = null
        session = RemoteSession.demo(listener())
        phase = Phase.Demo
        refresh(Area.entries.toSet())
    }

    private fun listener(): StateListener = object : StateListener {
        override fun changed(areas: List<Area>) {
            val changed = areas.toSet()
            viewModelScope.launch { refresh(changed) }
        }
    }

    fun switchServer() {
        attempt++
        session?.disconnect()
        session = null
        servers.current = null
        savedServers = servers.all
        phase = Phase.Unpaired
    }

    fun forget(server: ServerEntry) {
        if (servers.current == server) switchServer()
        servers.remove(server)
        savedServers = servers.all
    }

    private fun refresh(areas: Set<Area>) {
        val session = session ?: return
        revision++
        if (Area.CONNECTION in areas) connection = session.connection()
        if (Area.SEARCHES in areas) searches = session.searches()
        if (Area.TRANSFERS in areas) transfers = session.transfers()
        if (Area.ROOMS in areas) rooms = session.rooms()
        if (Area.PRIVATE_CHATS in areas) privateChats = session.privateChats()
        if (Area.SETTINGS in areas) limits = session.limits()
        if (Area.NOTICES in areas) {
            val notices = session.notices()
            if (notices.size > seenNotices) notice = notices.lastOrNull()
            seenNotices = notices.size
        }
    }

    fun dismissNotice() {
        notice = null
    }

    fun results(search: UInt): List<ResultView> = session?.searchResults(search).orEmpty()
    fun roomMessages(room: String): List<ChatLineView> = session?.roomMessages(room).orEmpty()
    fun privateMessages(user: String): List<ChatLineView> = session?.privateMessages(user).orEmpty()
    fun roomList(): List<RoomListing> = session?.roomList().orEmpty()

    fun logIn(username: String, password: String) = session?.logIn(username, password)
    fun logOut() = session?.logOut()

    fun search(query: String): UInt? {
        val session = session ?: return null
        val id = session.search(query)
        searches = session.searches()
        return id
    }

    fun closeSearch(id: UInt) {
        session?.closeSearch(id)
        searches = session?.searches().orEmpty()
    }

    fun download(result: ResultView) = session?.download(result.username, result.file)
    fun downloadFolder(result: ResultView) = session?.downloadFolder(result.username, result.file.folder)
    fun pause(transfer: TransferView) = session?.pauseTransfer(transfer.id)
    fun resume(transfer: TransferView) = session?.resumeTransfer(transfer.id)
    fun retry(transfer: TransferView) = session?.retryTransfer(transfer.id)
    fun remove(transfer: TransferView) = session?.removeTransfer(transfer.id)
    fun clearFinished() = session?.clearFinishedTransfers()
    fun refreshRoomList() = session?.refreshRoomList()
    fun join(room: String) = session?.joinRoom(room)
    fun leave(room: String) = session?.leaveRoom(room)
    fun say(text: String, room: String) = session?.sayInRoom(room, text)

    fun send(text: String, user: String) {
        session?.sendPrivateMessage(user, text)
        privateChats = session?.privateChats().orEmpty()
    }

    fun setLimits(limits: LimitsView) = session?.setLimits(limits)

    override fun onCleared() {
        session?.disconnect()
    }
}
