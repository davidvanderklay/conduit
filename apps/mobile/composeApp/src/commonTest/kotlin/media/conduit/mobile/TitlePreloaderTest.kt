package media.conduit.mobile

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.http.headersOf
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import media.conduit.mobile.account.CatalogItem
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.InstalledAddonSummary
import media.conduit.mobile.account.MetaItem
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class TitlePreloaderTest {
    private val addons = listOf(
        InstalledAddonSummary(
            "a1", "fixture", "https://addon.example/manifest.json",
            Json.parseToJsonElement("""{"id":"fixture","name":"Fixture","resources":["meta"],"types":["movie"]}""").jsonObject, 0, true,
        ),
    )

    @Test
    fun openingATitleJoinsTheLoadThatThePressStarted() = runTest {
        var requests = 0
        val api = ConduitApi(HttpClient(MockEngine {
            requests++
            respond(
                """{"meta":{"id":"m1","type":"movie","name":"Movie","background":"https://addon.example/bg.jpg"}}""",
                HttpStatusCode.OK, headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }))
        val item = CatalogItem("m1", "movie", "Movie", background = "https://addon.example/another.jpg")
        assertNull(api.cachedMeta(addons, "movie", "m1"))

        val pictures = mutableListOf<MetaItem>()
        val titles = TitlePreloader(this, api, addons, pictures::add)
        val pressed = titles.load(item)
        val opened = titles.load(item)

        assertEquals("https://addon.example/bg.jpg", opened.await().getOrThrow().background)
        assertEquals(pressed.await(), opened.await())
        assertEquals(1, requests)
        assertEquals(1, pictures.size)
        // The page of a title that was loaded before starts complete.
        assertEquals("Movie", api.cachedMeta(addons, "movie", "m1")?.name)
    }
}
