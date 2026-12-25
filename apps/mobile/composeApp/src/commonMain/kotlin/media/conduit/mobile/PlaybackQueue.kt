package media.conduit.mobile

import media.conduit.mobile.account.CatalogItem
import media.conduit.mobile.account.PlaybackQueueItem
import media.conduit.mobile.account.VideoItem

internal fun canQueueEpisode(video: VideoItem, today: String): Boolean = video.isReleasedOrAvailable(today)

internal fun playbackQueueItem(item: CatalogItem, video: VideoItem? = null): PlaybackQueueItem? {
    if (item.type == "series" && video == null) return null
    return PlaybackQueueItem(
        mediaType = item.type,
        mediaId = item.id,
        videoId = video?.id ?: item.id,
        name = item.name,
        poster = item.poster,
        artwork = video?.thumbnail ?: item.background,
        videoTitle = video?.title ?: video?.name,
        season = video?.season,
        episode = video?.episode,
    )
}

/** The episode after the one in [request], found without its details screen. */
internal fun nextEpisodeItem(request: PlaybackRequest): PlaybackQueueItem? {
    val item = request.mediaItem ?: return null
    val season = request.season ?: return null
    // Built from the request because its episode list leaves out specials.
    val current = VideoItem(request.identity.videoId, season = season, episode = request.episode)
    val next = orderedPlayableEpisodes(request.episodes)
        .firstOrNull { compareEpisodeCoordinates(it, current) > 0 } ?: return null
    return playbackQueueItem(item, next)
}

/**
 * A queued episode stores its own thumbnail as artwork, so only other items
 * have art that represents the whole title.
 */
internal val PlaybackQueueItem.titleBackground: String?
    get() = artwork.takeIf { mediaType != "series" }

internal fun List<PlaybackQueueItem>.addToQueue(item: PlaybackQueueItem): List<PlaybackQueueItem> =
    if (any { it.key == item.key }) this else this + item

internal fun List<PlaybackQueueItem>.moveToQueueFront(item: PlaybackQueueItem): List<PlaybackQueueItem> =
    listOf(item) + filterNot { it.key == item.key }

internal fun List<PlaybackQueueItem>.removeFromQueue(key: String): List<PlaybackQueueItem> =
    filterNot { it.key == key }

internal fun playbackTitle(
    title: String?,
    fallback: String,
    season: Int?,
    episode: Int?,
): String {
    val episodeLabel = if (season != null && episode != null) {
        "(${season}x${episode})"
    } else {
        null
    }
    return listOfNotNull(
        title?.takeIf(String::isNotBlank),
        episodeLabel,
    ).joinToString(" - ").ifBlank { fallback }
}

/** The episode under the show name in the player. The number comes first, so a long name cannot cut it off. */
internal fun playerEpisodeLabel(request: PlaybackRequest): String? = listOfNotNull(
    request.season?.let { "S${it}E${request.episode ?: 0}" },
    request.episodeTitle?.takeIf { it.isNotBlank() && it != request.mediaItem?.name },
).joinToString(" · ").ifBlank { null }

internal fun queueItemPlaybackTitle(item: PlaybackQueueItem): String = playbackTitle(
    title = item.videoTitle,
    fallback = item.name,
    season = item.season,
    episode = item.episode,
)

internal fun queueAfterPlaybackStarted(
    queue: List<PlaybackQueueItem>,
    mediaId: String,
    videoId: String,
): List<PlaybackQueueItem> = queue.filterNot { it.mediaId == mediaId && it.videoId == videoId }

/**
 * The queue after Skip item, or null when there is nothing to skip to. An item leaves the queue once it
 * starts, so one that fails [midPlay] skips to whatever is queued next.
 */
internal fun queueAfterSkip(queue: List<PlaybackQueueItem>, failed: PlaybackIdentity?, midPlay: Boolean): List<PlaybackQueueItem>? {
    val queued = queue.firstOrNull { it.mediaId == failed?.mediaId && it.videoId == failed.videoId }
    return if (queued != null) queue.removeFromQueue(queued.key) else queue.takeIf { midPlay && it.isNotEmpty() }
}

internal fun nextQueuedItem(
    queue: List<PlaybackQueueItem>,
    mediaId: String,
    videoId: String,
): PlaybackQueueItem? = queue.firstOrNull { it.mediaId != mediaId || it.videoId != videoId }

internal data class PlaybackUpNext(
    val nextEpisodeTitle: String?,
    val nextEpisodeArtwork: String?,
    val nextItemQueued: Boolean,
    val episodeLabel: String? = null,
    val queuedItem: PlaybackQueueItem? = null,
)

internal fun playbackUpNext(
    request: PlaybackRequest,
    queue: List<PlaybackQueueItem>,
): PlaybackUpNext? {
    val queued = nextQueuedItem(queue, request.identity.mediaId, request.identity.videoId)
    if (queued != null) {
        val episodeLabel = queued.season?.let { season -> "S${season}E${queued.episode ?: 0}" }
        val title = if (queued.mediaType == "movie") queued.name else {
            listOfNotNull(queued.name, queued.videoTitle).joinToString(" · ")
        }
        return PlaybackUpNext(title, queued.artwork ?: queued.poster, true, episodeLabel, queued)
    }

    return if (request.hasNextEpisode) {
        val parts = request.nextEpisodeTitle?.split(" · ", limit = 2).orEmpty()
        val episodeLabel = parts.firstOrNull()?.takeIf { it.matches(Regex("S\\d+E\\d+")) }
        PlaybackUpNext(
            nextEpisodeTitle = if (episodeLabel != null) parts.getOrNull(1) else request.nextEpisodeTitle,
            nextEpisodeArtwork = request.nextEpisodeArtwork,
            nextItemQueued = false,
            episodeLabel = episodeLabel,
        )
    } else {
        null
    }
}

internal fun List<PlaybackQueueItem>.moveQueueItem(fromIndex: Int, toIndex: Int): List<PlaybackQueueItem> {
    if (fromIndex !in indices || toIndex !in indices || fromIndex == toIndex) return this
    val mutable = toMutableList()
    val item = mutable.removeAt(fromIndex)
    mutable.add(toIndex, item)
    return mutable
}
