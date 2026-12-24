package media.conduit.mobile.downloads

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import media.conduit.mobile.PlaybackSessionCallbacks
import media.conduit.mobile.PlaybackSessionController
import media.conduit.mobile.PlaybackState
import media.conduit.mobile.account.AgeLimit
import media.conduit.mobile.account.Certification
import media.conduit.mobile.account.PlaybackSource
import media.conduit.mobile.account.RatedTitle
import media.conduit.mobile.account.StreamItem
import media.conduit.mobile.account.StreamSource
import media.conduit.mobile.account.SubtitleItem
import media.conduit.mobile.account.playbackSourceForStream
import media.conduit.mobile.foundation.MemorySecureStore
import media.conduit.mobile.isLoadingTorrent

@OptIn(ExperimentalCoroutinesApi::class)
class DownloadsTest {
    private class FakePlatform : DownloadPlatform {
        val bytes = mutableMapOf<String, Long>()
        var starts = 0
        override fun savedBytes(id: String) = bytes[id] ?: 0
        override fun fileUrl(id: String, name: String) = "file:///$id/$name"
        override fun deleteFiles(id: String) { bytes -= id }
        override fun deleteFilesExcept(ids: Set<String>) { bytes.keys.retainAll(ids) }
        override fun freeBytes() = 1L
        override fun transferQueued() { starts += 1 }
    }

    private val store = MemorySecureStore()
    private val platform = FakePlatform()

    private fun TestScope.downloads() = Downloads(store, platform, backgroundScope)

    private fun download(id: String, account: String = "a", profile: String = "p", video: String = id, episode: Int? = null) = Download(
        id = id, account = account, profileId = profile, mediaType = if (episode == null) "movie" else "series",
        mediaId = if (episode == null) video else "show", videoId = video, name = "Name", source = PlaybackSource("addon", "key", "url"),
        url = "https://example.test/$id", videoTitle = episode?.let { "Episode $it" }, season = episode?.let { 1 }, episode = episode,
    )

    @Test
    fun queuedDownloadsSurviveARestart() = runTest {
        downloads().add(download("one"))
        testScheduler.runCurrent()
        val restarted = downloads()
        assertEquals("one", restarted.next()?.id)
        assertEquals(2, platform.starts, "a restart continues what was queued")
    }

    @Test
    fun anAgeLimitHoldsForDownloadsWithoutAConnection() = runTest {
        val downloads = downloads()
        fun movie(id: String, rating: String?) = download(id).copy(rating = rating)
        listOf(movie("tt1", "PG"), movie("tt2", "PG-13"), movie("tt3", null)).forEach(downloads::add)
        fun limit(maxAge: Int, lookUp: suspend (List<RatedTitle>) -> List<Certification>) = AgeLimit(
            maxAge, downloaded = downloads.ratings("a", "p"), onRated = { downloads.rated("a", "p", it) }, lookUp = lookUp,
        )
        suspend fun visible(limit: AgeLimit): List<String> {
            limit.check(downloads.items.value.map(Download::rated))
            return downloads.items.value.filter { limit.allows(it.rated()) }.map(Download::id)
        }
        val offline: suspend (List<RatedTitle>) -> List<Certification> = { error("offline") }
        assertEquals(listOf("tt1", "tt2"), visible(limit(14, offline)), "an unknown rating is never allowed")
        assertEquals(listOf("tt1"), visible(limit(10, offline)), "a lower limit counts right away")
        // What is playing stops without waiting for the server, but only when its rating is known to be too high.
        assertEquals(listOf("tt2"), downloads.items.value.filter { limit(10, offline).refuses(it.rated()) }.map(Download::id))

        // The server's answer wins, and is kept for the next time without a connection.
        val answers = mapOf("tt1" to "R", "tt2" to "PG", "tt3" to "G")
        val online = visible(limit(10) { titles -> titles.map { Certification(it.type, it.id, answers[it.id]) } })
        assertEquals(listOf("tt2", "tt3"), online)
        assertEquals(listOf("tt2", "tt3"), visible(limit(10, offline)))
        assertEquals(emptyList(), downloads.ratings("a", "other"), "ratings stay with their profile")
    }

    @Test
    fun aDownloadIsShownOnItsOwnSource() {
        fun source(url: String, addon: String = "addon") = StreamSource(addon, "Add-on", StreamItem(name = "Same name", url = url))
        val streams = listOf(source("https://example.test/two.mkv?token=new", "other"), source("https://example.test/two.mkv?token=new"))
        fun saved(url: String) = download("id").copy(url = url, source = playbackSourceForStream("addon", StreamItem(url = url)))
        assertEquals(streams[1], savedSource(saved("https://example.test/two.mkv?token=new"), streams))
        assertEquals(streams[1], savedSource(saved("https://example.test/two.mkv?token=old"), streams), "links are renewed between lookups")
        assertNull(savedSource(saved("https://example.test/three.mkv"), streams))
    }

    @Test
    fun finishedDownloadsWithoutTheirVideoAreForgotten() = runTest {
        downloads().run {
            add(download("kept").copy(state = DownloadState.Done))
            add(download("gone").copy(state = DownloadState.Done))
        }
        testScheduler.runCurrent()
        platform.bytes += "kept" to 1L
        assertEquals(listOf("kept"), downloads().items.value.map(Download::id))
    }

    @Test
    fun choosingASourceAgainRenewsAFailedLinkAndKeepsItsProgress() = runTest {
        val downloads = downloads()
        downloads.add(download("one", video = "movie"))
        downloads.update("one") { it.copy(state = DownloadState.Failed, totalBytes = 500, etag = "x", error = "expired") }
        val renewed = downloads.add(download("two", video = "movie"))
        assertEquals("one", renewed.id)
        assertEquals("https://example.test/two", renewed.url)
        assertEquals(500, renewed.totalBytes)
        assertNull(renewed.etag)
        assertEquals(DownloadState.Queued, downloads.items.value.single().state)

        assertEquals("one", downloads.add(download("three", video = "movie")).id, "one that is under way stays as it is")
        assertEquals("https://example.test/two", downloads.items.value.single().url)
    }

    @Test
    fun signingOutDeletesOnlyThatAccount() = runTest {
        platform.bytes += mapOf("one" to 1L, "two" to 2L)
        val downloads = downloads()
        downloads.add(download("one", account = "a"))
        downloads.add(download("two", account = "b"))
        downloads.removeAccount("a")
        testScheduler.runCurrent()
        assertEquals(listOf("two"), downloads.items.value.map { it.id })
        assertEquals(setOf("two"), platform.bytes.keys)
    }

    @Test
    fun pausingLetsTheNextOneStart() = runTest {
        val downloads = downloads()
        downloads.add(download("one"))
        downloads.add(download("two"))
        downloads.pause("one")
        assertEquals("two", downloads.next()?.id)
        downloads.resume("one")
        assertEquals("one", downloads.next()?.id)
    }

    @Test
    fun aRenewedSourceWaitsForItsOwnSubtitles() = runTest {
        val downloads = downloads()
        downloads.add(download("one"))
        downloads.findSubtitles("one") { delay(5_000); listOf(SubtitleItem(url = "https://s/old", lang = "eng")) }
        downloads.findSubtitles("one") { delay(1_000); listOf(SubtitleItem(url = "https://s/new", lang = "eng")) }
        downloads.awaitSubtitles("one")
        assertEquals(listOf("https://s/new"), downloads.find("one")?.subtitles?.map { it.url })
        delay(10_000)
        assertEquals(listOf("https://s/new"), downloads.find("one")?.subtitles?.map { it.url })
    }

    @Test
    fun aDetailsScreenDoesNotTakeOverADownload() = runTest {
        val session = PlaybackSessionController(this)
        var next = ""
        fun callbacks(name: String) = PlaybackSessionCallbacks(
            persist = { _, _ -> }, playNext = { next = name }, openEpisodes = {}, minimized = {}, closed = {},
        )
        val request = downloads().playbackRequest(download("one"), 0, 0, null).copy(hasNextEpisode = true)
        session.start(request, callbacks("download"))
        session.attach(request.identity, callbacks("details"), Any())
        session.playNext()
        assertEquals("download", next)

        // A replacement drives the player while it resolves. Backing out hands the download back.
        next = ""
        session.updatePlayback(PlaybackState(loading = false, playing = true, positionMs = 1, durationMs = 9, videoWidth = 16, videoHeight = 9))
        val other = request.identity.copy(mediaId = "other", videoId = "other")
        session.beginTransition("Other", "Other", null, identity = other)
        session.attachTransition(other, callbacks("other"), Any())
        assertEquals(request, session.returnToOutgoing())
        session.playNext()
        assertEquals("download", next)
    }

    @Test
    fun aDownloadIsNeverTreatedAsATorrent() = runTest {
        val session = PlaybackSessionController(this)
        val request = downloads().playbackRequest(download("one"), 0, 0, null)
        var reloads = 0
        session.beginTransition("One", "One", null, identity = request.identity)
        session.start(
            request,
            PlaybackSessionCallbacks(
                persist = { _, _ -> }, playNext = {}, openEpisodes = {}, minimized = {}, closed = {}, retryLoad = { reloads += 1 },
            ),
        )
        assertFalse(isLoadingTorrent("p2p-1", session.state), "a torrent that is still closing")
        session.loadTimedOut(session.state.transition?.attemptId)
        assertEquals("This video took too long to start. Try again or choose another source.", session.state.presentedError)
        session.retry()
        assertEquals(1, reloads)
    }

    @Test
    fun nextStaysInTheSameShowAndProfile() {
        val current = download("e1", episode = 1).copy(state = DownloadState.Done)
        val items = listOf(
            current,
            download("e4", episode = 4).copy(state = DownloadState.Done),
            download("e3", episode = 3).copy(state = DownloadState.Done),
            download("e2", episode = 2),
            download("other", profile = "q", episode = 2).copy(state = DownloadState.Done),
        )
        assertNull(nextDownloadedEpisode(items, current))
        assertEquals("e4", nextDownloadedEpisode(items, items[2])?.id)
        assertNull(nextDownloadedEpisode(items, items[1]))
    }

    @Test
    fun onlyPlainFilesCanBeDownloaded() {
        assertTrue(canDownload(StreamItem(url = "https://example.test/movie.mkv?token=1")))
        for (url in listOf("https://example.test/live.m3u8", "https://example.test/a.mpd", "https://example.test/v.ism/Manifest", "magnet:?xt=urn:btih:1", null)) {
            assertFalse(canDownload(StreamItem(url = url, infoHash = "hash")), url)
        }
    }

    @Test
    fun savesAFewSubtitlesPerLanguage() {
        val addons = (1..5).map { SubtitleItem(url = "https://s/en$it", lang = "eng") } + SubtitleItem(url = "https://s/es", lang = "spa")
        val source = listOf(SubtitleItem(url = "https://s/own", lang = "fre"))
        assertEquals(listOf("https://s/own", "https://s/es", "https://s/en1", "https://s/en2"), subtitlesToSave(source, addons, listOf("es", null)).map { it.url })
    }

    @Test
    fun sizesReadNaturally() {
        assertEquals(listOf("0 KB", "820 MB", "1.5 GB", "2 GB", "1 TB"), listOf(0L, 820_000_000L, 1_500_000_000L, 2_000_000_000L, 999_900_000_000L).map(::formatBytes))
    }
}
