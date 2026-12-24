package media.conduit.mobile.downloads

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import media.conduit.mobile.PlaybackIdentity
import media.conduit.mobile.PlaybackProgressOutbox
import media.conduit.mobile.PlaybackResumeDecision
import media.conduit.mobile.PlaybackResumeDialog
import media.conduit.mobile.PlaybackSessionCallbacks
import media.conduit.mobile.PlaybackSessionController
import media.conduit.mobile.account.AgeLimit
import media.conduit.mobile.account.CatalogItem
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.InstalledAddonSummary
import media.conduit.mobile.account.MetaItem
import media.conduit.mobile.account.PlaybackQueueItem
import media.conduit.mobile.account.ProfileSnapshot
import media.conduit.mobile.account.ProgressSummary
import media.conduit.mobile.account.StreamSource
import media.conduit.mobile.account.SubtitleItem
import media.conduit.mobile.account.VideoItem
import media.conduit.mobile.account.playbackSourceForStream
import media.conduit.mobile.account.progressAliases
import media.conduit.mobile.account.requestHeaders
import media.conduit.mobile.account.sourceSubtitles
import media.conduit.mobile.displayTitle
import media.conduit.mobile.foundation.DevicePreferences
import media.conduit.mobile.playbackResumeDecision
import media.conduit.mobile.playbackStartPosition
import media.conduit.mobile.rated
import media.conduit.mobile.resolveProgressState
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

/** The active profile's downloads. Null where saving videos isn't supported. */
internal val LocalDownloads = staticCompositionLocalOf<ProfileDownloads?> { null }

/** One profile's downloads, and playing them without the details screen that finding a stream needs. */
internal class ProfileDownloads(
    val downloads: Downloads,
    private val account: String,
    private val profileId: String,
    private val ageLimit: AgeLimit?,
    private val session: PlaybackSessionController,
    private val outbox: PlaybackProgressOutbox,
    private val baseUrl: String,
    private val token: String,
    private val accountId: String,
    private val snapshot: () -> ProfileSnapshot?,
    private val preferences: () -> DevicePreferences,
    val openScreen: () -> Unit,
) {
    var onProgressChanged: (ProgressSummary) -> Unit = {}
    var onPlayQueueItem: (PlaybackQueueItem) -> Unit = {}

    /** The download waiting for the viewer to choose between resuming and starting over. */
    private var asking by mutableStateOf<Pair<Download, Long>?>(null)

    fun belongsHere(download: Download) = download.account == account && download.profileId == profileId

    fun find(items: List<Download>, mediaId: String, videoId: String): Download? =
        items.firstOrNull { belongsHere(it) && it.mediaId == mediaId && it.videoId == videoId && ageLimit?.allows(it.rated()) != false }

    /** Plays the finished download of this title or episode, if there is one, from where the viewer left off. */
    fun playSaved(item: CatalogItem, videoId: String?): Boolean {
        val target = videoId ?: item.id.takeIf { item.type != "series" } ?: return false
        val saved = find(downloads.items.value, item.id, target)?.takeIf { it.state == DownloadState.Done } ?: return false
        play(saved, resume = true)
        return true
    }

    fun play(download: Download, resume: Boolean = false) {
        val position = playbackStartPosition(progressOf(download))
        when (val decision = playbackResumeDecision(preferences().resumeBehavior, position, explicitPositionMs = position.takeIf { resume })) {
            is PlaybackResumeDecision.Start -> start(download, decision.positionMs)
            is PlaybackResumeDecision.Ask -> asking = download to decision.positionMs
        }
    }

    @Composable
    fun ResumePrompt() {
        val (download, position) = asking ?: return
        if (ageLimit?.allows(download.rated()) == false) return
        PlaybackResumeDialog(
            positionMs = position,
            onResume = { asking = null; start(download, position) },
            onRestart = { asking = null; start(download, 0) },
            onDismiss = { asking = null },
        )
    }

    /** Queues [source] with everything needed to show, play and sync it later without a connection. */
    @OptIn(ExperimentalUuidApi::class)
    fun download(
        source: StreamSource,
        item: CatalogItem,
        meta: MetaItem?,
        video: VideoItem?,
        videoId: String,
        addons: List<InstalledAddonSummary>,
        api: ConduitApi,
    ) {
        val languages = preferences().let { listOf(it.preferredSubtitleLanguage, it.secondarySubtitleLanguage) }
        val offered = source.stream.sourceSubtitles()
        val added = downloads.add(
            Download(
                id = Uuid.random().toString(),
                account = account,
                profileId = profileId,
                mediaType = item.type,
                mediaId = item.id,
                videoId = videoId,
                name = meta?.name ?: item.name,
                source = playbackSourceForStream(source.addonId, source.stream),
                url = checkNotNull(source.stream.url),
                headers = source.stream.requestHeaders(),
                videoTitle = video?.displayTitle,
                season = video?.season,
                episode = video?.episode,
                aliases = meta?.progressAliases().orEmpty(),
                poster = meta?.poster ?: item.poster,
                artwork = video?.thumbnail ?: meta?.background ?: item.background,
                logo = meta?.logo,
                rating = ageLimit?.rating(item.rated()),
                subtitles = offered,
            ),
        )
        // Add-ons can be slow to answer, and subtitles are only fetched once the video is complete.
        downloads.findSubtitles(added.id) { subtitlesToSave(offered, api.loadSubtitles(addons, item.type, videoId), languages) }
    }

    private fun progressOf(download: Download): ProgressSummary? = snapshot()?.progress?.firstOrNull {
        it.mediaType == download.mediaType && it.mediaId == download.mediaId && it.videoId == download.videoId
    }

    private fun start(download: Download, positionMs: Long, reloadKey: Long = 0) {
        val next = nextDownloadedEpisode(downloads.items.value, download)
        val request = downloads.playbackRequest(download, positionMs, reloadKey, next)
        if (session.state.request != null) {
            session.beginTransition(request.title, download.name, download.artwork, download.logo, request.identity)
        }
        session.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                persistCheckpoint = { played, state, checkpoint ->
                    val existing = progressOf(download)
                    resolveProgressState(state, existing)?.let { resolved ->
                        outbox.enqueue(
                            baseUrl = baseUrl,
                            token = token,
                            accountId = accountId,
                            request = played,
                            playback = state.copy(positionMs = resolved.positionMs, durationMs = resolved.durationMs),
                            identity = checkpoint,
                            existing = existing,
                            watchedOverride = resolved.watched,
                        )?.let { onProgressChanged(it.progress) }
                    }
                },
                playNext = { next?.let { start(it, playbackStartPosition(progressOf(it))) } },
                openEpisodes = {},
                playQueueItem = { onPlayQueueItem(it) },
                retryLoad = { start(download, session.state.lastPlayback?.positionMs ?: positionMs, reloadKey + 1) },
                minimized = {},
                closed = {},
            ),
            session.currentAttemptId,
        )
    }
}
