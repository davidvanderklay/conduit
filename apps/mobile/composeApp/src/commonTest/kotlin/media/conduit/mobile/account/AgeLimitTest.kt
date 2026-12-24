package media.conduit.mobile.account

import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlin.test.*

class AgeLimitTest {
    private val ratings = mutableMapOf<String, String?>("tt1" to "PG", "tt2" to "PG-13", "tt3" to null)
    private val asked = mutableListOf<List<String>>()
    private var saved: SavedAgeLimit? = null

    private fun limit(maxAge: Int = 10, from: SavedAgeLimit? = saved) = AgeLimit(maxAge, from, { saved = it }) { titles ->
        asked += titles.map { it.id }
        titles.filter { it.id in ratings }.map { Certification(it.type, it.id, ratings[it.id]) }
    }
    private fun movies(vararg ids: String) = ids.map { RatedTitle("movie", it) }
    private fun AgeLimit.allowed(vararg ids: String) = movies(*ids).filter(::allows).map { it.id }

    @Test fun showsOnlyTitlesWithAKnownRatingWithinTheLimit() = runTest {
        val limit = limit()
        assertEquals(emptyList(), limit.allowed("tt1"))
        // Titles without an id that can be looked up stay hidden, and are not asked about.
        assertTrue(limit.check(movies("tt1", "tt2", "tt3", "kitsu:1") + RatedTitle("channel", "tt1")))
        assertEquals(listOf("tt1"), limit.allowed("tt1", "tt2", "tt3", "kitsu:1"))
        assertEquals(listOf(listOf("tt1", "tt2", "tt3")), asked)
        assertTrue(limit.check(movies("tt1")))
        assertEquals(1, asked.size)
    }

    @Test fun asksAgainForWhatTheServerLeftOut() = runTest {
        val limit = limit()
        assertFalse(limit.check(movies("tt1", "tt9")))
        // It gives up after two tries that bring nothing new.
        assertEquals(listOf(listOf("tt1", "tt9"), listOf("tt9"), listOf("tt9")), asked)
        assertEquals(listOf("tt1"), limit.allowed("tt1", "tt9"))
    }

    @Test fun keepsWhatWasAllowedForTheNextLaunch() = runTest {
        limit().check(movies("tt1", "tt2"))
        val offline = AgeLimit(10, saved) { error("offline") }
        assertFalse(offline.check(movies("tt1", "tt2")))
        assertEquals(listOf("tt1"), offline.allowed("tt1", "tt2"))
        // Another limit starts over, and a new rating counts.
        assertEquals(emptyList(), limit(maxAge = 6).allowed("tt1"))
        ratings["tt1"] = "R"
        val next = limit()
        next.check(movies("tt1"))
        assertEquals(emptyList(), next.allowed("tt1"))
    }

    @Test fun sendsOnlyAChangedLimit() {
        val kid = ProfileSummary("kid", "Kid", isKids = true, ratingLimit = KIDS_RATING_LIMIT)
        fun server(tmdb: Boolean, profile: ProfileSummary = kid) =
            BootstrapResponse(listOf(HouseholdSummary("home", "Home", "owner", listOf(profile))), tmdbEnabled = tmdb)
        val none = JsonObject(emptyMap())
        assertEquals(none, ratingLimitFields(server(true), kid, kids = true, limit = 10))
        assertEquals(JsonObject(mapOf("ratingLimit" to JsonPrimitive(14))), ratingLimitFields(server(true), kid, kids = true, limit = 14))
        // A new kids profile follows the server's default.
        assertEquals(JsonObject(mapOf("ratingLimit" to JsonNull)), ratingLimitFields(server(true), null, kids = true, limit = 10))
        assertEquals(none, ratingLimitFields(server(false), kid, kids = true, limit = 14))
        // An older server does not know about limits.
        assertEquals(none, ratingLimitFields(server(true, ProfileSummary("kid", "Kid", isKids = true)), null, kids = true, limit = 6))
    }
}
