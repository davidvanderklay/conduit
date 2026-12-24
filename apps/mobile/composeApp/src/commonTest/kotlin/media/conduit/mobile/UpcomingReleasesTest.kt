package media.conduit.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.test.runTest
import media.conduit.mobile.account.AgeLimit
import media.conduit.mobile.account.Certification
import media.conduit.mobile.account.LibraryItemSummary
import media.conduit.mobile.account.MetaItem
import media.conduit.mobile.account.VideoItem

class UpcomingReleasesTest {
    private val today = CalendarDate(2026, 8, 12)

    private fun movie(id: String, released: String?) =
        LibraryItemSummary(id, "movie", id, updatedAt = "2026-01-01") to MetaItem(id, "movie", id, released = released)

    private fun show(id: String, vararg released: String?) =
        LibraryItemSummary(id, "series", id, updatedAt = "2026-01-01") to MetaItem(
            id, "series", id,
            videos = released.mapIndexed { index, date -> VideoItem("$id:$index", season = 1, episode = index + 1, released = date) },
        )

    private fun count(vararg titles: Pair<LibraryItemSummary, MetaItem>) = upcomingTitleCount(titles.toList(), today)

    @Test
    fun countsAShowOnceHoweverManyEpisodesAreComing() {
        assertEquals(1, count(show("show", "2026-08-05", "2026-08-13", "2026-08-20", "2026-08-27")))
        assertEquals(2, count(show("show", "2026-08-13", "2026-08-20"), show("other", "2027-01-01")))
    }

    @Test
    fun countsAMovieThatIsStillToCome() {
        assertEquals(1, count(movie("movie", "2026-08-13T00:00:00.000Z")))
    }

    @Test
    fun leavesOutWhatIsAlreadyOut() {
        assertEquals(0, count(movie("movie", "2026-08-11"), show("show", "2025-01-01", "2026-08-11")))
    }

    @Test
    fun aReleaseTodayIsOut() {
        assertEquals(0, count(movie("movie", "2026-08-12"), show("show", "2026-08-12T21:00:00.000Z")))
    }

    @Test
    fun leavesOutTitlesWithoutADate() {
        assertEquals(0, count(movie("movie", null), show("show", null, "sometime"), show("empty")))
    }

    @Test
    fun leavesOutTitlesAboveTheAgeLimit() = runTest {
        val limit = AgeLimit(10) { titles -> titles.map { Certification(it.type, it.id, if (it.id == "tt1") "PG" else "R") } }
        val library = listOf(movie("tt1", "2026-08-13"), movie("tt2", "2026-08-13"))
        limit.check(library.map { it.first.rated() })

        assertEquals(1, upcomingTitleCount(library.filter { limit.allows(it.first.rated()) }, today))
    }
}
