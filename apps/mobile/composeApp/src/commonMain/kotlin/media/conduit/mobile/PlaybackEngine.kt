package media.conduit.mobile

import kotlin.concurrent.Volatile
import kotlin.math.abs

/** User-selectable Android engine mode. Automatic keeps Media3 as the primary path. */
enum class AndroidPlaybackEngine(
    val label: String,
    val description: String,
) {
    Automatic("Automatic", "Use Media3 first and fall back to libmpv when playback fails"),
    Media3("Media3", "Use the Android Media3 player only"),
    Libmpv("libmpv", "Use the experimental libmpv player on Android"),
}

/** The engine currently producing the playback state on iOS. */
enum class NativePlaybackEngine {
    Media3,
    Libmpv,
    MPVKit,
}

internal data class PlaybackEngineSession(
    val preference: AndroidPlaybackEngine,
    val activeEngine: NativePlaybackEngine,
    val fallbackAttempted: Boolean = false,
    val fallbackReason: String? = null,
)

internal const val AndroidPlaybackStartupTimeoutMs = 10_000L

/** How long any load may show the opening cover before the error panel appears. */
internal const val PlaybackLoadTimeoutMs = 30_000L

/** The same for torrents, which have to find people sharing the video first. */
internal const val TorrentLoadTimeoutMs = 90_000L

private const val AutomaticSourceTimeoutMs = 8_000L
private const val AutomaticTorrentTimeoutMs = 30_000L

/**
 * How long an automatic source may take to start on [engine] before the next one is tried.
 * Restarted when the engine changes, so libmpv gets a full turn after Media3 stalls.
 */
internal fun automaticSourceTimeoutMs(
    preference: AndroidPlaybackEngine,
    engine: NativePlaybackEngine,
    torrent: Boolean = false,
): Long =
    if (torrent) {
        AutomaticTorrentTimeoutMs
    } else if (canFallbackToLibmpv(preference, engine, fallbackAttempted = false)) {
        AndroidPlaybackStartupTimeoutMs + AutomaticSourceTimeoutMs
    } else {
        AutomaticSourceTimeoutMs
    }

internal fun beginLibmpvFallback(
    session: PlaybackEngineSession,
    reason: String,
): PlaybackEngineSession? {
    if (!canFallbackToLibmpv(session.preference, session.activeEngine, session.fallbackAttempted)) return null
    return session.copy(
        activeEngine = NativePlaybackEngine.Libmpv,
        fallbackAttempted = true,
        fallbackReason = sanitizePlaybackError(reason),
    )
}

internal fun retryPlaybackEngine(session: PlaybackEngineSession): PlaybackEngineSession =
    if (session.preference == AndroidPlaybackEngine.Automatic &&
        session.activeEngine == NativePlaybackEngine.Libmpv &&
        session.fallbackAttempted
    ) {
        session.copy(
            activeEngine = NativePlaybackEngine.Media3,
            fallbackAttempted = false,
            fallbackReason = null,
        )
    } else {
        session
    }

internal fun combinedPlaybackError(fallbackReason: String?, libmpvError: String): String =
    if (fallbackReason == null) sanitizePlaybackError(libmpvError)
    else "Media3 failed: ${sanitizePlaybackError(fallbackReason)}\nlibmpv failed: ${sanitizePlaybackError(libmpvError)}"

internal fun shouldFallbackAfterStartup(
    elapsedMs: Long,
    firstFrameRendered: Boolean,
    fallbackAttempted: Boolean,
): Boolean = elapsedMs >= AndroidPlaybackStartupTimeoutMs &&
    !firstFrameRendered &&
    !fallbackAttempted

internal fun canFallbackToLibmpv(
    preference: AndroidPlaybackEngine,
    activeEngine: NativePlaybackEngine,
    fallbackAttempted: Boolean,
): Boolean = preference == AndroidPlaybackEngine.Automatic &&
    activeEngine == NativePlaybackEngine.Media3 &&
    !fallbackAttempted

internal fun fallbackPositionMs(currentPositionMs: Long, requestedPositionMs: Long): Long =
    maxOf(currentPositionMs, requestedPositionMs).coerceAtLeast(0L)

/** How far mpv may land from a requested position, and how close to the duration a real end is. */
private const val MpvPositionToleranceMs = 30_000L

/** How many playing states may miss a requested position before the stream clearly ignored the seek. */
private const val MpvSeekChecks = 40

/**
 * mpv reports a lost source as a normal end of the video, after jumping to the end or to its last
 * buffered part. This remembers where the viewer really was and turns that end into an error.
 */
internal class MpvSourceMonitor {
    @Volatile private var positionMs = 0L
    @Volatile private var seekChecksLeft = 0

    fun reset(startPositionMs: Long) {
        positionMs = startPositionMs
        seekChecksLeft = 0
    }

    fun seekTo(targetMs: Long) {
        positionMs = targetMs.coerceAtLeast(0L)
        seekChecksLeft = MpvSeekChecks
    }

    fun seekBy(offsetMs: Long) = seekTo(positionMs + offsetMs)

    fun check(next: PlaybackState): PlaybackState {
        if (next.loading || next.error != null || next.durationMs <= 0) return next
        val near = abs(next.positionMs - positionMs) < MpvPositionToleranceMs
        val playing = next.playing && !next.buffering && !next.ended
        if (!next.ended && (near || (playing && seekChecksLeft == 0))) {
            positionMs = next.positionMs
            seekChecksLeft = 0
        } else if (playing) {
            seekChecksLeft -= 1
        }
        return when {
            !next.ended -> next.copy(positionMs = positionMs)
            next.durationMs - positionMs < MpvPositionToleranceMs -> next
            else -> next.copy(
                positionMs = positionMs,
                playing = false,
                ended = false,
                error = "This source stopped before the video ended.",
            )
        }
    }
}

private val playbackUrlPattern = Regex("""(?i)\b(?:https?|rtmp|rtsp|file)://[^\s\"'<>]+""")
private val sensitiveParameterPattern = Regex(
    """(?i)([?&](?:access_token|auth|authorization|expires|hdnea|hdnts|key|sig|signature|token)=)[^&\s]+""",
)

internal fun sanitizePlaybackError(message: String): String = message
    .replace(playbackUrlPattern, "[redacted URL]")
    .replace(sensitiveParameterPattern, "$1[redacted]")
    .trim()
    .take(240)
