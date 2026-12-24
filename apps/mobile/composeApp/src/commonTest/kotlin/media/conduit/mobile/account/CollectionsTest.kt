package media.conduit.mobile.account

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.http.headersOf
import kotlinx.coroutines.flow.last
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonObject
import media.conduit.mobile.ProtocolJson
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

class CollectionsTest {
    private fun json(text: String) = ProtocolJson.parseToJsonElement(text).jsonObject

    private val addon = InstalledAddonSummary(
        id = "a1", manifestId = "fixture", manifestUrl = "https://addon.example/manifest.json", position = 0, enabled = true,
        manifest = json("""{"name":"Fixture","catalogs":[{"id":"top","type":"movie","name":"Popular","extra":[{"name":"genre","options":["Crime"]}]}]}"""),
    )
    private val collection = MediaCollection(
        "mine", "Heists",
        listOf(
            json("""{"kind":"catalog","addon":"fixture","type":"movie","id":"top","genre":"Crime"}"""),
            json("""{"kind":"title","type":"movie","id":"tt9","name":"Picked"}"""),
            json("""{"kind":"catalog","addon":"gone","type":"movie","id":"top"}"""),
            json("""{"kind":"franchise","id":"10"}"""),
        ),
    )
    private val addons = listOf(addon).withCollections(listOf(collection))
    private val requested = mutableListOf<String>()
    private var status = HttpStatusCode.OK
    private val api = ConduitApi(HttpClient(MockEngine { request ->
        requested += request.url.encodedPath
        // The second page has only a title that the collection already showed.
        val items = when (request.url.encodedPath.substringAfter("skip=", "0").removeSuffix(".json")) {
            "0" -> listOf("tt1")
            "1" -> listOf("tt9")
            "2" -> listOf("tt2")
            else -> listOf("tt1", "tt9", "tt2")
        }
        respond(
            """{"metas":[${items.joinToString { """{"id":"$it","type":"movie","name":"$it"}""" }}]}""",
            status, headersOf(HttpHeaders.ContentType, "application/json"),
        )
    }))

    @Test
    fun collectionsAreTheFirstRowsOnHome() = runTest {
        val rows = api.loadHomeCatalogs(addons).last().catalogs
        assertEquals(listOf("conduit.collections:collection:mine", "fixture:movie:top"), rows.map { it.key })
        assertEquals("Heists", rows.first().title)
        assertEquals(listOf("tt1", "tt9"), rows.first().items.map { it.id })
        assertEquals("Picked", rows.first().items.last().name)
    }

    @Test
    fun discoverPagesThroughCatalogsAndShowsTitlesOnce() = runTest {
        val catalog = discoverCatalogs(addons).single { it.type == CollectionType }
        val pages = CatalogPages(api, addons, catalog, genre = null)
        assertEquals(listOf("tt1", "tt9"), pages.load().map { it.id })
        assertEquals(listOf("tt2"), pages.load().map { it.id })
        assertEquals("/catalog/movie/top/genre=Crime&skip=2.json", requested.last())
        assertEquals(true, pages.hasMore)
        assertEquals(emptyList(), pages.load())
        assertEquals(false, pages.hasMore)
    }

    @Test
    fun aCollectionFailsOnlyWhenNothingLoaded() = runTest {
        status = HttpStatusCode.InternalServerError
        assertEquals(listOf("tt9"), api.loadCollection(addons, collection.sources).items.map { it.id })
        assertFailsWith<ServerRequestException> { api.loadCollection(addons, collection.sources.take(1)) }
    }

    @Test
    fun theServerLoadsTmdbLists() = runTest {
        val hanks = TmdbList("31", "Tom Hanks").asCollectionSource("person")
        api.session = StoredSession("https://server.example", "token")
        val page = api.loadCollection(addons, listOf(hanks))
        assertEquals("/v1/metadata/lists/person/31", requested.single())
        assertEquals(listOf("tt1"), page.items.map { it.id })
        assertEquals(listOf<List<String>?>(listOf("movie:tt1")), page.next)
        assertEquals("Tom Hanks" to "Person", collectionSourceLabel(hanks, addons))
        assertEquals("1 TMDB list", collectionSummary(MediaCollection("a", "A", listOf(hanks))))
    }

    @Test
    fun sourcesAreNamed() {
        assertEquals("Popular · Movies · Crime" to "Fixture", collectionSourceLabel(collection.sources[0], addons))
        assertEquals("Movies" to "gone is not installed", collectionSourceLabel(collection.sources[2].let { json(it.toString().replace("\"top\"", "\"movie\"")) }, addons))
        assertEquals("3 catalogs · 1 title", collectionSummary(collection))
    }
}
