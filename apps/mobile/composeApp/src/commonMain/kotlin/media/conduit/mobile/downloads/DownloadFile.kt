package media.conduit.mobile.downloads

import io.ktor.http.Url
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope

/** What the viewer is told when a download can't go on by itself. */
internal object DownloadProblem {
    const val LinkExpired = "This link has expired. Choose a source again to continue."
    const val NotAFile = "This source can't be saved as a file. Choose another source."
    const val StorageFull = "Storage is full. Free up space, then try again."
    const val StoppedResponding = "The source stopped responding. Try again, or choose another source."

    fun notEnoughStorage(missingBytes: Long) = "Not enough storage. Free up ${formatBytes(missingBytes)}, then try again."

    /** Why the server refused the file, or null when it may still send it later. */
    fun refusal(status: Int): String? = when (status) {
        401, 403, 404, 410 -> LinkExpired
        408, 425, 429, in 500..599 -> null
        else -> "The source refused this download (error $status). Choose another source."
    }
}

/** Kept free for the rest of the device. */
internal const val ReservedBytes = 200L * 1024 * 1024

/** How often a transfer that keeps dropping without getting further is tried again. */
internal const val MaxTransferAttempts = 5

internal const val PlaylistMark = "#EXTM3U"

/** A web page or playlist sent in place of a video. [head] is how the file starts. */
internal fun isNotVideo(contentType: String, head: String = ""): Boolean {
    val type = contentType.substringBefore(';').trim().lowercase()
    return type == "text/html" || type == "application/json" || "mpegurl" in type || type == "application/dash+xml" ||
        head.startsWith(PlaylistMark) || head.startsWith("<")
}

/**
 * Saves the subtitles and poster next to a complete video, then marks it done. The video plays without them, so
 * one that can't be fetched is only left out.
 */
internal suspend fun Downloads.finish(
    id: String,
    bytes: Long,
    fetch: suspend (url: String, headers: Map<String, String>) -> ByteArray?,
    save: (name: String, data: ByteArray) -> Unit,
) {
    awaitSubtitles(id)
    val download = find(id) ?: return
    suspend fun fetchBeside(url: String, name: (ByteArray) -> String): String? {
        val data = fetch(url, if (sameOrigin(url, download.url)) download.headers else emptyMap()) ?: return null
        return name(data).takeIf { runCatching { save(it, data) }.isSuccess }
    }
    val (subtitles, poster) = coroutineScope {
        val poster = async { download.poster?.let { url -> fetchBeside(url) { Downloads.PosterFile } } != null }
        download.subtitles.mapIndexed { index, subtitle ->
            async {
                fetchBeside(subtitle.url) { "subtitle-$index.${subtitleExtension(subtitle.url, it)}" }?.let { subtitle.copy(url = it) }
            }
        }.awaitAll().filterNotNull() to poster.await()
    }
    saved(id, bytes)
    update(id) {
        it.copy(state = DownloadState.Done, totalBytes = bytes, savedSubtitles = subtitles, posterSaved = poster, error = null)
    }
}

/** A stream's headers may hold credentials, which only its own server should get. */
private fun sameOrigin(first: String, second: String) = runCatching {
    val (a, b) = Url(first) to Url(second)
    a.protocol == b.protocol && a.host.equals(b.host, ignoreCase = true) && a.port == b.port
}.getOrDefault(false)

/** Players pick the subtitle format by extension, which not every link has. */
internal fun subtitleExtension(url: String, data: ByteArray): String {
    val extension = url.substringBefore('?').substringBefore('#').substringAfterLast('/').substringAfterLast('.', "").lowercase()
    if (extension in setOf("srt", "vtt", "ass", "ssa", "ttml", "xml")) return extension
    val start = data.decodeToString(0, minOf(data.size, 64)).trimStart('\uFEFF', ' ', '\r', '\n')
    return when {
        start.startsWith("WEBVTT") -> "vtt"
        start.startsWith("[Script Info]") -> "ass"
        else -> "srt"
    }
}
