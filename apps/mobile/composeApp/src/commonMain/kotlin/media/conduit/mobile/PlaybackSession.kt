package media.conduit.mobile

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import media.conduit.mobile.account.CatalogItem
import media.conduit.mobile.account.DiagnosticLogStore
import media.conduit.mobile.account.PlaybackSource
import media.conduit.mobile.account.PlaybackQueueItem
import media.conduit.mobile.account.SubtitleItem
import media.conduit.mobile.account.StreamSource
import media.conduit.mobile.account.VideoItem
import media.conduit.mobile.downloads.isDownload
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

enum class PlaybackPresentation {
    FullScreen,
    Mini,
    SystemPip,
    Closed,
}

data class PlaybackIdentity(
    val profileId: String,
    val mediaType: String,
    val mediaId: String,
    val videoId: String,
)

/** Everything required to keep playing after the details screen leaves composition. */
data class PlaybackRequest(
    val identity: PlaybackIdentity,
    val url: String,
    val p2pRequestId: String? = null,
    val requestHeaders: Map<String, String> = emptyMap(),
    val subtitles: List<SubtitleItem> = emptyList(),
    val subtitlesResolved: Boolean = false,
    val title: String,
    val mediaName: String,
    val mediaAliases: List<String> = emptyList(),
    val artwork: String? = null,
    val logo: String? = null,
    val poster: String? = null,
    val episodeTitle: String? = null,
    val season: Int? = null,
    val episode: Int? = null,
    val startPositionMs: Long = 0,
    val source: PlaybackSource? = null,
    val autoRecoveryAttempt: Boolean = false,
    val manualSourceSwitch: Boolean = false,
    /** Changes for an intentional reload, even when the stream URL is unchanged. */
    val reloadKey: Long = 0L,
    val hasNextEpisode: Boolean = false,
    val nextEpisodeTitle: String? = null,
    val nextEpisodeArtwork: String? = null,
    val nextItemQueued: Boolean = false,
    val hasEpisodes: Boolean = false,
    val mediaItem: CatalogItem? = null,
    val episodes: List<VideoItem> = emptyList(),
)

sealed interface PlaybackCommand {
    data class PartyState(val seekMs: Long?, val rate: Float, val playing: Boolean) : PlaybackCommand
    data object Play : PlaybackCommand
    data object Pause : PlaybackCommand
    data class SeekTo(val positionMs: Long) : PlaybackCommand
    data object EnterSystemPip : PlaybackCommand
    data object RetryVideoOutput : PlaybackCommand
}

data class SequencedPlaybackCommand(
    val sequence: Long,
    val command: PlaybackCommand,
)

data class PlaybackSessionState(
    val request: PlaybackRequest? = null,
    val sessionId: String = "",
    val presentation: PlaybackPresentation = PlaybackPresentation.Closed,
    val playback: PlaybackState = PlaybackState(),
    val selectedAudioTrackId: String? = null,
    val selectedSubtitleTrackId: String? = null,
    val resizeMode: Int = 0,
    val systemPipAvailable: Boolean = false,
    val command: SequencedPlaybackCommand? = null,
    val episodePickerOpen: Boolean = false,
    val streamPicker: PlaybackStreamPickerState? = null,
    val queueOpen: Boolean = false,
    /** Why the current load gave up. The source may still be loading, and clears this if it starts. */
    val recoveryError: String? = null,
    /** Whether this session has ever been ready to show video. */
    val started: Boolean = false,
    /** The last state with a real position, because a player that loses its stream reports 0:00. */
    val lastPlayback: PlaybackState? = null,
    val transition: PlaybackTransition? = null,
    val notice: String? = null,
) {
    /** True while a replacement has no source yet, so [request] and [playback] still describe the outgoing title. */
    internal val resolvingReplacement: Boolean
        get() = transition != null && transition.loadingSessionId != sessionId

    /** The title being loaded or played, which the error panel acts on. */
    val targetIdentity: PlaybackIdentity? get() = transition?.identity ?: request?.identity

    /** The message for the error panel, or null while playback or automatic recovery can still proceed. */
    val presentedError: String?
        get() = when {
            request == null -> null
            resolvingReplacement -> recoveryError
            // Automatic recovery only covers a source that has not started.
            recoveryError != null || started || (!request.autoRecoveryAttempt && !request.manualSourceSwitch) ->
                playback.error ?: recoveryError
            else -> null
        }

    /** Whether the panel is about the video that was playing, not one that failed to load. */
    val failedMidPlay: Boolean get() = started && transition == null

    val errorTitle: String get() = if (failedMidPlay) "Playback stopped" else "Couldn't start this video"

    internal fun withPlayback(next: PlaybackState): PlaybackSessionState {
        val ready = next.readyToPresent
        return copy(
            playback = next,
            started = started || ready,
            lastPlayback = next.takeIf { !it.loading && it.durationMs > 0 && (it.error == null || it.positionMs > 0) }
                ?.copy(error = null) ?: lastPlayback,
            transition = transition?.takeUnless { ready && !resolvingReplacement },
            recoveryError = recoveryError?.takeUnless { ready && !resolvingReplacement },
        )
    }
}

private val PlaybackState.readyToPresent: Boolean
    get() = !loading && !buffering && error == null && videoWidth > 0 && videoHeight > 0

data class PlaybackTransition(
    val title: String,
    val mediaName: String,
    val artwork: String?,
    val logo: String? = null,
    val attemptId: Long = 0,
    val identity: PlaybackIdentity? = null,
    val loadingSessionId: String? = null,
    val resolutionStarted: Boolean = false,
    /** True while the viewer is being asked something, which must not count against the load limit. */
    val awaitingViewer: Boolean = false,
    /** How the outgoing video was playing, for [PlaybackSessionController.returnToOutgoing]. */
    val outgoingPlaying: Boolean = false,
    val outgoingMini: Boolean = false,
)

class PlaybackSessionCallbacks(
    val persist: suspend (PlaybackRequest, PlaybackState) -> Unit,
    val persistCheckpoint: suspend (PlaybackRequest, PlaybackState, PlaybackCheckpointIdentity) -> Unit =
        { request, playback, _ -> persist(request, playback) },
    val playNext: () -> Unit,
    val prefetchUpNext: () -> Unit = {},
    val openEpisodes: () -> Unit,
    val openSources: () -> Unit = {},
    val playQueueItem: (PlaybackQueueItem) -> Unit = {},
    /** Loads the current title again after it failed to start. */
    val retryLoad: () -> Unit = {},
    val manualSourceSwitchFailed: () -> Unit = {},
    val minimized: () -> Unit,
    val closed: () -> Unit,
    val selectEpisode: (String) -> Unit = {},
    val closeStreamPicker: () -> Unit = {},
    val backToEpisodes: () -> Unit = {},
    val selectStreamAddon: (String?) -> Unit = {},
    val retryStreams: () -> Unit = {},
    val selectStream: (StreamSource) -> Unit = {},
    val autoRecoveryFailed: (String) -> Unit = {},
)

data class PlaybackCheckpointIdentity(
    val sessionId: String,
    val sequence: Long,
)

@Stable
class PlaybackSessionController(
    private val scope: CoroutineScope,
) {
    private data class PendingPersistence(
        val request: PlaybackRequest,
        val playback: PlaybackState,
        val identity: PlaybackCheckpointIdentity,
        val callback: suspend (PlaybackRequest, PlaybackState, PlaybackCheckpointIdentity) -> Unit,
    )

    var state by mutableStateOf(PlaybackSessionState())
        private set

    var partyGuest by mutableStateOf(false)

    /** Episodes autoplay started since the viewer last touched the player or pressed a key. */
    var autoplayStreak by mutableIntStateOf(0)
        private set

    internal val p2p = P2pSessionController()

    private var callbacks: PlaybackSessionCallbacks? = null
    /** What the current video started with. No screen attaches these again for a download. */
    private var startedWith: PlaybackSessionCallbacks? = null

    /**
     * The details screen whose [callbacks] drive playback, while it is composed.
     * Its callbacks keep saving progress after it closes, but source, episode and
     * next-episode actions change that screen's state and need it on screen.
     */
    private var owner: Any? = null

    /** False after the owning details screen leaves composition, e.g. once minimized. */
    val hasLiveOwner: Boolean get() = owner != null

    private var queuedNext: PlaybackQueueItem? = null
    /** Session ids restart with the app. The server compares checkpoints of one session, so theirs must be unique. */
    @OptIn(ExperimentalUuidApi::class)
    private val launchId = Uuid.random().toString()
    private var commandSequence = 0L
    private var sessionSequence = 0L
    private var checkpointSequence = 0L
    /** What was last saved. Saving it again later would make an old position look newer than another device's. */
    private var lastSaved: List<Any?>? = null
    private var attemptSequence = 0L
    private var activeAttemptId: Long? = null
    private val pendingPersistence = linkedMapOf<String, PendingPersistence>()
    private var persistenceJob: Job? = null
    private var streamLookupJob: Job? = null

    /** Sources remain usable after the details screen's composition and scope end. */
    internal fun launchStreamLookup(block: suspend CoroutineScope.() -> Unit): Job {
        cancelStreamLookup()
        return scope.launch(start = CoroutineStart.LAZY, block = block).also { streamLookupJob = it }
    }

    private fun cancelStreamLookup() {
        streamLookupJob?.cancel()
        streamLookupJob = null
    }

    val currentAttemptId: Long? get() = activeAttemptId

    fun start(request: PlaybackRequest, callbacks: PlaybackSessionCallbacks, attemptId: Long? = activeAttemptId) {
        if (!isCurrentAttempt(attemptId)) return
        val transition = state.transition
        if (transition?.identity != null && transition.identity != request.identity) return
        val current = state.request
        val sameStream = current?.isSameStream(request) == true
        // The request carries the title's own art, which a transition begun
        // before its metadata loaded may lack.
        val cover = transition?.copy(
            artwork = request.artwork ?: transition.artwork,
            logo = request.logo ?: transition.logo,
        )
        DiagnosticLogStore.info(
            "playback/session",
            "start session=${if (sameStream) state.sessionId else "new"} video=${request.identity.videoId} startMs=${request.startPositionMs} reload=${request.reloadKey} sameStream=$sameStream",
        )
        if (current != null && !sameStream) persist()
        if (!sameStream) cancelStreamLookup()
        if (current?.p2pRequestId != null && current.p2pRequestId != request.p2pRequestId) {
            scope.launch { p2p.release(current.p2pRequestId) }
        }
        if (!sameStream) queuedNext = null
        this.callbacks = callbacks
        startedWith = callbacks
        state = if (sameStream) {
            // Reopening a minimized stream should resume the live player. Keeping
            // the existing playback state avoids rebuilding the stream and
            // leaving the details screen behind a second loading surface.
            state.copy(
                request = request,
                presentation = PlaybackPresentation.FullScreen,
                transition = cover?.takeIf { it.loadingSessionId == state.sessionId },
            )
        } else {
            // Keep the cover until this native load reports its first frame.
            // The bridge and its old drawable survive this state replacement.
            PlaybackSessionState(
                request = request,
                sessionId = "playback-${++sessionSequence}",
                presentation = PlaybackPresentation.FullScreen,
                notice = state.notice,
                transition = cover?.copy(loadingSessionId = "playback-$sessionSequence"),
                // A source found after the time limit loads behind the panel until it plays.
                recoveryError = state.recoveryError,
            )
        }
        if (!sameStream) {
            checkpointSequence = 0L
            lastSaved = null
        }
    }

    fun attach(identity: PlaybackIdentity, callbacks: PlaybackSessionCallbacks, owner: Any? = null) {
        val request = state.request
        // A download brought its own callbacks. A details screen's would retry or move on with an online stream.
        if (request?.identity != identity || request.isDownload) return
        this.callbacks = callbacks
        if (owner != null) this.owner = owner
    }

    /** Called by a details screen leaving composition; only its own registration is cleared. */
    fun releaseOwner(owner: Any) {
        if (this.owner === owner) this.owner = null
    }

    fun updatePlayback(playback: PlaybackState) {
        if (state.request == null) return
        state = state.withPlayback(playback)
    }

    fun updatePlayback(sessionId: String, streamKey: String, playback: PlaybackState) {
        val request = state.request ?: return
        if (state.sessionId == sessionId && request.streamKeyForPlayback() == streamKey) {
            updatePlayback(playback)
        }
    }

    fun updateSubtitles(identity: PlaybackIdentity, subtitles: List<SubtitleItem>, resolved: Boolean = true) {
        val request = state.request ?: return
        // A download brings its own subtitles, which add-ons can't replace without a connection.
        if (request.isDownload) return
        if (request.identity != identity || (request.subtitles == subtitles && request.subtitlesResolved == resolved)) return
        state = state.copy(request = request.copy(subtitles = subtitles, subtitlesResolved = resolved))
    }

    fun minimize(notifyOwner: Boolean = true) {
        if (state.request == null) return
        val hadStreamPicker = state.streamPicker != null
        if (hadStreamPicker) cancelStreamLookup()
        persist()
        state = state.copy(
            presentation = PlaybackPresentation.Mini,
            episodePickerOpen = false,
            streamPicker = null,
            queueOpen = false,
        )
        if (hadStreamPicker) callbacks?.closeStreamPicker?.invoke()
        if (notifyOwner) callbacks?.minimized?.invoke()
    }

    fun restore() {
        if (state.request == null) return
        state = state.copy(presentation = PlaybackPresentation.FullScreen)
    }

    fun leaveFullScreen(miniplayerOnBack: Boolean) {
        if (miniplayerOnBack) minimize() else close()
    }

    fun systemPipChanged(active: Boolean) {
        if (state.request == null || state.transition != null) return
        val wasInPip = state.presentation == PlaybackPresentation.SystemPip
        when {
            active && !wasInPip -> {
                persist()
                state = state.copy(presentation = PlaybackPresentation.SystemPip)
            }
            !active && wasInPip -> {
                state = state.copy(presentation = PlaybackPresentation.FullScreen)
                persist()
            }
        }
    }

    fun systemPipAvailabilityChanged(available: Boolean) {
        if (state.request != null && state.systemPipAvailable != available) {
            state = state.copy(systemPipAvailable = available)
        }
    }

    fun close(saveProgress: Boolean = true) {
        autoplayStreak = 0
        cancelStreamLookup()
        val closingP2pId = p2p.activeRequestId
        if (closingP2pId != null) scope.launch(start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED) {
            kotlinx.coroutines.withContext(kotlinx.coroutines.NonCancellable) { p2p.release(closingP2pId) }
        }
        if (state.request == null) {
            state = PlaybackSessionState()
            activeAttemptId = null
            return
        }
        if (saveProgress) persist()
        val closed = callbacks?.closed
        state = PlaybackSessionState()
        callbacks = null
        owner = null
        activeAttemptId = null
        queuedNext = null
        closed?.invoke()
    }

    fun persist() {
        val request = state.request ?: return
        // A source that never reported a position has nothing to save over the last one that did.
        val playback = state.lastPlayback ?: return
        val callbacks = callbacks ?: return
        val saved = listOf(request.identity, request.source, playback.positionMs, playback.durationMs, playback.ended, playback.videoWidth > 0)
        if (saved == lastSaved) return
        lastSaved = saved
        val identity = PlaybackCheckpointIdentity("$launchId-${state.sessionId}", ++checkpointSequence)
        pendingPersistence[request.persistenceKey()] = PendingPersistence(request, playback, identity, callbacks.persistCheckpoint)
        if (persistenceJob?.isActive != true) {
            persistenceJob = scope.launch { drainPersistence() }
        }
    }

    suspend fun flush() {
        persist()
        persistenceJob?.join()
    }

    private suspend fun drainPersistence() {
        while (true) {
            val next = pendingPersistence.entries.firstOrNull()?.let { (key, value) ->
                pendingPersistence.remove(key)
                value
            } ?: break
            runCatching { next.callback(next.request, next.playback, next.identity) }.onFailure { lastSaved = null }
        }
        persistenceJob = null
        if (pendingPersistence.isNotEmpty() && persistenceJob?.isActive != true) {
            persistenceJob = scope.launch { drainPersistence() }
        }
    }

    /** The next episode started without the viewer, counted toward asking if they are still watching. */
    fun autoplayNext() {
        autoplayStreak += 1
        playNext()
    }

    fun noteViewerInput() {
        if (autoplayStreak != 0) autoplayStreak = 0
    }

    fun playNext() {
        if (partyGuest) return
        if (state.request == null || state.transition != null) return
        DiagnosticLogStore.info(
            "playback/next",
            "requested from video=${state.request?.identity?.videoId} positionMs=${state.playback.positionMs}",
        )
        // The next-episode callback needs a live details screen to resolve sources.
        // Without one, open the episode through the app like a queued item.
        val item = queuedNext ?: state.request?.takeUnless { hasLiveOwner }?.let(::nextEpisodeItem)
        if (item != null) {
            playQueueItem(item)
            return
        }
        persist()
        callbacks?.playNext?.invoke()
    }

    fun updateQueuedNext(identity: PlaybackIdentity, item: PlaybackQueueItem?) {
        if (state.request?.identity == identity) queuedNext = item
    }

    /** Warm stream resolution for the next episode while the up-next banner is visible. */
    fun prefetchUpNext() {
        if (state.request == null || state.transition != null) return
        callbacks?.prefetchUpNext?.invoke()
    }

    /** Starts replacement before source resolution, while retaining the native surface. */
    fun beginTransition(
        title: String,
        mediaName: String,
        artwork: String?,
        logo: String? = null,
        identity: PlaybackIdentity? = null,
    ): Long? {
        if (state.request == null) return null
        if (identity != null && state.transition?.identity == identity && state.transition?.loadingSessionId == null) {
            state = state.copy(
                transition = state.transition?.copy(title = title, mediaName = mediaName, artwork = artwork, logo = logo),
                recoveryError = null,
            )
            return state.transition?.attemptId
        }
        persist()
        // One change of video can begin in steps, and only the first still sees it playing.
        val outgoing = state.transition
        val outgoingPlaying = outgoing?.outgoingPlaying
            ?: (!state.playback.ended && (state.playback.playing || state.playback.buffering))
        val outgoingMini = outgoing?.outgoingMini ?: (state.presentation == PlaybackPresentation.Mini)
        activeAttemptId = ++attemptSequence
        cancelStreamLookup()
        DiagnosticLogStore.info(
            "playback/transition",
            "begin attempt=$attemptSequence currentVideo=${state.request?.identity?.videoId} targetVideo=${identity?.videoId} title=$title",
        )
        send(PlaybackCommand.Pause)
        state = state.copy(
            presentation = PlaybackPresentation.FullScreen,
            transition = PlaybackTransition(
                title, mediaName, artwork, logo, attemptSequence, identity,
                outgoingPlaying = outgoingPlaying,
                outgoingMini = outgoingMini,
            ),
            recoveryError = null,
            episodePickerOpen = false,
            streamPicker = null,
            queueOpen = false,
        )
        return activeAttemptId
    }

    /** Opening an already-playing title restores it without resolving or reloading. */
    fun beginPlaybackIntent(identity: PlaybackIdentity, title: String, artwork: String?): Long? {
        if (state.request?.identity == identity && state.transition == null) {
            restore()
            return null
        }
        val sameTitle = state.request?.takeIf { it.identity.mediaId == identity.mediaId }
        return beginTransition(title, title, sameTitle?.artwork ?: artwork, sameTitle?.logo, identity)
    }

    fun isCurrentAttempt(attemptId: Long?): Boolean = activeAttemptId == attemptId

    fun resolving(attemptId: Long?) {
        if (isCurrentAttempt(attemptId)) {
            state = state.copy(transition = state.transition?.copy(resolutionStarted = true))
        }
    }

    fun attachTransition(identity: PlaybackIdentity, callbacks: PlaybackSessionCallbacks, owner: Any? = null) {
        val transition = state.transition
        if (transition?.identity != identity) return
        if (state.request?.isDownload == true && transition.loadingSessionId == state.sessionId) return
        this.callbacks = callbacks
        if (owner != null) this.owner = owner
    }

    fun cancelTransition() {
        if (state.request?.isDownload == true) callbacks = startedWith
        if (state.transition != null) state = state.copy(transition = null, recoveryError = null)
    }

    /**
     * Gives up on the replacement and goes back to the video it was replacing, as the viewer left it.
     * Returns that video, or null when there is none to go back to.
     */
    fun returnToOutgoing(): PlaybackRequest? {
        val transition = state.transition ?: return null
        if (!state.started) {
            close()
            return null
        }
        // The replacement's screen must not drive the outgoing video. Its own screen attaches again.
        owner = null
        state = state.copy(
            presentation = if (transition.outgoingMini) PlaybackPresentation.Mini else PlaybackPresentation.FullScreen,
        )
        cancelTransition()
        send(if (transition.outgoingPlaying) PlaybackCommand.Play else PlaybackCommand.Pause)
        return state.request
    }

    fun openEpisodes() {
        if (state.request == null) return
        state = state.copy(episodePickerOpen = true, queueOpen = false)
        callbacks?.openEpisodes?.invoke()
    }

    fun openSources() {
        if (state.request == null) return
        callbacks?.openSources?.invoke()
    }

    fun openQueue() {
        if (state.request == null) return
        val hadStreamPicker = state.streamPicker != null
        if (hadStreamPicker) cancelStreamLookup()
        state = state.copy(episodePickerOpen = false, streamPicker = null, queueOpen = true)
        if (hadStreamPicker) callbacks?.closeStreamPicker?.invoke()
    }

    fun closeQueue() {
        if (state.queueOpen) state = state.copy(queueOpen = false)
    }

    fun playQueueItem(item: PlaybackQueueItem) {
        if (partyGuest) return
        // A failed load keeps its transition, and must not block Skip item.
        if (state.request == null || (state.transition != null && state.presentedError == null)) return
        persist()
        val sameTitle = state.request?.takeIf { it.identity.mediaId == item.mediaId }
        beginTransition(
            title = queueItemPlaybackTitle(item),
            mediaName = item.name,
            artwork = sameTitle?.artwork ?: item.titleBackground ?: item.poster,
            logo = sameTitle?.logo,
        )
        state = state.copy(queueOpen = false)
        callbacks?.playQueueItem?.invoke(item)
    }

    fun closeEpisodes() {
        if (state.episodePickerOpen) state = state.copy(episodePickerOpen = false)
    }

    fun showStreamPicker(picker: PlaybackStreamPickerState) {
        if (state.request == null) return
        // A picker can be the recovery surface for a next transition. Keep the
        // transition mounted so the old native player cannot reappear behind it.
        state = state.copy(
            episodePickerOpen = false,
            streamPicker = picker,
            queueOpen = false,
        )
    }

    fun updateStreamPicker(picker: PlaybackStreamPickerState) {
        if (state.request == null || state.streamPicker == null) return
        state = state.copy(streamPicker = picker)
    }

    fun closeStreamPicker() {
        cancelStreamLookup()
        val picker = state.streamPicker ?: return
        state = state.copy(streamPicker = null)
        // Nothing else will pick a source for a replacement that has none.
        if (state.transition != null && state.transition?.loadingSessionId == null) {
            failLoad(picker.error ?: "No source was selected.")
        }
        callbacks?.closeStreamPicker?.invoke()
    }

    fun backToEpisodes() {
        cancelStreamLookup()
        if (state.streamPicker == null) return
        state = state.copy(
            streamPicker = null,
            episodePickerOpen = true,
        )
        callbacks?.backToEpisodes?.invoke()
    }

    fun selectStreamAddon(addonId: String?) {
        if (state.streamPicker == null) return
        callbacks?.selectStreamAddon?.invoke(addonId)
    }

    fun retryStreams() {
        if (state.streamPicker == null) return
        callbacks?.retryStreams?.invoke()
    }

    fun selectStream(source: StreamSource) {
        val picker = state.streamPicker ?: return
        if (source.stream.url == null) return
        DiagnosticLogStore.info(
            "playback/source",
            "manual source selected video=${picker.episode.id} addon=${source.addonId}",
        )
        beginTransition(
            title = picker.episode.displayTitle,
            mediaName = state.transition?.mediaName ?: state.request?.mediaName ?: picker.episode.displayTitle,
            artwork = state.transition?.artwork ?: state.request?.artwork,
            logo = state.transition?.logo ?: state.request?.logo,
            identity = state.transition?.identity ?: state.request?.identity?.copy(videoId = picker.episode.id),
        )
        callbacks?.selectStream?.invoke(source)
    }

    fun autoRecoveryFailed(sessionId: String, message: String) {
        if (state.sessionId == sessionId && state.request?.autoRecoveryAttempt == true && !state.started) {
            // Loading the next source would close the picker while the viewer is choosing one.
            if (state.streamPicker != null) failLoad(message)
            else callbacks?.autoRecoveryFailed?.invoke(message)
        }
    }

    fun exhaustAutoRecovery(sessionId: String, message: String) {
        if (state.sessionId == sessionId && state.request?.autoRecoveryAttempt == true) {
            failLoad(message)
        }
    }

    /** Ends a load in the error panel without stopping it, so a slow source can still start. */
    fun failLoad(message: String) {
        if (state.request == null) return
        DiagnosticLogStore.warn("playback/session", "load failed session=${state.sessionId} video=${state.targetIdentity?.videoId}")
        state = state.copy(recoveryError = message)
    }

    /** Pauses the load limit while the viewer answers a question about this load, such as where to resume. */
    fun setAwaitingViewer(attemptId: Long?, awaiting: Boolean) {
        val transition = state.transition?.takeIf { it.attemptId == attemptId } ?: return
        state = state.copy(transition = transition.copy(awaitingViewer = awaiting))
    }

    /** Whether the title being loaded is a running torrent. */
    val torrentLoading: Boolean
        get() = isLoadingTorrent(p2p.activeRequestId, state)

    /** Called when a load outlives [PlaybackLoadTimeoutMs] or [TorrentLoadTimeoutMs]. Ignored once that load has moved on. */
    fun loadTimedOut(attemptId: Long?) {
        if (state.transition?.attemptId != attemptId || state.transition?.awaitingViewer == true) return
        if (state.streamPicker != null || (state.transition == null && state.playback.readyToPresent)) return
        failLoad(
            if (torrentLoading) "This torrent is slow to start. Try again to keep waiting, or choose another source."
            else "This video took too long to start. Try again or choose another source.",
        )
    }

    /** Retry from the error panel. A load that never started has no player state worth keeping. */
    fun retry() {
        val request = state.request ?: return
        val neverStarted = state.transition != null || !state.started
        val last = state.lastPlayback
        if (neverStarted && torrentLoading && (state.resolvingReplacement || state.playback.error == null)) {
            // It still loads behind the panel. A new load would throw away the peers and data it has.
            state = state.copy(recoveryError = null)
            return
        }
        if (!neverStarted && last != null) {
            // Load the source again where it stopped, because the player may have lost that position.
            state = state.copy(
                request = request.copy(startPositionMs = last.positionMs),
                sessionId = "playback-${++sessionSequence}",
                playback = PlaybackState(),
                recoveryError = null,
            )
            checkpointSequence = 0L
            return
        }
        state = state.copy(playback = state.playback.copy(error = null), recoveryError = null)
        if (neverStarted) callbacks?.retryLoad?.invoke() else send(PlaybackCommand.RetryVideoOutput)
    }

    fun manualSourceSwitchFailed(sessionId: String) {
        if (state.sessionId == sessionId && state.request?.manualSourceSwitch == true && !state.started) {
            callbacks?.manualSourceSwitchFailed?.invoke()
        }
    }

    fun showNotice(message: String) {
        if (state.request != null) state = state.copy(notice = message)
    }

    fun dismissNotice() {
        if (state.notice != null) state = state.copy(notice = null)
    }

    fun selectEpisode(videoId: String) {
        if (partyGuest) return
        if (state.request == null) return
        closeEpisodes()
        callbacks?.selectEpisode?.invoke(videoId)
    }

    fun sendPartyState(seekMs: Long?, rate: Float, playing: Boolean) {
        send(PlaybackCommand.PartyState(seekMs, rate, playing))
    }

    fun send(command: PlaybackCommand) {
        if (partyGuest && (command is PlaybackCommand.Play || command is PlaybackCommand.Pause || command is PlaybackCommand.SeekTo)) return
        if (state.request == null) return
        commandSequence += 1
        state = state.copy(command = SequencedPlaybackCommand(commandSequence, command))
    }
}

private fun PlaybackRequest.isSameStream(other: PlaybackRequest): Boolean =
    identity == other.identity &&
        url == other.url &&
        requestHeaders == other.requestHeaders &&
        reloadKey == other.reloadKey

internal fun PlaybackRequest.streamKeyForPlayback(): String =
    buildString {
        append(identity.profileId)
        append(':')
        append(identity.mediaType)
        append(':')
        append(identity.mediaId)
        append(':')
        append(identity.videoId)
        append('|')
        append(url)
        append('|')
        append(requestHeaders)
        append('|')
        append(reloadKey)
    }

internal fun playbackRequestMatchesStream(
    request: PlaybackRequest?,
    mediaId: String,
    videoId: String,
    url: String?,
): Boolean = request?.let {
    it.identity.mediaId == mediaId &&
        it.identity.videoId == videoId &&
        it.url == url
} == true

/** A replacement title uses its own resume point; a source switch retains live progress. */
internal fun sourceSwitchStartPosition(
    session: PlaybackSessionState,
    target: PlaybackIdentity?,
    savedPositionMs: Long,
): Long {
    val playback = session.lastPlayback ?: session.playback
    return if (target != null && session.request?.identity == target && playback.durationMs > 0) {
        playback.positionMs
    } else {
        savedPositionMs
    }
}

/** A torrent that a new title is replacing does not count, because it is not what loads. */
internal fun isLoadingTorrent(activeRequestId: String?, state: PlaybackSessionState): Boolean {
    if (activeRequestId == null) return false
    val request = state.request ?: return true
    return (activeRequestId != request.p2pRequestId) == state.resolvingReplacement
}

internal fun savedStreamStartupStalled(
    request: PlaybackRequest,
    playback: PlaybackState,
): Boolean = request.autoRecoveryAttempt &&
    playbackStartupStalled(playback)

internal fun manualSourceSwitchStartupStalled(
    request: PlaybackRequest,
    playback: PlaybackState,
): Boolean = request.manualSourceSwitch &&
    playbackStartupStalled(playback)

// MPV can publish a demux timestamp and metadata dimensions before it presents
// a frame. Its loading flag remains authoritative until that first frame exists.
private fun playbackStartupStalled(playback: PlaybackState): Boolean =
    !playback.playing &&
    !playback.ended &&
    (
        playback.loading ||
            playback.videoWidth <= 0 ||
            playback.videoHeight <= 0
    )

private fun PlaybackRequest.persistenceKey(): String =
    "${identity.profileId}\u0000${identity.videoId}"

fun transitionPlaybackPresentation(
    current: PlaybackPresentation,
    command: PlaybackPresentationCommand,
): PlaybackPresentation = when (command) {
    PlaybackPresentationCommand.Minimize -> if (current == PlaybackPresentation.Closed) current else PlaybackPresentation.Mini
    PlaybackPresentationCommand.Restore -> if (current == PlaybackPresentation.Closed) current else PlaybackPresentation.FullScreen
    PlaybackPresentationCommand.EnterSystemPip -> if (current == PlaybackPresentation.Closed) current else PlaybackPresentation.SystemPip
    PlaybackPresentationCommand.ExitSystemPip -> if (current == PlaybackPresentation.SystemPip) PlaybackPresentation.FullScreen else current
    PlaybackPresentationCommand.Close -> PlaybackPresentation.Closed
}

enum class PlaybackPresentationCommand {
    Minimize,
    Restore,
    EnterSystemPip,
    ExitSystemPip,
    Close,
}

fun clampPipAspectRatio(width: Int, height: Int): Pair<Int, Int> {
    val safeWidth = width.coerceAtLeast(1)
    val safeHeight = height.coerceAtLeast(1)
    val ratio = safeWidth.toDouble() / safeHeight
    return when {
        ratio > 2.39 -> 239 to 100
        ratio < 1.0 / 2.39 -> 100 to 239
        else -> safeWidth to safeHeight
    }
}

fun playbackAspectRatio(width: Int, height: Int): Float {
    if (width <= 0 || height <= 0) return 16f / 9f
    val (safeWidth, safeHeight) = clampPipAspectRatio(width, height)
    return safeWidth.toFloat() / safeHeight.toFloat()
}

/** Autoplayed episodes after the one the viewer started, so the third episode in a row asks. */
private const val AutoplayedEpisodesBeforeAsking = 2

/** Whether the up-next prompt asks "Still watching?" and autoplay waits for an answer. */
internal fun shouldAskStillWatching(enabled: Boolean, autoplayStreak: Int): Boolean =
    enabled && autoplayStreak >= AutoplayedEpisodesBeforeAsking
