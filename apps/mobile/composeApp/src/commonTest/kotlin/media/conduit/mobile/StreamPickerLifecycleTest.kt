package media.conduit.mobile

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.runCurrent
import media.conduit.mobile.account.CatalogItem
import media.conduit.mobile.account.VideoItem
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

@OptIn(ExperimentalCoroutinesApi::class)
class StreamPickerLifecycleTest {
    @Test
    fun closingSourcesCancelsTheRetainedLookup() = runTest {
        val controller = PlaybackSessionController(this)
        var cancelled = false
        controller.launchStreamLookup {
            try {
                awaitCancellation()
            } finally {
                cancelled = true
            }
        }.start()
        runCurrent()

        controller.closeStreamPicker()
        runCurrent()

        assertTrue(cancelled)
    }

    @Test
    fun retainedPlayerSourcesSettleAfterTheDetailsScreenCloses() = runTest {
        val detailsScope = CoroutineScope(SupervisorJob() + StandardTestDispatcher(testScheduler))
        val controller = PlaybackSessionController(this)
        val picker = PlaybackStreamPickerState(episode = VideoItem("show:1:1", title = "Episode 1"), loading = true)
        controller.start(
            PlaybackRequest(
                identity = PlaybackIdentity("profile", "series", "show", "show:1:1"),
                url = "https://example.test/episode.mkv",
                title = "Episode 1",
                mediaName = "Show",
            ),
            PlaybackSessionCallbacks(
                persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {},
                openSources = {
                    controller.showStreamPicker(picker)
                    val job = controller.launchStreamLookup {
                        val result = loadStreamsWithRetry(load = { emptyList() })
                        controller.updateStreamPicker(picker.copy(loading = false, streams = result.getOrThrow()))
                    }
                    job.start()
                },
            ),
        )
        controller.minimize()
        detailsScope.cancel()
        controller.restore()
        controller.openSources()
        advanceUntilIdle()

        assertFalse(assertNotNull(controller.state.streamPicker).loading)
    }

    @Test
    fun ownerTracksTheComposedDetailsScreen() = runTest {
        val controller = PlaybackSessionController(this)
        val identity = PlaybackIdentity("profile", "series", "show", "show:1:1")
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {},
        )
        controller.start(
            PlaybackRequest(identity = identity, url = "https://example.test/episode.mkv", title = "Episode 1", mediaName = "Show"),
            callbacks,
        )
        val closedScreen = Any()
        val reopenedScreen = Any()
        controller.attach(identity, callbacks, closedScreen)
        assertTrue(controller.hasLiveOwner)

        controller.releaseOwner(closedScreen)
        assertFalse(controller.hasLiveOwner)

        controller.attach(identity, callbacks, reopenedScreen)
        controller.releaseOwner(closedScreen)
        assertTrue(controller.hasLiveOwner, "a stale screen must not clear the reopened owner")

        controller.close()
        assertFalse(controller.hasLiveOwner)
    }

    @Test
    fun nextEpisodeOpensThroughTheAppWhenTheDetailsScreenIsClosed() = runTest {
        val controller = PlaybackSessionController(this)
        val identity = PlaybackIdentity("profile", "series", "show", "show:1:1")
        val episodes = listOf(1, 2).map { VideoItem("show:1:$it", title = "Episode $it", season = 1, episode = it) }
        var detailsNext = 0
        val opened = mutableListOf<String>()
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> }, playNext = { detailsNext += 1 }, openEpisodes = {}, minimized = {}, closed = {},
            playQueueItem = { opened += it.videoId },
        )
        controller.start(
            PlaybackRequest(
                identity = identity,
                url = "https://example.test/episode.mkv",
                title = "Episode 1",
                mediaName = "Show",
                season = 1,
                episode = 1,
                mediaItem = CatalogItem(id = "show", type = "series", name = "Show"),
                episodes = episodes,
            ),
            callbacks,
        )
        val details = Any()
        controller.attach(identity, callbacks, details)
        controller.playNext()
        assertEquals(1, detailsNext)
        assertEquals(emptyList(), opened)

        controller.minimize()
        controller.releaseOwner(details)
        controller.playNext()

        assertEquals(1, detailsNext, "a closed screen cannot resolve sources")
        assertEquals(listOf("show:1:2"), opened)
        assertEquals("Episode 2 - (1x2)", controller.state.transition?.title)
    }
}
