package media.conduit.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class PlaybackEngineTest {
    @Test
    fun automaticMedia3CanFallbackOnce() {
        assertTrue(canFallbackToLibmpv(AndroidPlaybackEngine.Automatic, NativePlaybackEngine.Media3, false))
        assertFalse(canFallbackToLibmpv(AndroidPlaybackEngine.Automatic, NativePlaybackEngine.Media3, true))

        val fallback = beginLibmpvFallback(
            PlaybackEngineSession(AndroidPlaybackEngine.Automatic, NativePlaybackEngine.Media3),
            "decoder failed",
        )
        assertEquals(NativePlaybackEngine.Libmpv, fallback?.activeEngine)
        assertEquals("decoder failed", fallback?.fallbackReason)
    }

    @Test
    fun manualModesNeverFallback() {
        assertFalse(canFallbackToLibmpv(AndroidPlaybackEngine.Media3, NativePlaybackEngine.Media3, false))
        assertFalse(canFallbackToLibmpv(AndroidPlaybackEngine.Libmpv, NativePlaybackEngine.Media3, false))
        assertFalse(canFallbackToLibmpv(AndroidPlaybackEngine.Automatic, NativePlaybackEngine.Libmpv, false))
    }

    @Test
    fun fallbackPositionKeepsTheFurthestKnownPosition() {
        assertEquals(42_000L, fallbackPositionMs(42_000L, 10_000L))
        assertEquals(42_000L, fallbackPositionMs(10_000L, 42_000L))
        assertEquals(0L, fallbackPositionMs(-1L, -4L))
    }

    @Test
    fun mpvEndingEarlyIsAnErrorAtTheLastRealPosition() {
        val playing = PlaybackState(loading = false, playing = true, positionMs = 600_000, durationMs = 1_200_000, videoWidth = 1920, videoHeight = 1080)
        val atEnd = playing.copy(playing = false, positionMs = 1_200_000)
        val monitor = MpvSourceMonitor()
        monitor.reset(600_000)

        // The buffer runs out: mpv jumps to the end, first seeking and then ended.
        assertEquals(playing, monitor.check(playing))
        assertEquals(600_000, monitor.check(atEnd.copy(buffering = true)).positionMs)
        val lost = monitor.check(atEnd.copy(ended = true))
        assertEquals(600_000, lost.positionMs)
        assertFalse(lost.ended)
        assertTrue(lost.error != null)

        // A seek fails: mpv plays its last buffered part instead, then ends.
        monitor.reset(600_000)
        monitor.seekTo(300_000)
        assertEquals(300_000, monitor.check(playing.copy(positionMs = 700_000)).positionMs)
        assertEquals(300_000, monitor.check(atEnd.copy(ended = true, positionMs = 707_000)).positionMs)

        // A stream that ignores the seek keeps playing, so its own position counts again.
        monitor.seekTo(300_000)
        repeat(60) { monitor.check(playing.copy(positionMs = 700_000L + it * 500)) }
        assertEquals(730_000, monitor.check(playing.copy(positionMs = 730_000)).positionMs)

        // An end cannot vouch for its own position, even after a short jump.
        monitor.reset(1_150_000)
        assertFalse(monitor.check(atEnd.copy(ended = true, positionMs = 1_175_000)).ended)

        // Far enough to count as watched is not the end.
        monitor.reset(1_095_000)
        assertFalse(monitor.check(atEnd.copy(ended = true)).ended)

        // Reaching the end by playing or by seeking is still the end.
        monitor.reset(1_199_500)
        assertTrue(monitor.check(atEnd.copy(ended = true)).ended)
        monitor.reset(600_000)
        monitor.seekTo(1_200_000)
        assertTrue(monitor.check(atEnd.copy(ended = true)).ended)
    }

    @Test
    fun automaticRetryResetsTheFallbackAttemptForMedia3() {
        val session = PlaybackEngineSession(
            preference = AndroidPlaybackEngine.Automatic,
            activeEngine = NativePlaybackEngine.Libmpv,
            fallbackAttempted = true,
            fallbackReason = "Media3 failed",
        )

        val retry = retryPlaybackEngine(session)

        assertEquals(NativePlaybackEngine.Media3, retry.activeEngine)
        assertFalse(retry.fallbackAttempted)
        assertEquals(null, retry.fallbackReason)
    }

    @Test
    fun manualLibmpvRetryStaysOnLibmpv() {
        val session = PlaybackEngineSession(
            preference = AndroidPlaybackEngine.Libmpv,
            activeEngine = NativePlaybackEngine.Libmpv,
        )

        assertEquals(session, retryPlaybackEngine(session))
    }

    @Test
    fun combinedErrorKeepsBothEngineFailures() {
        assertEquals(
            "Media3 failed: decoder failed\nlibmpv failed: unsupported stream",
            combinedPlaybackError("decoder failed", "unsupported stream"),
        )
        assertEquals("unsupported stream", combinedPlaybackError(null, "unsupported stream"))
    }

    @Test
    fun playbackErrorsRedactUrlsAndSignedParameters() {
        assertEquals(
            "failed for [redacted URL]",
            sanitizePlaybackError("failed for https://example.test/video.m3u8?token=secret"),
        )
        assertEquals(
            "failed?token=[redacted]",
            sanitizePlaybackError("failed?token=secret"),
        )
    }

    @Test
    fun startupTimeoutOnlyFallsBackWhenTheAttemptIsStillWaitingForAFrame() {
        assertFalse(shouldFallbackAfterStartup(9_999L, false, false))
        assertTrue(shouldFallbackAfterStartup(10_000L, false, false))
        assertFalse(shouldFallbackAfterStartup(10_000L, true, false))
        assertFalse(shouldFallbackAfterStartup(10_000L, false, true))
    }

    @Test
    fun automaticSourcesLeaveTimeForTheLibmpvFallback() {
        val beforeFallback = automaticSourceTimeoutMs(AndroidPlaybackEngine.Automatic, NativePlaybackEngine.Media3)

        assertTrue(beforeFallback > AndroidPlaybackStartupTimeoutMs)
        assertTrue(beforeFallback < PlaybackLoadTimeoutMs)
        assertEquals(8_000, automaticSourceTimeoutMs(AndroidPlaybackEngine.Automatic, NativePlaybackEngine.Libmpv))
        assertEquals(8_000, automaticSourceTimeoutMs(AndroidPlaybackEngine.Automatic, NativePlaybackEngine.MPVKit))
        assertEquals(8_000, automaticSourceTimeoutMs(AndroidPlaybackEngine.Media3, NativePlaybackEngine.Media3))
        assertEquals(30_000, automaticSourceTimeoutMs(AndroidPlaybackEngine.Media3, NativePlaybackEngine.Media3, torrent = true))
    }
}
