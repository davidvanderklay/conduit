package media.conduit.mobile

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonPrimitive
import media.conduit.mobile.account.StreamItem

@Serializable
data class P2pSource(
    val infoHash: String? = null,
    val magnet: String? = null,
    val fileIndex: Int? = null,
    val sources: List<String> = emptyList(),
)

@Serializable
data class P2pMediaFile(val index: Int, val name: String, val size: Long)

@Serializable
data class P2pStatus(
    val phase: String,
    val streamUrl: String? = null,
    val files: List<P2pMediaFile> = emptyList(),
    val fileIndex: Int? = null,
    val verifiedBytes: Long = 0,
    val downloadBytesPerSecond: Long = 0,
    val diskBudget: Long = 0,
    val diskBytes: Long = 0,
    val readyAheadBytes: Long = 0,
    val peers: Int = 0,
    val error: String? = null,
)

internal expect val p2pCompiled: Boolean
internal expect fun createP2pEngine(): EngineClient?

/** Fail a mode mismatch before enabling any torrent controls. */
val p2pAvailable: Boolean by lazy {
    val client = EngineClient()
    try {
        val state = client.dispatch(EngineAction.P2pCapabilities()) as EngineState.P2pCapabilities
        check(state.available == p2pCompiled) { "Native P2P build capability mismatch" }
        state.available
    } finally { client.close() }
}

/** Mirrors the "Allow P2P sources" device preference. Snapshot state, so stream lists redraw when it changes. */
internal var p2pPermitted by mutableStateOf(true)

/** Whether torrents may be offered and played: this build has an engine and the user permits it. */
internal val p2pAllowed: Boolean get() = p2pAvailable && p2pPermitted

internal interface P2pEnvironment {
    val cacheDirectory: String
    /** Mobile data, a hotspot, or a network the user asked to save data on. */
    fun metered(): Boolean
    fun appActive(): Boolean
}

@Composable
internal expect fun rememberP2pEnvironment(): P2pEnvironment

internal data class PreparedP2p(val url: String, val requestId: String)
internal class P2pFileSelectionRequired(val files: List<P2pMediaFile>) : IllegalStateException("Select a torrent file")

internal fun p2pFailureMessage(code: String?): String = when (code) {
    "p2p_no_peers" -> "Nobody is sharing this torrent right now. Try another source."
    "p2p_storage_limit" -> "There isn't enough free storage to play this video. Free up some space and try again."
    "p2p_file_selection" -> "This torrent has no video that can play. Try another source."
    else -> "Unable to stream this torrent. Try another source."
}

/** What the opening cover says while a torrent loads. */
internal fun torrentLoadStatus(status: P2pStatus?): String {
    if (status == null || status.phase == "resolving") return "Finding peers..."
    if (status.peers == 0) return "Connecting to peers..."
    val peers = if (status.peers == 1) "1 peer" else "${status.peers} peers"
    val tenths = status.downloadBytesPerSecond / 100_000
    return "Loading from $peers" + if (tenths > 0) " · ${tenths / 10}.${tenths % 10} MB/s" else ""
}

/** The app-level playback session owns this controller, including minimized
 * playback. Foreign calls and handle destruction are serialized off the UI thread. */
internal class P2pSessionController {
    private val mutex = Mutex()
    private var client: EngineClient? = null
    // Snapshot state, so the player host sees a torrent start and stop.
    private var requestId by mutableStateOf<String?>(null)
    val activeRequestId: String? get() = requestId
    /** The latest report from the active torrent, or null without one. */
    var status by mutableStateOf<P2pStatus?>(null)
        private set
    private var sequence = 0L

    suspend fun prepare(stream: StreamItem, environment: P2pEnvironment): PreparedP2p {
        var allocatedId: String? = null
        try {
            return withContext(Dispatchers.Default) {
                check(p2pAvailable) { "P2P is unavailable in this build" }
                check(p2pPermitted) { "P2P sources are turned off in Playback settings" }
                check(environment.appActive()) { "Open the app to start torrent playback" }
                val id = mutex.withLock {
                    closeLocked()
                    val index = stream.fileIdx?.jsonPrimitive?.intOrNull
                    require(stream.fileIdx == null || (index != null && index >= 0)) { "Invalid torrent file index" }
                    val engine = checkNotNull(createP2pEngine())
                    client = engine
                    val id = "p2p-${++sequence}"
                    requestId = id
                    allocatedId = id
                    val response = engine.dispatch(EngineAction.StartP2p(
                        requestId = id,
                        cacheDirectory = environment.cacheDirectory,
                        source = P2pSource(stream.infoHash, stream.url?.takeIf { it.startsWith("magnet:", ignoreCase = true) }, index, stream.sources),
                        metered = environment.metered(),
                    ))
                    checkSession(response)
                    id
                }
                // Not withTimeout: its exception is a cancellation, which callers rethrow without ending the load.
                withTimeoutOrNull(95_000L) {
                    while (true) {
                        check(environment.appActive()) { "Torrent lookup stopped while the app is inactive" }
                        val status = mutex.withLock {
                            check(requestId == id) { "Torrent session was closed" }
                            checkSession(checkNotNull(client).dispatch(EngineAction.P2pStatus(requestId = id)))
                        }
                        this@P2pSessionController.status = status
                        when (status.phase) {
                            "ready" -> return@withTimeoutOrNull PreparedP2p(checkNotNull(status.streamUrl), id)
                            "failed" -> {
                                if (status.error == "p2p_file_selection" && status.files.isNotEmpty()) throw P2pFileSelectionRequired(status.files)
                                error(p2pFailureMessage(status.error))
                            }
                            "closed" -> error("Torrent session was closed")
                        }
                        delay(500)
                    }
                    @Suppress("UNREACHABLE_CODE") error("unreachable")
                } ?: error(p2pFailureMessage("p2p_no_peers"))
            }
        } catch (cause: Throwable) {
            allocatedId?.let { id -> withContext(NonCancellable) { release(id) } }
            throw cause
        }
    }

    suspend fun update(paused: Boolean, allowed: Boolean) = withContext(Dispatchers.Default) {
        mutex.withLock {
            val id = requestId ?: return@withLock
            if (!allowed) closeLocked()
            else (client?.dispatch(EngineAction.PauseP2p(requestId = id, paused = paused)) as? EngineState.P2pSession)
                ?.let { status = it.status }
        }
    }

    suspend fun release(id: String? = null) = withContext(Dispatchers.Default) {
        mutex.withLock { if (id == null || requestId == id) closeLocked() }
    }

    private fun closeLocked() {
        client?.close()
        client = null
        requestId = null
        status = null
    }

    private fun checkSession(response: EngineState): P2pStatus = when (response) {
        is EngineState.P2pSession -> response.status
        is EngineState.Error -> error(response.message)
        else -> error("Unexpected torrent session response")
    }
}
