package media.conduit.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlinx.serialization.json.Json
import media.conduit.mobile.account.CatalogItem
import media.conduit.mobile.account.HomeCatalog

class HomeHeroTest {
    private fun row(key: String, vararg items: CatalogItem) = HomeCatalog(key, key, items.toList(), "addon", "movie", key)
    private fun title(id: String, background: String? = "https://img.example/$id.jpg") = CatalogItem(id, "movie", id, background = background)

    @Test
    fun theFirstRowWithPicturesTakesTurnsByDayAndTheTitleOnScreenStays() {
        val rows = listOf(row("plain", title("x", background = null)), row("first", title("a"), title("b")), row("second", title("c")))
        assertEquals("a", heroTitle(rows, day = 10)?.id)
        assertEquals("b", heroTitle(rows, day = 11)?.id)
        assertEquals("a", heroTitle(rows, current = title("a"), day = 11)?.id)
        assertEquals("gone", heroTitle(rows, current = title("gone"), day = 11)?.id)
        assertNull(heroTitle(rows.take(1), day = 10))
    }

    @Test
    fun ratingsArriveAsTextNumbersOrNothing() {
        val json = Json { ignoreUnknownKeys = true }
        fun rating(value: String) =
            ratingLabel(json.decodeFromString<CatalogItem>("""{"id":"a","type":"movie","name":"A","imdbRating":$value}""").imdbRating)
        assertEquals("8.0", rating("\"8\""))
        assertEquals("7.3", rating("7.3"))
        listOf("\"N/A\"", "0", "\"\"", "null", "{}").forEach { assertNull(rating(it)) }
        assertNull(ratingLabel(null))
    }
}
