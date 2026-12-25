package media.conduit.mobile

import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import media.conduit.mobile.account.StreamItem
import media.conduit.mobile.account.StreamSource
import media.conduit.mobile.account.VideoItem

class PlaybackSessionTest {
    @Test
    fun theThirdAutoplayedEpisodeInARowAsksUntilTheViewerInteracts() = runTest {
        val controller = PlaybackSessionController(this)
        controller.autoplayNext()
        assertFalse(shouldAskStillWatching(true, controller.autoplayStreak))
        controller.autoplayNext()
        assertTrue(shouldAskStillWatching(true, controller.autoplayStreak))
        assertFalse(shouldAskStillWatching(false, controller.autoplayStreak))
        controller.noteViewerInput()
        assertFalse(shouldAskStillWatching(true, controller.autoplayStreak))
    }

    @Test
    fun liveQueueAddsNextToAnActiveMovieWithoutRestartingIt() = runTest {
        val identity = PlaybackIdentity("profile", "movie", "movie", "movie")
        val request = PlaybackRequest(
            identity = identity,
            url = "https://example.test/movie.mp4",
            title = "Movie",
            mediaName = "Movie",
        )
        val queued = media.conduit.mobile.account.PlaybackQueueItem(
            "series", "show", "s1e1", "Show", videoTitle = "Episode 1", season = 1, episode = 1,
        )
        var selected: media.conduit.mobile.account.PlaybackQueueItem? = null
        val controller = PlaybackSessionController(this)
        controller.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                playNext = {},
                openEpisodes = {},
                playQueueItem = { selected = it },
                minimized = {},
                closed = {},
            ),
        )
        val sessionId = controller.state.sessionId

        val upNext = playbackUpNext(request, listOf(queued))
        assertNotNull(upNext)
        controller.updateQueuedNext(identity, upNext.queuedItem)
        controller.playNext()

        assertTrue(upNext.nextItemQueued)
        assertEquals("S1E1", upNext.episodeLabel)
        assertEquals("Show · Episode 1", upNext.nextEpisodeTitle)
        assertEquals(queued, selected)
        assertEquals(sessionId, controller.state.sessionId)
    }

    @Test
    fun queuedNextBeginsTheSameInPlayerTransitionAsSeriesNext() = runTest {
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "s1e1"),
            url = "https://example.test/current.mp4",
            title = "Episode 1",
            mediaName = "Show",
        )
        val queued = media.conduit.mobile.account.PlaybackQueueItem(
            mediaType = "series",
            mediaId = "other-show",
            videoId = "s2e3",
            name = "Other Show",
            poster = "https://example.test/other-poster.jpg",
            artwork = "https://example.test/other-episode.jpg",
            videoTitle = "The Return",
            season = 2,
            episode = 3,
        )
        var selected: media.conduit.mobile.account.PlaybackQueueItem? = null
        val controller = PlaybackSessionController(this)
        controller.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                playNext = {},
                openEpisodes = {},
                playQueueItem = { selected = it },
                minimized = {},
                closed = {},
            ),
        )

        controller.playQueueItem(queued)

        assertEquals(queued, selected)
        assertEquals("The Return - (2x3)", controller.state.transition?.title)
        assertEquals("Other Show", controller.state.transition?.mediaName)
        // The queued episode's thumbnail must not back the loading cover.
        assertEquals("https://example.test/other-poster.jpg", controller.state.transition?.artwork)
        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)
    }

    @Test
    fun upNextSeparatesEpisodeMetadataFromTheTitle() {
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "s1e2"),
            url = "https://example.test/episode.mp4",
            title = "Episode 2",
            mediaName = "Show",
            hasNextEpisode = true,
            nextEpisodeTitle = "S1E3 · The Extraordinary Machines We Built Together",
        )

        val upNext = assertNotNull(playbackUpNext(request, emptyList()))

        assertEquals("S1E3", upNext.episodeLabel)
        assertEquals("The Extraordinary Machines We Built Together", upNext.nextEpisodeTitle)
    }

    @Test
    fun nextTransitionImmediatelyReplacesTheVisibleOpeningMetadata() = runTest {
        val controller = PlaybackSessionController(this)
        controller.start(
            PlaybackRequest(
                identity = PlaybackIdentity("profile", "series", "show", "s1e1"),
                url = "https://example.test/one.mp4",
                title = "Episode 1",
                mediaName = "Show",
            ),
            PlaybackSessionCallbacks(
                persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {},
            ),
        )

        controller.beginTransition("Episode 2", "Show", "https://example.test/two.jpg")

        assertEquals("Episode 2", controller.state.transition?.title)
        assertEquals("https://example.test/two.jpg", controller.state.transition?.artwork)
        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)
        assertEquals(PlaybackCommand.Pause, controller.state.command?.command)
    }

    @Test
    fun nextTransitionIgnoresRepeatedNextPresses() = runTest {
        lateinit var controller: PlaybackSessionController
        var advanceRequests = 0
        controller = PlaybackSessionController(this)
        controller.start(
            PlaybackRequest(
                identity = PlaybackIdentity("profile", "series", "show", "s1e1"),
                url = "https://example.test/one.mp4",
                title = "Episode 1",
                mediaName = "Show",
            ),
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                playNext = {
                    advanceRequests += 1
                    controller.beginTransition("Episode 2", "Show", null)
                },
                openEpisodes = {},
                minimized = {},
                closed = {},
            ),
        )

        controller.playNext()
        controller.playNext()

        assertEquals(1, advanceRequests)
        assertEquals("Episode 2", controller.state.transition?.title)
    }

    @Test
    fun restartingTheSameStreamClearsThePendingTransition() = runTest {
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "s1e1"),
            url = "https://example.test/one.mp4",
            title = "Episode 1",
            mediaName = "Show",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {},
        )
        val controller = PlaybackSessionController(this)
        controller.start(request, callbacks)
        controller.beginTransition("Episode 2", "Show", "https://example.test/background.jpg")

        controller.start(request, callbacks)

        assertEquals(null, controller.state.transition)
    }

    @Test
    fun givingUpOnTheNextEpisodeReturnsToTheOutgoingOneAsItWasLeft() = runTest {
        val controller = PlaybackSessionController(this)
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "s1e1"),
            url = "https://example.test/one.mp4",
            title = "Episode 1",
            mediaName = "Show",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {},
        )
        val playing = PlaybackState(
            loading = false, playing = true, positionMs = 60_000, durationMs = 600_000, videoWidth = 1920, videoHeight = 1080,
        )
        val next = request.identity.copy(videoId = "s1e2")
        fun giveUpOnNext() {
            // Next covers the player first and names the episode when its sources are requested.
            controller.beginTransition("Episode 2", "Show", null)
            controller.updatePlayback(controller.state.playback.copy(playing = false))
            controller.beginTransition("Episode 2", "Show", null, identity = next)
            controller.attachTransition(next, callbacks, owner = "replacement")
            assertEquals(request, controller.returnToOutgoing())
            assertNull(controller.state.transition)
            assertFalse(controller.hasLiveOwner, "The replacement's screen must not drive the outgoing video")
        }
        controller.start(request, callbacks)
        val sessionId = controller.state.sessionId

        controller.updatePlayback(playing)
        giveUpOnNext()
        assertEquals(PlaybackCommand.Play, controller.state.command?.command)
        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)

        controller.updatePlayback(playing.copy(playing = false))
        giveUpOnNext()
        assertEquals(PlaybackCommand.Pause, controller.state.command?.command)

        controller.updatePlayback(playing)
        controller.minimize()
        giveUpOnNext()
        assertEquals(PlaybackCommand.Play, controller.state.command?.command)
        assertEquals(PlaybackPresentation.Mini, controller.state.presentation)
        assertEquals(sessionId, controller.state.sessionId, "The outgoing video must not load again")
    }

    @Test
    fun givingUpWithNoVideoToReturnToClosesThePlayer() = runTest {
        val controller = PlaybackSessionController(this)
        assertNull(controller.returnToOutgoing())
        controller.start(
            PlaybackRequest(
                identity = PlaybackIdentity("profile", "series", "show", "s1e1"),
                url = "https://example.test/one.mp4",
                title = "Episode 1",
                mediaName = "Show",
            ),
            PlaybackSessionCallbacks(persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {}),
        )
        controller.beginTransition("Episode 2", "Show", null)

        assertNull(controller.returnToOutgoing())
        assertNull(controller.state.request)
        assertEquals(PlaybackPresentation.Closed, controller.state.presentation)
    }

    @Test
    fun errorTitleSaysWhetherTheVideoHadStarted() {
        val neverStarted = PlaybackSessionState().withPlayback(PlaybackState(loading = false, error = "Source died"))
        assertEquals("Couldn't start this video", neverStarted.errorTitle)

        val died = PlaybackSessionState()
            .withPlayback(PlaybackState(loading = false, playing = true, durationMs = 600_000, videoWidth = 1920, videoHeight = 1080))
            .withPlayback(PlaybackState(loading = false, error = "Source died"))
        assertEquals("Playback stopped", died.errorTitle)
        // The next episode failing to load is not the old one stopping.
        assertEquals("Couldn't start this video", died.copy(transition = PlaybackTransition("Episode 2", "Show", null)).errorTitle)
    }

    @Test
    fun transitionSourcePickerKeepsTheHorizontalPlayerVisible() = runTest {
        val controller = PlaybackSessionController(this)
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "s1e1"),
            url = "https://example.test/one.mp4",
            title = "Episode 1",
            mediaName = "Show",
        )
        val picker = PlaybackStreamPickerState(
            episode = VideoItem(
                id = "s1e2",
                title = "Episode 2",
                season = 1,
                episode = 2,
            ),
            resumeFrom = "Start from beginning",
        )

        controller.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                playNext = {},
                openEpisodes = {},
                minimized = {},
                closed = {},
            ),
        )
        controller.beginTransition("Episode 2", "Show", null)
        controller.showStreamPicker(picker)

        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)
        assertEquals(picker, controller.state.streamPicker)
        assertEquals("Episode 2", controller.state.transition?.title)
    }

    @Test
    fun prefetchIsSuppressedWhileATransitionIsUnderway() = runTest {
        var prefetchRequests = 0
        val controller = PlaybackSessionController(this)
        controller.start(
            PlaybackRequest(
                identity = PlaybackIdentity("profile", "series", "show", "s1e1"),
                url = "https://example.test/one.mp4",
                title = "Episode 1",
                mediaName = "Show",
            ),
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                playNext = {},
                prefetchUpNext = { prefetchRequests += 1 },
                openEpisodes = {},
                minimized = {},
                closed = {},
            ),
        )

        controller.prefetchUpNext()
        controller.beginTransition("Episode 2", "Show", null)
        controller.prefetchUpNext()

        assertEquals(1, prefetchRequests)
    }

    @Test
    fun subtitlesCanArriveWithoutRestartingThePlaybackSession() = runTest {
        val identity = PlaybackIdentity("profile", "series", "show", "s1e1")
        val request = PlaybackRequest(
            identity = identity,
            url = "https://example.test/episode.mp4",
            title = "Episode 1",
            mediaName = "Show",
        )
        val controller = PlaybackSessionController(this)
        controller.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                playNext = {},
                openEpisodes = {},
                minimized = {},
                closed = {},
            ),
        )
        val sessionId = controller.state.sessionId
        val subtitle = media.conduit.mobile.account.SubtitleItem(
            id = "english",
            url = "https://example.test/english.vtt",
            lang = "en",
        )

        controller.updateSubtitles(identity, listOf(subtitle))

        assertEquals(sessionId, controller.state.sessionId)
        assertEquals(listOf(subtitle), controller.state.request?.subtitles)
        assertTrue(controller.state.request!!.subtitlesResolved)
        controller.updateSubtitles(identity, emptyList(), false)
        assertFalse(controller.state.request!!.subtitlesResolved)
        controller.updateSubtitles(identity, emptyList(), true)
        assertTrue(controller.state.request!!.subtitlesResolved)
        assertEquals(sessionId, controller.state.sessionId)
        controller.updateSubtitles(identity.copy(videoId = "stale"), listOf(subtitle), false)
        assertTrue(controller.state.request!!.subtitlesResolved)
        assertEquals(emptyList(), controller.state.request?.subtitles)
    }

    @Test
    fun savedStreamStartupNeedsPlaybackOrFirstFrame() {
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "s1e1"),
            url = "https://example.com/episode.mp4",
            title = "Episode 1",
            mediaName = "Show",
            startPositionMs = 30_000,
            autoRecoveryAttempt = true,
        )

        assertTrue(savedStreamStartupStalled(request, PlaybackState(positionMs = 30_000)))
        assertTrue(
            savedStreamStartupStalled(
                request,
                PlaybackState(positionMs = 30_001, playing = false, videoWidth = 0, videoHeight = 0),
            ),
        )
        assertTrue(
            savedStreamStartupStalled(
                request,
                PlaybackState(
                    loading = true,
                    positionMs = 30_001,
                    playing = false,
                    videoWidth = 1920,
                    videoHeight = 1080,
                ),
            ),
        )
        assertFalse(savedStreamStartupStalled(request, PlaybackState(positionMs = 30_001, playing = true)))
        assertFalse(
            savedStreamStartupStalled(
                request,
                PlaybackState(loading = false, positionMs = 30_000, videoWidth = 1920, videoHeight = 1080),
            ),
        )
        assertFalse(savedStreamStartupStalled(request.copy(autoRecoveryAttempt = false), PlaybackState()))
    }

    @Test
    fun playbackReadinessRequiresTheSelectedStreamUrl() {
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "s1e2"),
            url = "https://example.com/old.mp4",
            title = "Episode 2",
            mediaName = "Show",
        )

        assertTrue(
            playbackRequestMatchesStream(request, "show", "s1e2", "https://example.com/old.mp4"),
        )
        assertFalse(
            playbackRequestMatchesStream(request, "show", "s1e2", "https://example.com/new.mp4"),
        )
        assertFalse(
            playbackRequestMatchesStream(request, "show", "s1e1", "https://example.com/old.mp4"),
        )
    }

    @Test
    fun recoverableStartupErrorKeepsTheLoadingSurfaceVisible() {
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "s1e2"),
            url = "https://example.com/episode.mp4",
            title = "Episode 2",
            mediaName = "Show",
            autoRecoveryAttempt = true,
        )

        val failed = PlaybackSessionState(
            request = request,
            playback = PlaybackState(error = "KSPlayer failed to open the stream"),
        )

        assertNull(failed.presentedError)
        assertEquals(
            "KSPlayer failed to open the stream",
            failed.copy(recoveryError = "All sources failed").presentedError,
        )
    }

    @Test
    fun recoveryExhaustionDoesNotCloseTheFullscreenSession() {
        val controller = PlaybackSessionController(TestScope())
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "s1e2"),
            url = "https://example.com/episode.mp4",
            title = "Episode 2",
            mediaName = "Show",
            autoRecoveryAttempt = true,
        )
        controller.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                playNext = {},
                openEpisodes = {},
                minimized = {},
                closed = {},
            ),
        )

        controller.exhaustAutoRecovery(controller.state.sessionId, "All sources failed")

        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)
        // A source that times out reports no player error, so the message alone must open the panel.
        assertNull(controller.state.playback.error)
        assertEquals("All sources failed", controller.state.presentedError)
    }

    @Test
    fun askingTheViewerWhereToResumeDoesNotCountAsATimeout() {
        val controller = PlaybackSessionController(TestScope())
        controller.start(
            PlaybackRequest(PlaybackIdentity("profile", "movie", "first", "first"), "https://example.test/first.mp4", title = "First", mediaName = "First"),
            PlaybackSessionCallbacks(persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {}),
        )
        val attempt = controller.beginTransition("Next", "Next", null, identity = PlaybackIdentity("profile", "movie", "next", "next"))

        controller.setAwaitingViewer(attempt, true)
        controller.loadTimedOut(attempt)
        assertNull(controller.state.presentedError)

        controller.setAwaitingViewer(attempt, false)
        controller.loadTimedOut(attempt)
        assertNotNull(controller.state.presentedError)
    }

    @Test
    fun skipItemWorksAfterAQueuedLoadTimesOut() {
        val controller = PlaybackSessionController(TestScope())
        val played = mutableListOf<media.conduit.mobile.account.PlaybackQueueItem>()
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            playNext = {},
            openEpisodes = {},
            playQueueItem = { played += it },
            minimized = {},
            closed = {},
        )
        val dead = media.conduit.mobile.account.PlaybackQueueItem("movie", "dead", "dead", "Dead")
        val next = media.conduit.mobile.account.PlaybackQueueItem("movie", "next", "next", "Next")
        controller.start(
            PlaybackRequest(PlaybackIdentity("profile", "movie", "first", "first"), "https://example.test/first.mp4", title = "First", mediaName = "First"),
            callbacks,
        )
        controller.updatePlayback(PlaybackState(loading = false, playing = true, videoWidth = 1920, videoHeight = 1080))
        controller.playQueueItem(dead)
        val deadIdentity = PlaybackIdentity("profile", "movie", "dead", "dead")
        controller.beginPlaybackIntent(deadIdentity, "Dead", null)

        controller.playQueueItem(next)
        assertEquals(listOf(dead), played, "a load still in progress is not interrupted")

        // The lookup never started a source: the panel must act on the queued title, not the outgoing one.
        controller.loadTimedOut(controller.currentAttemptId)
        assertNotNull(controller.state.presentedError)
        assertEquals(deadIdentity, controller.state.targetIdentity)
        controller.updatePlayback(PlaybackState(loading = false, videoWidth = 1920, videoHeight = 1080))
        assertNotNull(controller.state.presentedError, "the outgoing player must not clear the panel")

        // Automatic sources keep trying behind the panel, and Skip item keeps working meanwhile.
        controller.start(
            PlaybackRequest(deadIdentity, "https://example.test/dead.mp4", title = "Dead", mediaName = "Dead", autoRecoveryAttempt = true),
            callbacks,
        )
        assertNotNull(controller.state.presentedError)
        controller.exhaustAutoRecovery(controller.state.sessionId, "All sources failed")
        assertEquals("All sources failed", controller.state.presentedError)
        controller.playQueueItem(next)

        assertEquals(listOf(dead, next), played)
        assertNull(controller.state.presentedError)
    }

    @Test
    fun aSlowHandPickedSourceClearsTheTimeoutPanelWhenItStarts() {
        val controller = PlaybackSessionController(TestScope())
        var reloads = 0
        controller.start(
            PlaybackRequest(PlaybackIdentity("profile", "movie", "movie", "movie"), "https://example.test/slow.mp4", title = "Movie", mediaName = "Movie"),
            PlaybackSessionCallbacks(
                persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {},
                retryLoad = { reloads += 1 },
            ),
        )
        controller.loadTimedOut(attemptId = 99)
        assertNull(controller.state.presentedError, "a timer from an earlier load is ignored")
        controller.loadTimedOut(null)
        assertNotNull(controller.state.presentedError)
        controller.retry()
        assertNull(controller.state.presentedError)
        assertEquals(1, reloads, "a source that never started needs a new load, not a video output reset")

        controller.loadTimedOut(null)
        controller.updatePlayback(PlaybackState(loading = false, playing = true, videoWidth = 1920, videoHeight = 1080))
        assertNull(controller.state.presentedError)
        controller.retry()
        assertEquals(PlaybackCommand.RetryVideoOutput, controller.state.command?.command)
    }

    @Test
    fun onlyTheTorrentBeingOpenedCountsAsLoading() {
        val request = PlaybackRequest(PlaybackIdentity("profile", "movie", "first", "first"), "http://127.0.0.1/a", title = "First", mediaName = "First")
        val http = PlaybackSessionState(request = request, sessionId = "playback-1")
        val torrent = http.copy(request = request.copy(p2pRequestId = "p2p-1"))
        val next = PlaybackTransition("Next", "Next", null)

        assertFalse(isLoadingTorrent(null, http))
        assertTrue(isLoadingTorrent("p2p-1", PlaybackSessionState()), "found before the player opens")
        assertTrue(isLoadingTorrent("p2p-1", torrent))
        assertFalse(isLoadingTorrent("p2p-1", torrent.copy(transition = next)), "the outgoing torrent")
        assertTrue(isLoadingTorrent("p2p-2", torrent.copy(transition = next)), "a torrent replacing a torrent")
        assertTrue(isLoadingTorrent("p2p-2", http.copy(transition = next)))
        assertTrue(isLoadingTorrent("p2p-1", torrent.copy(transition = next.copy(loadingSessionId = "playback-1"))))
    }

    @Test
    fun aLoadingTorrentSaysWhatItWaitsFor() {
        assertEquals("Finding peers...", torrentLoadStatus(null))
        assertEquals("Finding peers...", torrentLoadStatus(P2pStatus(phase = "resolving")))
        assertEquals("Connecting to peers...", torrentLoadStatus(P2pStatus(phase = "ready")))
        assertEquals("Loading from 1 peer", torrentLoadStatus(P2pStatus(phase = "ready", peers = 1)))
        assertEquals(
            "Loading from 12 peers · 3.4 MB/s",
            torrentLoadStatus(P2pStatus(phase = "ready", peers = 12, downloadBytesPerSecond = 3_450_000)),
        )
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aSourceThatFailsMidPlayShowsTheErrorAndKeepsThePosition() = runTest {
        val identity = PlaybackIdentity("profile", "series", "show", "s1e2")
        val request = PlaybackRequest(identity, "https://example.test/two.mp4", title = "Two", mediaName = "Show", startPositionMs = 5_000)
        val playing = PlaybackState(loading = false, playing = true, positionMs = 600_000, durationMs = 1_200_000, videoWidth = 1920, videoHeight = 1080)
        val failures = listOf(
            PlaybackState(error = "Source failed"), // Android libmpv
            PlaybackState(loading = false, playing = true, error = "Source failed"), // iOS
            playing.copy(playing = false, error = "Source failed"), // Media3
            playing.copy(positionMs = 0, error = "Source failed"),
        )
        for (picked in listOf(request.copy(autoRecoveryAttempt = true), request.copy(manualSourceSwitch = true), request)) for (failed in failures) {
            val controller = PlaybackSessionController(this)
            val saved = mutableListOf<Long>()
            var sourceChanges = 0
            controller.start(
                picked,
                PlaybackSessionCallbacks(
                    persist = { _, playback -> saved += requireNotNull(resolveProgressState(playback, existing = null)).positionMs },
                    playNext = {}, openEpisodes = {}, minimized = {}, closed = {},
                    retryLoad = { sourceChanges += 1 },
                    autoRecoveryFailed = { sourceChanges += 1 },
                    manualSourceSwitchFailed = { sourceChanges += 1 },
                ),
            )
            controller.updatePlayback(playing)
            // Retry a second time too, when the source is still down.
            repeat(2) {
                controller.updatePlayback(failed)
                controller.autoRecoveryFailed(controller.state.sessionId, "Source failed")
                controller.manualSourceSwitchFailed(controller.state.sessionId)
                assertEquals("Source failed", controller.state.presentedError)
                assertEquals(600_000, sourceSwitchStartPosition(controller.state, identity, savedPositionMs = 5_000))
                controller.persist()
                advanceUntilIdle()

                val failedSession = controller.state.sessionId
                controller.retry()
                assertNull(controller.state.presentedError)
                assertNotEquals(failedSession, controller.state.sessionId)
                assertEquals(600_000, controller.state.request?.startPositionMs)
            }
            assertEquals(listOf(600_000L), saved, "an unchanged position is saved once")
            assertEquals(0, sourceChanges)

            // Another source that never starts saves nothing over the place that was already kept.
            saved.clear()
            controller.start(
                request.copy(url = "https://example.test/other.mp4"),
                PlaybackSessionCallbacks(
                    persist = { _, playback -> saved += playback.positionMs },
                    playNext = {}, openEpisodes = {}, minimized = {}, closed = {},
                ),
            )
            advanceUntilIdle()
            controller.updatePlayback(PlaybackState(error = "Source failed"))
            controller.persist()
            advanceUntilIdle()
            assertEquals(emptyList(), saved)
        }
    }

    @Test
    fun choosingASourceStopsAutomaticFailover() {
        val controller = PlaybackSessionController(TestScope())
        var failovers = 0
        controller.start(
            PlaybackRequest(PlaybackIdentity("profile", "movie", "movie", "movie"), "https://example.test/dead.mp4", title = "Movie", mediaName = "Movie", autoRecoveryAttempt = true),
            PlaybackSessionCallbacks(
                persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {},
                autoRecoveryFailed = { failovers += 1 },
            ),
        )
        controller.showStreamPicker(PlaybackStreamPickerState(episode = VideoItem("movie")))
        controller.autoRecoveryFailed(controller.state.sessionId, "Source failed")

        assertEquals(0, failovers)
        assertNotNull(controller.state.streamPicker)
        controller.closeStreamPicker()
        assertEquals("Source failed", controller.state.presentedError)
    }

    @Test
    fun dismissingThePickerOfAnUnresolvedTransitionShowsTheErrorPanel() {
        val controller = PlaybackSessionController(TestScope())
        controller.start(
            PlaybackRequest(PlaybackIdentity("profile", "movie", "movie", "movie"), "https://example.test/movie.mp4", title = "Movie", mediaName = "Movie"),
            PlaybackSessionCallbacks(persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {}),
        )
        controller.showStreamPicker(PlaybackStreamPickerState(episode = VideoItem("movie")))
        controller.closeStreamPicker()
        assertNull(controller.state.presentedError, "closing Sources during playback is not a failure")

        controller.beginTransition("Next", "Next", null)
        controller.showStreamPicker(PlaybackStreamPickerState(episode = VideoItem("next"), error = "No streams were returned."))
        controller.closeStreamPicker()

        assertEquals("No streams were returned.", controller.state.presentedError)
    }

    @Test
    fun manualSourceSwitchFailureStaysBehindTheLoadingSurface() {
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "movie", "movie", "movie"),
            url = "https://example.test/new-source.mp4",
            title = "Movie",
            mediaName = "Movie",
            manualSourceSwitch = true,
        )
        val playback = PlaybackState(positionMs = 1, error = "Source failed")

        assertTrue(manualSourceSwitchStartupStalled(request, playback))
        assertNull(PlaybackSessionState(request = request, playback = playback).presentedError)
    }

    @Test
    fun presentationTransitionsKeepClosedSessionsClosed() {
        PlaybackPresentationCommand.entries
            .filterNot { it == PlaybackPresentationCommand.Close }
            .forEach { command ->
                assertEquals(
                    PlaybackPresentation.Closed,
                    transitionPlaybackPresentation(PlaybackPresentation.Closed, command),
                )
            }
    }

    @Test
    fun systemPipReturnsToFullScreen() {
        val pip = transitionPlaybackPresentation(
            PlaybackPresentation.FullScreen,
            PlaybackPresentationCommand.EnterSystemPip,
        )
        assertEquals(PlaybackPresentation.SystemPip, pip)
        assertEquals(
            PlaybackPresentation.FullScreen,
            transitionPlaybackPresentation(pip, PlaybackPresentationCommand.ExitSystemPip),
        )
    }

    @Test
    fun closeWinsFromEveryPresentation() {
        PlaybackPresentation.entries.forEach { presentation ->
            assertEquals(
                PlaybackPresentation.Closed,
                transitionPlaybackPresentation(presentation, PlaybackPresentationCommand.Close),
            )
        }
    }

    @Test
    fun leavingFullScreenUsesTheMiniplayerPreference() {
        val controller = PlaybackSessionController(TestScope())
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "movie", "media", "video"),
            url = "https://example.test/video.mp4",
            title = "Movie",
            mediaName = "Movie",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            playNext = {},
            openEpisodes = {},
            minimized = {},
            closed = {},
        )

        controller.start(request, callbacks)
        controller.leaveFullScreen(miniplayerOnBack = true)
        assertEquals(PlaybackPresentation.Mini, controller.state.presentation)

        controller.restore()
        controller.leaveFullScreen(miniplayerOnBack = false)
        assertEquals(PlaybackPresentation.Closed, controller.state.presentation)
    }

    @Test
    fun minimizingFromEpisodesKeepsDetailsOpenAndPlaybackRunning() {
        val controller = PlaybackSessionController(TestScope())
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "media", "episode-1"),
            url = "https://example.test/episode-1.m3u8",
            title = "Episode 1",
            mediaName = "Series",
            hasEpisodes = true,
        )
        controller.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                playNext = {},
                openEpisodes = {},
                minimized = { error("Minimizing to details must not navigate back") },
                closed = { error("Playback must stay open") },
            ),
        )
        controller.updatePlayback(PlaybackState(loading = false, playing = true, positionMs = 42_000, durationMs = 120_000))
        val before = controller.state
        controller.openEpisodes()
        controller.minimize(notifyOwner = false)

        assertEquals(before.copy(presentation = PlaybackPresentation.Mini), controller.state)
        controller.restore()
        assertEquals(before, controller.state)
    }

    @Test
    fun openingEpisodePickerKeepsThePlayerFullScreen() {
        var selectedEpisode: String? = null
        val controller = PlaybackSessionController(TestScope())
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "media", "episode-1"),
            url = "https://example.test/episode-1.m3u8",
            title = "Episode 1",
            mediaName = "Series · Episode 1",
            hasEpisodes = true,
        )
        controller.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                playNext = {},
                openEpisodes = {},
                minimized = {},
                closed = {},
                selectEpisode = { selectedEpisode = it },
            ),
        )

        controller.openEpisodes()

        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)
        assertTrue(controller.state.episodePickerOpen)

        controller.selectEpisode("episode-2")

        assertFalse(controller.state.episodePickerOpen)
        assertEquals("episode-2", selectedEpisode)
    }

    @Test
    fun streamPickerKeepsTheCurrentRequestUntilAStreamIsChosen() {
        val controller = PlaybackSessionController(TestScope())
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "media", "episode-1"),
            url = "https://example.test/episode-1.m3u8",
            title = "Episode 1",
            mediaName = "Series · Episode 1",
            hasEpisodes = true,
        )
        controller.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, _ -> },
                playNext = {},
                openEpisodes = {},
                minimized = {},
                closed = {},
                selectEpisode = {
                    controller.showStreamPicker(
                        PlaybackStreamPickerState(
                            episode = VideoItem("episode-2", title = "Episode 2"),
                        ),
                    )
                },
            ),
        )

        controller.openEpisodes()
        controller.selectEpisode("episode-2")

        assertFalse(controller.state.episodePickerOpen)
        assertEquals(request, controller.state.request)
        assertEquals("episode-2", controller.state.streamPicker?.episode?.id)
        assertNull(controller.state.transition, "Browsing episode sources must keep the current player mounted")
        assertNull(controller.state.command, "Browsing sources must not pause playback")

        controller.closeStreamPicker()
        assertEquals(request, controller.state.request)
        assertNull(controller.state.transition)

        controller.openEpisodes()
        controller.selectEpisode("episode-2")
        controller.selectStream(
            StreamSource("addon", "Addon", StreamItem(url = "https://example.test/episode-2.m3u8")),
        )
        assertEquals("episode-2", controller.state.transition?.identity?.videoId)
        assertEquals(PlaybackCommand.Pause, controller.state.command?.command)
    }

    @Test
    fun pictureInPictureAspectRatioIsClampedToPlatformRange() {
        assertEquals(16 to 9, clampPipAspectRatio(16, 9))
        assertEquals(239 to 100, clampPipAspectRatio(32, 9))
        assertEquals(100 to 239, clampPipAspectRatio(9, 32))
        assertEquals(1 to 1, clampPipAspectRatio(0, 0))
    }

    @Test
    fun miniPlayerUsesVideoAspectRatioWithA16By9Fallback() {
        assertEquals(4f / 3f, playbackAspectRatio(4, 3), 0.001f)
        assertEquals(9f / 16f, playbackAspectRatio(9, 16), 0.001f)
        assertEquals(16f / 9f, playbackAspectRatio(0, 0), 0.001f)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun progressPersistenceCoalescesPendingPositions() = runTest {
        val positions = mutableListOf<Long>()
        val controller = PlaybackSessionController(this)
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "movie", "media", "video"),
            url = "https://example.test/video.mp4",
            title = "Movie",
            mediaName = "Movie",
        )
        controller.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, playback -> positions += playback.positionMs },
                playNext = {},
                openEpisodes = {},
                minimized = {},
                closed = {},
            ),
        )

        controller.updatePlayback(PlaybackState(loading = false, playing = true, positionMs = 15_000, durationMs = 120_000))
        controller.persist()
        controller.updatePlayback(PlaybackState(loading = false, playing = true, positionMs = 45_000, durationMs = 120_000))
        controller.persist()
        advanceUntilIdle()

        assertEquals(listOf(45_000L), positions)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun switchingStreamsKeepsBothProgressCheckpoints() = runTest {
        val videos = mutableListOf<String>()
        val controller = PlaybackSessionController(this)
        val first = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "episode-1"),
            url = "https://example.test/episode-1.m3u8",
            title = "Episode 1",
            mediaName = "Show · Episode 1",
        )
        val second = first.copy(
            identity = first.identity.copy(videoId = "episode-2"),
            url = "https://example.test/episode-2.m3u8",
            title = "Episode 2",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            persistCheckpoint = { request, _, _ -> videos += request.identity.videoId },
            playNext = {},
            openEpisodes = {},
            minimized = {},
            closed = {},
        )

        controller.start(first, callbacks)
        controller.updatePlayback(PlaybackState(loading = false, playing = true, positionMs = 15_000, durationMs = 100_000))
        controller.persist()
        controller.start(second, callbacks)
        controller.updatePlayback(PlaybackState(loading = false, playing = true, positionMs = 25_000, durationMs = 100_000))
        controller.persist()
        advanceUntilIdle()

        assertEquals(listOf("episode-1", "episode-2"), videos)
    }

    /** Closing a video paused hours ago must not make its position look newer than another device's. */
    @Test
    fun closingWithoutFurtherPlaybackSavesNothingNew() = runTest {
        val positions = mutableListOf<Long>()
        val controller = PlaybackSessionController(this)
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "movie", "movie", "movie"),
            url = "https://example.test/movie.mp4",
            title = "Movie",
            mediaName = "Movie",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, playback -> positions += playback.positionMs },
            playNext = {},
            openEpisodes = {},
            minimized = {},
            closed = {},
        )
        controller.start(request, callbacks)
        controller.updatePlayback(PlaybackState(loading = false, playing = true, positionMs = 15_000, durationMs = 100_000))
        controller.persist()
        advanceUntilIdle()
        controller.updatePlayback(PlaybackState(loading = false, playing = false, positionMs = 20_000, durationMs = 100_000))
        controller.persist()
        advanceUntilIdle()
        controller.close()
        advanceUntilIdle()

        assertEquals(listOf(15_000L, 20_000L), positions)

        // Watching it again is new, even up to the same position.
        controller.start(request, callbacks)
        controller.updatePlayback(PlaybackState(loading = false, playing = false, positionMs = 20_000, durationMs = 100_000))
        controller.persist()
        advanceUntilIdle()
        assertEquals(listOf(15_000L, 20_000L, 20_000L), positions)
    }

    /** The server drops a checkpoint whose session and sequence it has already seen. */
    @Test
    fun checkpointsAfterAnAppRestartBelongToANewSession() = runTest {
        val sessions = mutableListOf<String>()
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "movie", "movie", "movie"),
            url = "https://example.test/movie.mp4",
            title = "Movie",
            mediaName = "Movie",
        )
        repeat(2) {
            val controller = PlaybackSessionController(this)
            controller.start(request, PlaybackSessionCallbacks(
                persist = { _, _ -> },
                persistCheckpoint = { _, _, identity -> sessions += identity.sessionId },
                playNext = {},
                openEpisodes = {},
                minimized = {},
                closed = {},
            ))
            controller.updatePlayback(PlaybackState(loading = false, playing = true, positionMs = 15_000, durationMs = 100_000))
            controller.persist()
            advanceUntilIdle()
        }

        assertEquals(2, sessions.distinct().size)
    }

    @Test
    fun repeatedNextEpisodeTransitionsReplaceTheCurrentRequest() {
        val controller = PlaybackSessionController(TestScope())
        val requests = (1..3).map { episode ->
            PlaybackRequest(
                identity = PlaybackIdentity("profile", "series", "show", "episode-$episode"),
                url = "https://example.test/episode-$episode.m3u8",
                title = "Episode $episode",
                mediaName = "Show · Episode $episode",
            )
        }
        var currentIndex = 0
        lateinit var callbacks: PlaybackSessionCallbacks
        callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            playNext = {
                requests.getOrNull(currentIndex + 1)?.let { next ->
                    currentIndex += 1
                    controller.close(saveProgress = false)
                    controller.start(next, callbacks)
                }
            },
            openEpisodes = {},
            minimized = {},
            closed = {},
        )

        controller.start(requests.first(), callbacks)
        controller.playNext()
        controller.playNext()

        assertEquals("episode-3", controller.state.request?.identity?.videoId)
        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)
    }

    @Test
    fun reopeningTheSameStreamRestoresAMinimizedPlayerWithoutResettingPlayback() {
        val controller = PlaybackSessionController(TestScope())
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "media", "episode"),
            url = "https://example.test/video.m3u8",
            title = "Episode",
            mediaName = "Series · Episode",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            playNext = {},
            openEpisodes = {},
            minimized = {},
            closed = {},
        )

        controller.start(request, callbacks)
        val playback = PlaybackState(playing = true, positionMs = 42_000, durationMs = 120_000)
        controller.updatePlayback(playback)
        controller.minimize()
        controller.start(request.copy(title = "Updated episode"), callbacks)

        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)
        assertEquals(request.url, controller.state.request?.url)
        assertEquals(playback, controller.state.playback)
    }

    @Test
    fun intentionalReloadOfTheSameSourceStartsFreshPlayback() {
        val controller = PlaybackSessionController(TestScope())
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "movie", "media", "video"),
            url = "https://example.test/video.m3u8",
            title = "Movie",
            mediaName = "Movie",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            playNext = {},
            openEpisodes = {},
            minimized = {},
            closed = {},
        )

        controller.start(request, callbacks)
        controller.updatePlayback(PlaybackState(playing = true, positionMs = 42_000, durationMs = 120_000))
        val firstSessionId = controller.state.sessionId

        controller.start(request.copy(reloadKey = 1L), callbacks)

        assertNotEquals(firstSessionId, controller.state.sessionId)
        assertEquals(PlaybackState(), controller.state.playback)
    }

    @Test
    fun selectingAStreamImmediatelyShowsItsLoadingTransition() {
        val controller = PlaybackSessionController(TestScope())
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "episode-1"),
            url = "https://example.test/episode-1.m3u8",
            title = "Episode 1",
            mediaName = "Show",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            playNext = {},
            openEpisodes = {},
            minimized = {},
            closed = {},
        )
        controller.start(request, callbacks)
        controller.showStreamPicker(
            PlaybackStreamPickerState(
                episode = VideoItem("episode-2", title = "Episode 2"),
                streams = listOf(
                    StreamSource("addon", "Addon", StreamItem(url = "https://example.test/episode-2.m3u8")),
                ),
            ),
        )

        controller.selectStream(
            StreamSource("addon", "Addon", StreamItem(url = "https://example.test/episode-2.m3u8")),
        )

        assertNull(controller.state.streamPicker)
        assertEquals("Episode 2", controller.state.transition?.title)
        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)
    }

    @Test
    fun replacingAMinimizedStreamStartsFullScreenWithFreshPlaybackState() {
        val controller = PlaybackSessionController(TestScope())
        val first = PlaybackRequest(
            identity = PlaybackIdentity("profile", "movie", "media", "video"),
            url = "https://example.test/first.mp4",
            title = "Movie",
            mediaName = "Movie",
        )
        val second = first.copy(url = "https://example.test/second.mp4")
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            playNext = {},
            openEpisodes = {},
            minimized = {},
            closed = {},
        )

        controller.start(first, callbacks)
        controller.updatePlayback(PlaybackState(playing = true, positionMs = 42_000, durationMs = 120_000))
        controller.minimize()
        controller.start(second, callbacks)

        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)
        assertEquals(second.url, controller.state.request?.url)
        assertEquals(PlaybackState(), controller.state.playback)
    }

    @Test
    fun restoringMiniPlayerKeepsTheLivePlaybackState() {
        val controller = PlaybackSessionController(TestScope())
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "movie", "media", "video"),
            url = "https://example.test/video.m3u8",
            title = "Movie",
            mediaName = "Movie",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            playNext = {},
            openEpisodes = {},
            minimized = {},
            closed = {},
        )
        val playback = PlaybackState(playing = true, positionMs = 42_000, durationMs = 120_000)

        controller.start(request, callbacks)
        controller.updatePlayback(playback)
        controller.minimize()
        controller.restore()

        assertEquals(PlaybackPresentation.FullScreen, controller.state.presentation)
        assertEquals(request, controller.state.request)
        assertEquals(playback, controller.state.playback)
    }

    @Test
    fun staleNativeCallbacksCannotReplaceTheCurrentStream() {
        val controller = PlaybackSessionController(TestScope())
        val first = PlaybackRequest(
            identity = PlaybackIdentity("profile", "series", "show", "episode-1"),
            url = "https://example.test/episode-1.m3u8",
            title = "Episode 1",
            mediaName = "Show · Episode 1",
        )
        val second = first.copy(
            identity = first.identity.copy(videoId = "episode-2"),
            url = "https://example.test/episode-2.m3u8",
            title = "Episode 2",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            playNext = {},
            openEpisodes = {},
            minimized = {},
            closed = {},
        )

        controller.start(first, callbacks)
        val firstSessionId = controller.state.sessionId
        val firstStreamKey = first.streamKeyForPlayback()
        controller.start(second, callbacks)

        controller.updatePlayback(
            firstSessionId,
            firstStreamKey,
            PlaybackState(playing = true, positionMs = 90_000, durationMs = 120_000),
        )

        assertEquals("episode-2", controller.state.request?.identity?.videoId)
        assertEquals(0L, controller.state.playback.positionMs)
    }

    @Test
    fun videoOutputRetryStaysOnTheCurrentPlaybackSession() {
        val controller = PlaybackSessionController(TestScope())
        val request = PlaybackRequest(
            identity = PlaybackIdentity("profile", "movie", "media", "video"),
            url = "https://example.test/video.mp4",
            title = "Movie",
            mediaName = "Movie",
        )
        val callbacks = PlaybackSessionCallbacks(
            persist = { _, _ -> },
            playNext = {},
            openEpisodes = {},
            minimized = {},
            closed = {},
        )

        controller.start(request, callbacks)
        controller.send(PlaybackCommand.RetryVideoOutput)

        assertEquals(request, controller.state.request)
        assertEquals(PlaybackCommand.RetryVideoOutput, controller.state.command?.command)
    }
}
