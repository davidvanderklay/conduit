package media.conduit.mobile.notifications

import kotlinx.coroutines.test.runTest
import media.conduit.mobile.account.LibraryItemSummary
import media.conduit.mobile.account.MetaItem
import media.conduit.mobile.account.ProfileSummary
import media.conduit.mobile.account.ProgressIndex
import media.conduit.mobile.account.ProgressSummary
import media.conduit.mobile.account.VideoItem
import media.conduit.mobile.foundation.MemorySecureStore
import media.conduit.mobile.foundation.MemorySettingsStore
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlin.time.Clock
import kotlin.time.Duration.Companion.hours
import kotlin.time.Instant

class EpisodeNotificationsTest {
    private val now = Instant.parse("2026-06-01T12:00:00Z")
    private val noProgress = ProgressIndex(emptyList())

    private fun saved(id: String, type: String = "series") = LibraryItemSummary(id, type, id, updatedAt = "2026-01-01")
    private fun episode(number: Int, released: String?) = VideoItem("e$number", title = "Part $number", season = 1, episode = number, released = released)
    private fun show(id: String, vararg episodes: VideoItem) = saved(id) to MetaItem(id, "series", id, videos = episodes.toList())
    private fun profile(id: String = "p1", lock: String? = null, limit: Int? = null) =
        ProfileSummary(id, id, isKids = false, lock = lock, ratingLimit = limit)

    private fun plan(
        vararg shows: Pair<LibraryItemSummary, MetaItem>,
        hideTitles: Boolean = false,
        progress: ProgressIndex = noProgress,
        offsetHours: Int = 0,
    ) = planEpisodeNotifications("p1", hideTitles, shows.toList(), progress, now.toEpochMilliseconds()) { offsetHours.hours.inWholeMilliseconds }

    /** The clock on a phone [offsetHours] from UTC when it announces an episode released at [released]. */
    private fun clockTime(released: String, offsetHours: Int) =
        Instant.fromEpochMilliseconds(plan(show("s", episode(1, released)), offsetHours = offsetHours).single().at).toString().take(16)

    @Test
    fun aReleaseWithOnlyADateIsNeverADayEarlyOrAtNight() {
        for (released in listOf("2026-06-10", "2026-06-10T00:00:00.000Z")) {
            assertEquals("2026-06-10T09:00", clockTime(released, -11), "Pago Pago")
            assertEquals("2026-06-10T09:00", clockTime(released, -7), "Los Angeles")
            assertEquals("2026-06-10T09:00", clockTime(released, -4), "New York")
            assertEquals("2026-06-10T10:00", clockTime(released, 2), "Berlin")
            assertEquals("2026-06-10T17:00", clockTime(released, 9), "Tokyo")
            assertEquals("2026-06-10T20:00", clockTime(released, 12), "Auckland")
        }
    }

    @Test
    fun anExactReleaseIsAnnouncedWhenItIsOutUnlessThatIsAtNight() {
        assertEquals("2026-06-10T21:00", clockTime("2026-06-11T01:00:00Z", -4))
        assertEquals("2026-06-11T09:00", clockTime("2026-06-11T01:00:00Z", 2))
        assertEquals("2026-06-11T09:00", clockTime("2026-06-11T03:30:00Z", -4))
    }

    @Test
    fun episodesOfOneShowOnOneDayShareANotification() {
        val planned = plan(
            show("b", episode(1, "2026-06-10"), episode(2, "2026-06-10T18:00:00Z"), episode(3, "2026-06-11")),
            show("a", episode(1, "2026-06-10")),
        )

        assertEquals(listOf("New episode of a", "2 new episodes of b", "New episode of b"), planned.map { it.title })
        assertEquals("S1E1 · Part 1\nS1E2 · Part 2", planned[1].text)
        assertEquals(Instant.parse("2026-06-10T18:00:00Z").toEpochMilliseconds(), planned[1].at)
        assertEquals(EpisodeNotificationTap("p1", "series", "b", "e1"), planned[1].tap)
    }

    @Test
    fun anEveningOfEpisodesWaitsForTheLastOne() {
        val planned = plan(show("s", episode(1, "2026-06-10T20:00:00Z"), episode(2, "2026-06-10T23:00:00Z")))

        assertEquals(listOf("2 new episodes of s"), planned.map { it.title })
        assertEquals(Instant.parse("2026-06-11T09:00:00Z").toEpochMilliseconds(), planned.single().at)
    }

    @Test
    fun leavesOutMoviesAndWhatIsOutOrWatched() {
        val watched = ProgressSummary("other-id", "series", "s", "s", season = 1, episode = 2, positionMs = 1, durationMs = 1, watched = true, updatedAt = "2026-05-01")
        val planned = plan(
            show("s", episode(1, "2026-05-31"), episode(2, "2026-06-10"), episode(3, "2026-06-12"), episode(4, null)),
            saved("m", "movie") to MetaItem("m", "movie", "m", released = "2026-06-10"),
            progress = ProgressIndex(listOf(watched)),
        )

        assertEquals(listOf("S1E3 · Part 3"), planned.map { it.text })
    }

    @Test
    fun aProfileWithAPinGetsNoTitles() {
        val planned = plan(
            show("Secret", episode(1, "2026-06-10")),
            show("Hidden", episode(1, "2026-06-10")),
            show("Secret2", episode(1, "2026-06-12")),
            hideTitles = true,
        )

        assertEquals(listOf("New episodes", "New episodes"), planned.map { it.title })
        assertTrue(planned.none { "Part" in it.text || "Secret" in it.text || "Secret" in it.id })
        // Two shows open the calendar.
        assertEquals(listOf(null, "Secret2"), planned.map { it.tap.mediaId })
    }

    private class FakeNotifier : EpisodeNotifier {
        var scheduled = emptyList<EpisodeNotification>()
        var cleared = 0
        override fun schedule(notifications: List<EpisodeNotification>) { scheduled = notifications }
        override fun clear() { scheduled = emptyList(); cleared++ }
    }

    private inner class Fixture {
        var time = now
        val notifier = FakeNotifier()
        val settings = MemorySettingsStore()
        val secure = MemorySecureStore()
        val requests = mutableListOf<String>()
        var dates = mapOf("s" to "2026-06-10", "t" to "2026-06-11")
        var offline = false
        var notifications = launch()

        /** A new instance only knows what was saved. */
        fun launch() = EpisodeNotifications(settings, secure, notifier, object : Clock { override fun now() = time }) { 0L }

        suspend fun update(vararg ids: String, profile: ProfileSummary = profile()) =
            notifications.update(profile, ids.map { saved(it) }, noProgress) {
                requests += it.id
                if (offline) error("offline")
                show(it.id, episode(1, dates.getValue(it.id))).second
            }

        val titles get() = notifier.scheduled.map { it.title }
    }

    @Test
    fun followsTheLibraryAndAsksForDatesTwiceADay() = runTest {
        val fixture = Fixture()
        fixture.update("s", "t")
        assertEquals(listOf("New episode of s", "New episode of t"), fixture.titles)

        fixture.update("t")
        assertEquals(listOf("New episode of t"), fixture.titles)

        fixture.notifications = fixture.launch()
        fixture.update("t")
        assertEquals(listOf("s", "t"), fixture.requests)

        fixture.time += 12.hours
        fixture.dates = mapOf("t" to "2026-06-20")
        fixture.update("t")
        assertEquals("2026-06-20T09:00:00Z", Instant.fromEpochMilliseconds(fixture.notifier.scheduled.single().at).toString())
    }

    @Test
    fun aFailedRequestKeepsTheKnownDates() = runTest {
        val fixture = Fixture()
        fixture.update("s")
        fixture.time += 13.hours
        fixture.offline = true
        fixture.update("s")
        fixture.update("s")

        assertEquals(listOf("New episode of s"), fixture.titles)
        assertEquals(listOf("s", "s"), fixture.requests)
    }

    @Test
    fun signingOutDuringAnUpdateSchedulesNothing() = runTest {
        val fixture = Fixture()
        fixture.notifications.update(profile(), listOf(saved("s")), noProgress) {
            fixture.notifications.keepOnlyFor(null)
            show("s", episode(1, "2026-06-10")).second
        }

        assertEquals(emptyList(), fixture.titles)
    }

    @Test
    fun aRefreshSchedulesTheSamePlanAgain() = runTest {
        val fixture = Fixture()
        fixture.update("s")
        fixture.notifier.scheduled = emptyList()
        fixture.update("s")
        assertEquals(emptyList(), fixture.titles)

        fixture.notifications.refresh()
        fixture.update("s")
        assertEquals(listOf("New episode of s"), fixture.titles)
    }

    @Test
    fun anotherProfileANewPinOrAgeLimitAndTurningItOffRemoveOldNotifications() = runTest {
        val fixture = Fixture()
        for (next in listOf(profile("p2"), profile(lock = "pin"), profile(limit = 10), null)) {
            fixture.update("s")
            assertEquals(listOf("New episode of s"), fixture.titles)
            fixture.notifications = fixture.launch()
            fixture.notifications.keepOnlyFor(profile())
            assertEquals(1, fixture.notifier.scheduled.size)
            fixture.notifications.keepOnlyFor(next)
            assertEquals(0, fixture.notifier.scheduled.size)
        }

        fixture.update("s", profile = profile(lock = "pin"))
        assertEquals(listOf("New episodes"), fixture.titles)
        fixture.notifications.keepOnlyFor(profile(lock = "another pin"))
        assertEquals(listOf("New episodes"), fixture.titles)
    }
}
