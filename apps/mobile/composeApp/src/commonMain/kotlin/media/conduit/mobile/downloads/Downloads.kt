package media.conduit.mobile.downloads

import androidx.compose.runtime.Composable
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.getAndUpdate
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import media.conduit.mobile.PlaybackIdentity
import media.conduit.mobile.PlaybackRequest
import media.conduit.mobile.account.Certification
import media.conduit.mobile.account.LifecycleDiagnostics
import media.conduit.mobile.account.PlaybackSource
import media.conduit.mobile.account.RatedTitle
import media.conduit.mobile.account.StreamItem
import media.conduit.mobile.account.SubtitleItem
import media.conduit.mobile.account.key
import media.conduit.mobile.foundation.SecureStore
import media.conduit.mobile.playbackTitle
import media.conduit.mobile.sameLanguage

@Serializable
enum class DownloadState { Queued, Paused, Failed, Done }

/**
 * A movie or episode kept on this device. The link, its headers and the subtitle links can hold
 * credentials, so the whole record is only stored encrypted and never logged.
 */
@Serializable
data class Download(
    val id: String,
    /** The server and account it belongs to. With [profileId], decides who sees it. */
    val account: String,
    val profileId: String,
    val mediaType: String,
    val mediaId: String,
    val videoId: String,
    val name: String,
    val source: PlaybackSource,
    val url: String,
    val headers: Map<String, String> = emptyMap(),
    val videoTitle: String? = null,
    val season: Int? = null,
    val episode: Int? = null,
    val aliases: List<String> = emptyList(),
    val poster: String? = null,
    val artwork: String? = null,
    val logo: String? = null,
    val subtitles: List<SubtitleItem> = emptyList(),
    /** Subtitles on this device, with the file name in place of the link. */
    val savedSubtitles: List<SubtitleItem> = emptyList(),
    val posterSaved: Boolean = false,
    /** The age rating last heard from the server, for a profile with an age limit that is offline. */
    val rating: String? = null,
    val state: DownloadState = DownloadState.Queued,
    val totalBytes: Long? = null,
    val etag: String? = null,
    /** False once the server ignored a request for the rest of the file. */
    val canResume: Boolean = true,
    val error: String? = null,
    /** What iOS needs to continue a transfer it stopped, and how far that one got. */
    val resumeData: String? = null,
    val receivedBytes: Long = 0,
    /**
     * iOS transfers that stopped in a row without passing [furthestBytes]. Kept here because iOS may close the
     * app between two of them.
     */
    val attempts: Int = 0,
    val furthestBytes: Long = 0,
) {
    val episodeLabel: String?
        get() = videoTitle?.let { title -> if (season != null && episode != null) "S${season}E$episode · $title" else title }
}

/** What the platform does for [Downloads]: private files, and transfers that outlive the app's screen. */
interface DownloadPlatform {
    fun savedBytes(id: String): Long
    fun fileUrl(id: String, name: String): String
    fun deleteFiles(id: String)
    fun deleteFilesExcept(ids: Set<String>)
    fun freeBytes(): Long
    /** False for unencrypted links the system won't let the app open. */
    fun allows(url: String): Boolean = true
    /** Works through everything queued, one at a time. Safe to call when it already is. */
    fun transferQueued()
}

/** Everything saved for offline viewing on this device. One instance serves the UI and background transfers. */
class Downloads(
    private val store: SecureStore,
    private val platform: DownloadPlatform,
    val scope: CoroutineScope,
) {
    private val stored = store.get(StoreKey)
        ?.let { saved -> runCatching { json.decodeFromString<List<Download>>(saved) }.getOrNull() }
    /** iOS keeps the list when the app is deleted, but not the videos. */
    private val restored = stored.orEmpty().filterNot { it.state == DownloadState.Done && platform.savedBytes(it.id) == 0L }
    private val _items = MutableStateFlow(restored)
    val items: StateFlow<List<Download>> = _items.asStateFlow()

    private val _savedBytes = MutableStateFlow(restored.associate { it.id to maxOf(platform.savedBytes(it.id), it.receivedBytes) })
    val savedBytes: StateFlow<Map<String, Long>> = _savedBytes.asStateFlow()

    /** What is being transferred now. Everything else that is queued waits for its turn or for a connection. */
    private val _active = MutableStateFlow(emptySet<String>())
    val active: StateFlow<Set<String>> = _active.asStateFlow()

    private val subtitleSearches = MutableStateFlow<Map<String, Job>>(emptyMap())

    val freeBytes: Long get() = platform.freeBytes()

    internal fun canSave(stream: StreamItem) = canDownload(stream) && platform.allows(stream.url.orEmpty())

    init {
        // A single writer, so an older list never replaces a newer one.
        scope.launch {
            _items.collect { items ->
                if (items === restored) return@collect
                runCatching { store.put(StoreKey, json.encodeToString(items)) }
                    .onFailure { LifecycleDiagnostics.event("downloads.store.failed", "type=${it::class.simpleName}") }
            }
        }
        // Files whose removal was cut short. An unreadable list says nothing about them, so they stay.
        if (stored != null) scope.launch { platform.deleteFilesExcept(restored.map(Download::id).toSet()) }
        if (next() != null) platform.transferQueued()
    }

    fun find(id: String): Download? = _items.value.firstOrNull { it.id == id }

    fun next(): Download? = _items.value.firstOrNull { it.state == DownloadState.Queued }

    /**
     * Saves one copy of each video per profile. Choosing a source again for one that failed renews its link and
     * continues with what was already saved, as long as the new link leads to a file of the same size.
     */
    fun add(download: Download): Download {
        var added = download
        _items.update { items ->
            val existing = items.firstOrNull { it.isSameVideo(download) }
            added = when {
                existing == null -> download
                existing.state == DownloadState.Failed -> download.copy(id = existing.id, totalBytes = existing.totalBytes)
                else -> return@update items.also { added = existing }
            }
            items.filterNot { it.id == added.id } + added
        }
        platform.transferQueued()
        return added
    }

    fun pause(id: String) = update(id) { if (it.state == DownloadState.Queued) it.copy(state = DownloadState.Paused) else it }

    /** Continues a paused download, or tries a failed one again. */
    fun resume(id: String) {
        update(id) { if (it.state == DownloadState.Done) it else it.copy(state = DownloadState.Queued, error = null, attempts = 0) }
        platform.transferQueued()
    }

    fun remove(id: String) {
        _items.update { items -> items.filterNot { it.id == id } }
        _savedBytes.update { it - id }
        subtitleSearches.getAndUpdate { it - id }[id]?.cancel()
        scope.launch { platform.deleteFiles(id) }
    }

    fun removeAccount(account: String) = _items.value.filter { it.account == account }.forEach { remove(it.id) }

    /** The known ratings of what a profile saved. A title without one stays hidden until the server can be asked. */
    internal fun ratings(account: String, profileId: String): List<Certification> = _items.value
        .filter { it.account == account && it.profileId == profileId && it.rating != null }
        .map { Certification(it.mediaType, it.mediaId, it.rating) }

    internal fun rated(account: String, profileId: String, titles: List<Certification>) {
        val ratings = titles.associate { RatedTitle(it.type, it.id).key to it.rating }
        _items.update { items ->
            items.map { item ->
                val key = item.rated().key
                if (item.account == account && item.profileId == profileId && key in ratings) item.copy(rating = ratings[key]) else item
            }
        }
    }

    fun update(id: String, change: (Download) -> Download) =
        _items.update { items -> items.map { if (it.id == id) change(it) else it } }

    /** Looks for subtitles while the video downloads. Choosing a source again replaces an earlier search. */
    internal fun findSubtitles(id: String, search: suspend () -> List<SubtitleItem>) {
        val job = scope.launch(start = CoroutineStart.LAZY) {
            val found = search()
            update(id) { it.copy(subtitles = found) }
        }
        subtitleSearches.getAndUpdate { it + (id to job) }[id]?.cancel()
        job.start()
    }

    /** A small video can be complete before the add-ons have answered. */
    internal suspend fun awaitSubtitles(id: String) {
        withTimeoutOrNull(SubtitleSearchLimit) { subtitleSearches.value[id]?.join() }
    }

    internal fun transferring(ids: Set<String>) { _active.value = ids }

    internal fun saved(id: String, bytes: Long) {
        if (find(id) != null) _savedBytes.update { it + (id to bytes) }
    }

    internal fun posterUrl(download: Download): String? =
        if (download.posterSaved) platform.fileUrl(download.id, PosterFile) else download.poster

    internal fun playbackRequest(
        download: Download,
        startPositionMs: Long,
        reloadKey: Long,
        next: Download?,
    ) = PlaybackRequest(
        identity = PlaybackIdentity(download.profileId, download.mediaType, download.mediaId, download.videoId),
        url = platform.fileUrl(download.id, VideoFile),
        subtitles = download.savedSubtitles.map { it.copy(url = platform.fileUrl(download.id, it.url)) },
        subtitlesResolved = true,
        title = if (download.videoTitle == null) download.name
            else playbackTitle(download.videoTitle, download.name, download.season, download.episode),
        mediaName = listOfNotNull(download.name, download.videoTitle).joinToString("  ·  "),
        mediaAliases = download.aliases,
        artwork = download.artwork,
        logo = download.logo,
        poster = download.poster,
        episodeTitle = download.videoTitle,
        season = download.season,
        episode = download.episode,
        startPositionMs = startPositionMs,
        source = download.source,
        reloadKey = reloadKey,
        hasNextEpisode = next != null,
        nextEpisodeTitle = next?.episodeLabel,
        nextEpisodeArtwork = next?.artwork,
    )

    internal companion object {
        const val VideoFile = "video"
        const val PosterFile = "poster"
        private val SubtitleSearchLimit = 30.seconds
        private const val StoreKey = "downloads.v1"
        private val json = Json { ignoreUnknownKeys = true; explicitNulls = false }
    }
}

/** This device's downloads, or null where saving videos isn't supported. */
@Composable
expect fun rememberDownloads(): Downloads?

/** Asks once for whatever the platform needs to show transfer progress outside the app. */
@Composable
internal expect fun rememberDownloadPermission(): () -> Unit

internal fun Download.rated() = RatedTitle(mediaType, mediaId)

internal fun Download.isSameVideo(other: Download) =
    account == other.account && profileId == other.profileId && mediaId == other.mediaId && videoId == other.videoId

internal val PlaybackRequest.isDownload: Boolean get() = url.startsWith("file:")

/** Torrents need a peer-to-peer engine and segmented streams have no single file, so neither can be saved. */
internal fun canDownload(stream: StreamItem): Boolean {
    val url = stream.url?.lowercase()?.substringBefore('#') ?: return false
    return (url.startsWith("http://") || url.startsWith("https://")) &&
        listOf(".m3u8", "format=m3u8", ".mpd", "format=mpd", ".ism").none { it in url }
}

/** The episode right after this one, if it is downloaded too. A gap is not skipped, as that would spoil the story. */
internal fun nextDownloadedEpisode(items: List<Download>, current: Download): Download? {
    val episode = current.episode ?: return null
    return items.firstOrNull {
        it.state == DownloadState.Done && it.account == current.account && it.profileId == current.profileId &&
            it.mediaId == current.mediaId && it.season == current.season && it.episode == episode + 1
    }
}

/** Subtitles worth saving: a few for every language, the viewer's own languages first. */
internal fun subtitlesToSave(source: List<SubtitleItem>, addons: List<SubtitleItem>, languages: List<String?>): List<SubtitleItem> {
    val byLanguage = addons.groupBy { it.lang }
    val preferred = byLanguage.keys.filter { lang -> languages.any { it != null && sameLanguage(it, lang) } }
    val picked = (preferred + (byLanguage.keys - preferred.toSet())).flatMap { byLanguage.getValue(it).take(SubtitlesPerLanguage) }
    return (source + picked).distinctBy(SubtitleItem::url).take(MaxSubtitles)
}

private const val SubtitlesPerLanguage = 2
private const val MaxSubtitles = 24
