package media.conduit.mobile

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.http.headersOf
import io.ktor.serialization.kotlinx.json.json
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.InstalledAddonSummary

class HomeScreenCacheTest {
    private val addons = listOf(
        InstalledAddonSummary(
            id = "a", manifestId = "a", manifestUrl = "https://a.example/manifest.json",
            manifest = Json.parseToJsonElement("""{"name":"A","catalogs":[{"id":"one","type":"movie"},{"id":"two","type":"movie"}]}""").jsonObject,
            position = 0, enabled = true,
        ),
    )

    @Test
    fun homeReportsAnErrorOnlyWhenNoRowLoads() = runTest {
        var failing = setOf("one", "two")
        val api = ConduitApi(HttpClient(MockEngine { request ->
            val failed = failing.any { request.url.encodedPath.endsWith("/$it.json") }
            respond(
                """{"metas":[{"id":"tt1","type":"movie","name":"A Movie"}]}""",
                if (failed) HttpStatusCode.InternalServerError else HttpStatusCode.OK,
                headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }) { install(ContentNegotiation) { json() } })
        val cache = HomeScreenCache()

        cache.load(api, addons, emptyList())
        assertEquals("Couldn't load Home", cache.catalogError.value)

        // Trying again clears it, and the row that still fails is left out quietly.
        failing = setOf("two")
        cache.load(api, addons, emptyList())
        assertEquals(null, cache.catalogError.value)
        assertEquals(listOf("one"), cache.result.value?.catalogs?.map { it.catalogId })

        // Rows that loaded before stay, so a reload that fails is quiet too.
        failing = setOf("one", "two")
        cache.load(api, addons, emptyList())
        assertEquals(null, cache.catalogError.value)
        assertEquals(listOf("one"), cache.result.value?.catalogs?.map { it.catalogId })
    }
}
