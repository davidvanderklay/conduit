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
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import media.conduit.mobile.account.CatalogItem
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.InstalledAddonSummary

class WatchMetadataCacheTest {
    @Test
    fun anotherCardOfTheSameShowTakesOverWhenTheLoadingCardScrollsAway() = runTest {
        val firstRequest = CompletableDeferred<Unit>()
        val api = ConduitApi(HttpClient(MockEngine {
            if (firstRequest.complete(Unit)) awaitCancellation()
            respond(
                """{"meta":{"id":"show","type":"series","name":"Show","videos":[]}}""",
                HttpStatusCode.OK,
                headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }) { install(ContentNegotiation) { json() } })
        val manifest = Json.parseToJsonElement("""{"id":"addon","types":["series"],"resources":["meta"]}""").jsonObject
        val cache = WatchMetadataCache(api, listOf(InstalledAddonSummary("a", "addon", "https://addon.example/manifest.json", manifest, 0, true)))
        val show = CatalogItem("show", "series", "Show")

        val scrolledAway = launch { cache.load(show) }
        firstRequest.await()
        val stillVisible = launch { cache.load(show) }
        testScheduler.runCurrent()
        scrolledAway.cancel()
        stillVisible.join()

        assertEquals("Show", cache.metadataFor(show)?.name)
    }
}
