package media.conduit.mobile.account

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.MockRequestHandleScope
import io.ktor.client.engine.mock.respond
import io.ktor.client.plugins.HttpTimeout
import io.ktor.client.plugins.HttpTimeoutCapability
import io.ktor.client.plugins.HttpTimeoutConfig
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.client.request.HttpResponseData
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.http.HttpMethod
import io.ktor.http.headersOf
import io.ktor.serialization.kotlinx.json.json
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlin.test.assertIs
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.last
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.Json
import media.conduit.mobile.foundation.MemorySecureStore
import media.conduit.mobile.foundation.ServerEndpoint

private const val CINEMETA_HOST = "v3-cinemeta.strem.io"

class ConduitApiTest {
    @Test
    fun profileSyncTreatsMissingQueueEndpointAsAnEmptyQueue() = runTest {
        val engine = MockEngine { request ->
            val path = request.url.encodedPath
            if (path.endsWith("/queue")) {
                respond("not found", HttpStatusCode.NotFound)
            } else {
                val body = when {
                    path.endsWith("/addons") -> """{"addons":[]}"""
                    path.endsWith("/library") -> """{"items":[]}"""
                    path.endsWith("/progress") -> """{"items":[]}"""
                    else -> error("Unexpected path $path")
                }
                respond(body, HttpStatusCode.OK, headersOf(HttpHeaders.ContentType, "application/json"))
            }
        }

        val snapshot = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
            .synchronizeProfile("https://conduit.example", "token", "p1")

        assertTrue(snapshot.queue.isEmpty())
    }

    @Test
    fun profileSyncKeepsTheNewestContinueWatchingEpisodeForATitle() = runTest {
        val requestedProgressViews = mutableSetOf<String>()
        val engine = MockEngine { request ->
            request.url.parameters["view"]?.let(requestedProgressViews::add)
            val body = when {
                request.url.encodedPath.endsWith("/addons") -> """{"addons":[]}"""
                request.url.encodedPath.endsWith("/library") -> """{"items":[]}"""
                request.url.encodedPath.endsWith("/queue") -> """{"items":[]}"""
                else -> error("Unexpected path ${request.url.encodedPath} ${request.method}")
            }
            respond(body, HttpStatusCode.OK, headersOf(HttpHeaders.ContentType, "application/json"))
        }
        val canonicalTitleId = "psych"
        val pilot = ProgressSummary(
            videoId = "pilot",
            mediaType = "series",
            mediaId = "tt0491738",
            name = "Psych",
            season = 1,
            episode = 1,
            positionMs = 3_966_921,
            durationMs = 3_966_921,
            watched = true,
            continueWatching = true,
            updatedAt = "2026-08-22T07:35:12Z",
            canonicalTitleId = canonicalTitleId,
            canonicalEpisodeKey = "s1:e1",
        )
        val latest = pilot.copy(
            videoId = "s2e8",
            season = 2,
            episode = 8,
            positionMs = 140_599,
            durationMs = 2_585_541,
            watched = false,
            updatedAt = "2026-08-23T08:24:20Z",
            canonicalEpisodeKey = "s2:e8",
            revision = 111,
        )

        val snapshot = ConduitApi(
            HttpClient(engine) { install(ContentNegotiation) { json() } },
        ).synchronizeProfile(
            baseUrl = "https://conduit.example",
            token = "token",
            profileId = "p1",
            progressOverride = listOf(pilot, latest),
        )

        assertEquals(listOf("s2e8"), snapshot.continueWatching.map(ProgressSummary::videoId))
        assertTrue(requestedProgressViews.isEmpty())
    }

    @Test
    fun profileSyncPagesContinueWatchingCandidates() = runTest {
        val offsets = mutableListOf<String?>()
        val engine = MockEngine { request ->
            val body = when {
                request.url.encodedPath.endsWith("/addons") -> """{"addons":[]}"""
                request.url.encodedPath.endsWith("/library") -> """{"items":[]}"""
                request.url.encodedPath.endsWith("/queue") -> """{"items":[]}"""
                request.url.parameters["view"] == "continue" -> {
                    val offset = request.url.parameters["offset"]
                    offsets.add(offset)
                    val id = if (offset == "0") "completed" else "older-unfinished"
                    val next = if (offset == "0") "1" else "null"
                    """{"items":[{"videoId":"$id","mediaType":"movie","mediaId":"$id","name":"$id","positionMs":10000,"durationMs":60000,"watched":false,"continueWatching":true,"updatedAt":"2026-10-02T12:00:00Z"}],"nextOffset":$next}"""
                }
                else -> """{"items":[]}"""
            }
            respond(body, HttpStatusCode.OK, headersOf(HttpHeaders.ContentType, "application/json"))
        }
        val snapshot = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
            .synchronizeProfile("https://conduit.example", "token", "p1")
        assertEquals(listOf<String?>("0", "1"), offsets.toList())
        assertEquals(setOf("completed", "older-unfinished"), snapshot.continueWatching.map { it.videoId }.toSet())
    }

    @Test
    fun metadataCacheDoesNotReuseAnotherProfilesConfiguredProvider() = runTest {
        var requests = 0
        val api = ConduitApi(HttpClient(MockEngine { request ->
            requests++
            val name = if (request.url.host == "first.example") "First provider" else "Second provider"
            respond("""{"meta":{"id":"show","type":"series","name":"$name","videos":[]}}""",
                HttpStatusCode.OK, headersOf(HttpHeaders.ContentType, "application/json"))
        }) { install(ContentNegotiation) { json() } })
        fun addon(host: String) = InstalledAddonSummary("a1", "fixture", "https://$host/manifest.json",
            Json.parseToJsonElement("""{"id":"fixture","name":"Fixture","resources":["meta"],"types":["series"]}""").jsonObject, 0, true)
        assertEquals("First provider", api.loadMeta(listOf(addon("first.example")), "series", "show").name)
        assertEquals("First provider", api.loadMeta(listOf(addon("first.example")), "series", "show").name)
        assertEquals("Second provider", api.loadMeta(listOf(addon("second.example")), "series", "show").name)
        assertEquals(2, requests)
    }

    @Test
    fun metadataRefreshDiscoversNewEpisodesInsteadOfReturningTheCachedFinale() = runTest {
        var requests = 0
        val api = ConduitApi(mockClient { _, _ ->
            requests++
            val next = if (requests > 1) """,{"id":"next","season":2,"episode":1}""" else ""
            """{"meta":{"id":"show","type":"series","name":"Show","videos":[{"id":"finale","season":1,"episode":2}$next]}}"""
        })
        val addons = listOf(InstalledAddonSummary(
            id = "addon", manifestId = "addon", manifestUrl = "https://addon.example/manifest.json",
            manifest = Json.parseToJsonElement("""{"id":"addon","types":["series"],"resources":["meta"]}""").jsonObject,
            position = 0, enabled = true,
        ))
        assertEquals(1, api.loadMeta(addons, "series", "show").videos.size)
        assertEquals(1, api.loadMeta(addons, "series", "show").videos.size)
        assertEquals(2, api.loadMeta(addons, "series", "show", refresh = true).videos.size)
        assertEquals(2, requests)
    }

    @Test
    fun validatesHealthAndAuthenticationConfiguration() = runTest {
        val client = mockClient { path, _ ->
            when (path) {
                "/health" -> """{"status":"ok"}"""
                "/v1/auth/config" ->
                    """{"needsOwner":false,"localRegistration":false,"oidc":{"enabled":true,"provider":"google","displayName":"Continue with Google"}}"""
                else -> error("Unexpected path $path")
            }
        }

        val result = ConduitApi(client).validate("https://conduit.example")
        assertTrue(result.authentication.oidc.enabled)
        assertEquals("google", result.authentication.oidc.provider)
    }

    @Test
    fun bootstrapSendsBearerOnlyToSelectedServerRequest() = runTest {
        var authorization: String? = null
        val client = mockClient { _, header ->
            authorization = header
            """{"households":[{"id":"home","name":"Home","role":"owner","profiles":[{"id":"p1","name":"Alex","isKids":false}]}]}"""
        }

        val result = ConduitApi(client).bootstrap("https://conduit.example", "session-secret")
        assertEquals("Bearer session-secret", authorization)
        assertEquals("Alex", result.households.single().profiles.single().name)
    }

    @Test
    fun rejectsUnexpectedHealthResponse() = runTest {
        val client = mockClient { _, _ -> """{"status":"starting"}""" }
        assertFailsWith<ServerRequestException> {
            ConduitApi(client).validate("https://conduit.example")
        }
    }

    @Test
    fun signInCapturesBearerAndRepositoryRestoresBootstrap() = runTest {
        val engine = MockEngine { request ->
            val content = when (request.url.encodedPath) {
                "/api/auth/sign-in/email" -> "{}"
                "/health" -> """{"status":"ok"}"""
                "/v1/auth/config" ->
                    """{"needsOwner":false,"localRegistration":false,"oidc":{"enabled":false}}"""
                "/v1/bootstrap" ->
                    """{"households":[{"id":"home","name":"Home","role":"owner","profiles":[{"id":"p1","name":"Alex","isKids":false}]}]}"""
                else -> error("Unexpected path ${request.url.encodedPath}")
            }
            val headers = if (request.url.encodedPath == "/api/auth/sign-in/email") {
                headersOf(
                    HttpHeaders.ContentType to listOf("application/json"),
                    "set-auth-token" to listOf("signed-session"),
                )
            } else {
                headersOf(HttpHeaders.ContentType, "application/json")
            }
            respond(content, HttpStatusCode.OK, headers)
        }
        val api = ConduitApi(
            HttpClient(engine) { install(ContentNegotiation) { json() } },
        )
        val vault = SessionVault(MemorySecureStore())
        val repository = AccountRepository(api, vault)
        val endpoint = ServerEndpoint("https://conduit.example", "conduit.example")
        val auth = AuthenticationConfiguration(false, false, OidcConfiguration(false))

        val signedIn = repository.signIn(endpoint, auth, "alex@example.test", "password")
        assertIs<AccountStatus.SignedIn>(signedIn)
        assertEquals("signed-session", vault.loadFor(endpoint.baseUrl)?.token)

        val restored = repository.restore(endpoint)
        assertIs<AccountStatus.SignedIn>(restored)
        assertEquals("Alex", restored.bootstrap.households.single().profiles.single().name)
    }

    @Test
    fun registrationSurfacesServerValidationMessage() = runTest {
        val engine = MockEngine {
            respond(
                """{"code":"PASSWORD_TOO_SHORT","message":"Password is too short"}""",
                HttpStatusCode.UnprocessableEntity,
                headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })

        val failure = assertFailsWith<ServerRequestException> {
            api.register("https://conduit.example", "alex@example.test", "short")
        }

        assertEquals(422, failure.statusCode)
        assertEquals("Password is too short", failure.message)
    }

    @Test
    fun offlineRestoreRetainsEncryptedSession() = runTest {
        val engine = MockEngine {
            respond("unavailable", HttpStatusCode.ServiceUnavailable)
        }
        val api = ConduitApi(HttpClient(engine))
        val vault = SessionVault(MemorySecureStore())
        val endpoint = ServerEndpoint("https://offline.example", "offline.example")
        vault.save(StoredSession(endpoint.baseUrl, "keep-this-token"))

        assertIs<AccountStatus.Error>(AccountRepository(api, vault).restore(endpoint))
        assertEquals("keep-this-token", vault.loadFor(endpoint.baseUrl)?.token)
    }

    @Test
    fun sessionRestoreIsBoundToItsServer() {
        val vault = SessionVault(MemorySecureStore())
        vault.save(StoredSession("https://first.example", "first-token"))

        assertEquals(null, vault.loadFor("https://second.example"))
        assertEquals("first-token", vault.loadFor("https://first.example")?.token)
    }

    @Test
    fun profileSyncCachesSensitiveAddonConfigurationForOfflineUse() = runTest {
        var online = true
        val requestedProgressViews = mutableSetOf<String>()
        val engine = MockEngine { request ->
            if (!online) throw kotlinx.io.IOException("offline")
            val body = when {
                request.url.encodedPath.endsWith("/addons") ->
                    """{"addons":[{"id":"a1","manifestId":"fixture","manifestUrl":"https://secret.example/manifest.json?token=private","manifest":{"id":"fixture","name":"Fixture"},"position":0,"enabled":true}]}"""
                request.url.encodedPath.endsWith("/library") ->
                    """{"items":[{"id":"movie:1","type":"movie","name":"A Movie","updatedAt":"2026-07-31T00:00:00Z"}]}"""
                request.url.encodedPath.endsWith("/queue") -> """{"items":[]}"""
                request.url.encodedPath.endsWith("/progress") -> {
                    request.url.parameters["view"]?.let(requestedProgressViews::add)
                    """{"items":[{"videoId":"v1","mediaType":"movie","mediaId":"1","name":"A Movie","positionMs":1000,"durationMs":2000,"watched":false,"updatedAt":"2026-07-31T00:00:00Z"}]}"""
                }
                else -> error("Unexpected path ${request.url.encodedPath}")
            }
            respond(body, HttpStatusCode.OK, headersOf(HttpHeaders.ContentType, "application/json"))
        }
        val client = HttpClient(engine) { install(ContentNegotiation) { json() } }
        val secure = MemorySecureStore()
        val repository = ProfileSyncRepository(ConduitApi(client), secure)

        val fresh = repository.synchronize("https://conduit.example", "token", "p1")
        assertEquals("A Movie", fresh.snapshot?.library?.single()?.name)
        assertEquals(setOf("status", "history", "continue"), requestedProgressViews)
        assertTrue(fresh.offline.not())

        online = false
        val offline = repository.synchronize("https://conduit.example", "token", "p1")
        assertTrue(offline.offline)
        assertEquals("fixture", offline.snapshot?.addons?.single()?.manifestId)
    }

    @Test
    fun homeCatalogsUseManifestResourcePathsAndToleratePartialFailure() = runTest {
        val engine = MockEngine { request ->
            if (request.url.encodedPath.contains("series")) {
                respond("unavailable", HttpStatusCode.ServiceUnavailable)
            } else {
                respond(
                    """{"metas":[{"id":"tt1","type":"movie","name":"A Movie","poster":"https://img.example/poster.jpg"}]}""",
                    HttpStatusCode.OK,
                    headersOf(HttpHeaders.ContentType, "application/json"),
                )
            }
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
        val addon = InstalledAddonSummary(
            id = "a1",
            manifestId = "fixture",
            manifestUrl = "https://addon.example/configured/manifest.json?secret=removed",
            manifest = kotlinx.serialization.json.Json.parseToJsonElement(
                """{"name":"Fixture","catalogs":[{"id":"popular","type":"movie","name":"Popular"},{"id":"popular","type":"series","name":"Series"},{"id":"featured","type":"movie","name":"Featured"},{"id":"featured","type":"series","name":"Featured Series"},{"id":"required","type":"movie","name":"Required","extra":[{"name":"search","isRequired":true}]}]}""",
            ).jsonObject,
            position = 0,
            enabled = true,
        )

        val result = api.loadHomeCatalogs(listOf(addon)).last()

        assertEquals(
            listOf(
                "/configured/catalog/movie/popular.json",
                "/configured/catalog/series/popular.json",
                "/configured/catalog/movie/featured.json",
                "/configured/catalog/series/featured.json",
            ).sorted(),
            engine.requestHistory.map { it.url.encodedPath }.sorted(),
        )
        assertEquals(2, result.catalogs.size)
        val popular = result.catalogs.first { it.catalogId == "popular" }
        assertEquals("A Movie", popular.items.single().name)
        assertEquals("a1", popular.addonId)
        assertEquals("movie", popular.type)
        assertEquals("Popular · Movies", popular.title)
        assertEquals(2, result.failedRequests)
    }

    @Test
    fun homeCatalogsFollowProfileOrderTitlesAndVisibility() = runTest {
        val engine = MockEngine {
            respond(
                """{"metas":[{"id":"tt1","type":"movie","name":"A Movie"}]}""",
                HttpStatusCode.OK,
                headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
        val addon = InstalledAddonSummary(
            id = "a1",
            manifestId = "fixture",
            manifestUrl = "https://addon.example/manifest.json",
            manifest = kotlinx.serialization.json.Json.parseToJsonElement(
                """{"name":"Fixture","catalogs":[{"id":"popular","type":"movie","name":"Popular"},{"id":"popular","type":"series","name":"Popular"},{"id":"featured","type":"movie","name":"Featured"}]}""",
            ).jsonObject,
            position = 0,
            enabled = true,
        )

        val result = api.loadHomeCatalogs(
            listOf(addon, addon.copy(id = "a2")),
            listOf(
                HomeRowSetting("fixture:series:popular", enabled = true, title = "Shows"),
                HomeRowSetting("fixture:movie:featured", enabled = false),
            ),
        ).last()

        // The hidden row and the second install's copies are never requested.
        assertEquals(listOf("/catalog/movie/popular.json", "/catalog/series/popular.json"), engine.requestHistory.map { it.url.encodedPath }.sorted())
        assertEquals(listOf("Shows", "Popular · Movies"), result.catalogs.map { it.title })
        assertEquals("a1", result.catalogs.first().addonId)
    }

    @Test
    fun aSlowHomeCatalogDoesNotHoldBackTheOthersAndTakesItsSavedPlace() = runTest {
        val slow = CompletableDeferred<Unit>()
        val api = ConduitApi(HttpClient(MockEngine { request ->
            if (request.url.encodedPath.contains("slow")) slow.await()
            respond(
                """{"metas":[{"id":"tt1","type":"movie","name":"New"}]}""",
                HttpStatusCode.OK,
                headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }) { install(ContentNegotiation) { json() } })
        val addon = InstalledAddonSummary(
            id = "a1",
            manifestId = "fixture",
            manifestUrl = "https://addon.example/manifest.json",
            manifest = Json.parseToJsonElement(
                """{"name":"Fixture","catalogs":[{"id":"first","type":"movie"},{"id":"slow","type":"movie"},{"id":"last","type":"movie"}]}""",
            ).jsonObject,
            position = 0,
            enabled = true,
        )

        val shown = mutableListOf<List<String>>()
        api.loadHomeCatalogs(listOf(addon)).collect { result ->
            shown += result.catalogs.map { it.catalogId }
            if (result.catalogs.size == 2) slow.complete(Unit)
        }
        assertEquals(listOf(listOf("first", "last"), listOf("first", "slow", "last")), shown.takeLast(2))

        // On a reload, a row that has not answered yet keeps what it showed.
        val old = HomeCatalog("fixture:movie:slow", "Slow", listOf(CatalogItem("tt0", "movie", "Old")), "a1", "movie", "slow")
        val reload = api.loadHomeCatalogs(listOf(addon), previous = listOf(old)).toList()
        assertTrue(reload.all { result -> result.catalogs.any { it.catalogId == "slow" } })
        assertEquals("New", reload.last().catalogs[1].items.single().name)
    }

    @Test
    fun aFailedHomeCatalogIsNotShownAsAnEmptyHomeWhileOthersLoad() = runTest {
        val api = ConduitApi(HttpClient(MockEngine { request ->
            if (request.url.encodedPath.contains("slow")) {
                delay(200)
                respond(
                    """{"metas":[{"id":"tt1","type":"movie","name":"New"}]}""",
                    HttpStatusCode.OK,
                    headersOf(HttpHeaders.ContentType, "application/json"),
                )
            } else {
                respond("{}", HttpStatusCode.InternalServerError)
            }
        }) { install(ContentNegotiation) { json() } })
        val addon = InstalledAddonSummary(
            id = "a1",
            manifestId = "fixture",
            manifestUrl = "https://addon.example/manifest.json",
            manifest = Json.parseToJsonElement(
                """{"name":"Fixture","catalogs":[{"id":"broken","type":"movie"},{"id":"slow","type":"movie"}]}""",
            ).jsonObject,
            position = 0,
            enabled = true,
        )

        val results = api.loadHomeCatalogs(listOf(addon)).toList()
        assertTrue(results.all { result -> result.catalogs.map { it.catalogId } == listOf("slow") })
        assertEquals(1, results.last().failedRequests)

        // Rows from before are there at once in their saved order, and one that fails keeps its titles.
        fun old(id: String) = HomeCatalog("fixture:movie:$id", id, listOf(CatalogItem("tt0", "movie", "Old")), "a1", "movie", id)
        val reload = api.loadHomeCatalogs(listOf(addon), previous = listOf(old("slow"), old("broken"))).toList()
        assertTrue(reload.all { result -> result.catalogs.map { it.catalogId } == listOf("broken", "slow") })
        assertEquals(listOf("Old", "Old"), reload.first().catalogs.map { it.items.single().name })
        assertEquals(listOf("Old", "New"), reload.last().catalogs.map { it.items.single().name })
        assertEquals(1, reload.last().failedRequests)
    }

    /** Six rows and a collection of six catalogs from one slow add-on, and one row from a quick one. */
    private fun slowAndQuickAddons(): List<InstalledAddonSummary> {
        fun addon(id: String, count: Int) = InstalledAddonSummary(
            id = id,
            manifestId = id,
            manifestUrl = "https://$id.example/manifest.json",
            manifest = Json.parseToJsonElement(
                """{"name":"$id","catalogs":[${(1..count).joinToString { """{"id":"c$it","type":"movie"}""" }}]}""",
            ).jsonObject,
            position = 0,
            enabled = true,
        )
        val sources = (1..6).map { Json.parseToJsonElement("""{"kind":"catalog","addon":"slow","type":"movie","id":"s$it"}""").jsonObject }
        return listOf(addon("slow", 6), addon("quick", 1)).withCollections(listOf(MediaCollection("mine", "Mine", sources)))
    }

    @Test
    fun homeRequestsTakeTurnsPerHost() = runTest {
        val arrived = Channel<String>(Channel.UNLIMITED)
        val answers = Channel<Unit>(Channel.UNLIMITED)
        val api = ConduitApi(HttpClient(MockEngine { request ->
            if (request.url.host == "slow.example") {
                arrived.send(request.url.encodedPath)
                answers.receive()
            }
            respond(
                """{"metas":[{"id":"tt1","type":"movie","name":"A Movie"}]}""",
                HttpStatusCode.OK,
                headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }) { install(ContentNegotiation) { json() } })
        val quickShown = CompletableDeferred<Unit>()
        val result = async {
            api.loadHomeCatalogs(slowAndQuickAddons())
                .onEach { result -> if (result.catalogs.any { it.addonId == "quick" }) quickShown.complete(Unit) }
                .last()
        }

        // The slow add-on is full, and the quick one is shown anyway.
        repeat(HOME_REQUESTS_PER_HOST) { arrived.receive() }
        quickShown.await()
        withContext(Dispatchers.Default) { delay(50) }
        assertTrue(arrived.tryReceive().isFailure)

        // One answer lets exactly one more request through.
        answers.send(Unit)
        arrived.receive()
        withContext(Dispatchers.Default) { delay(50) }
        assertTrue(arrived.tryReceive().isFailure)

        repeat(11) { answers.send(Unit) }
        val home = result.await()
        assertEquals(0, home.failedRequests)
        assertEquals(listOf("mine", "c1", "c2", "c3", "c4", "c5", "c6", "c1"), home.catalogs.map { it.catalogId })
    }

    @Test
    fun cancellingAHomeLoadStopsItsRequests() = runTest {
        val arrived = Channel<Unit>(Channel.UNLIMITED)
        val stopped = Channel<Unit>(Channel.UNLIMITED)
        val api = ConduitApi(HttpClient(MockEngine {
            arrived.send(Unit)
            try {
                awaitCancellation()
            } finally {
                stopped.trySend(Unit)
            }
        }) { install(ContentNegotiation) { json() } })
        val shown = mutableListOf<HomeCatalogResult>()
        val load = launch { api.loadHomeCatalogs(slowAndQuickAddons().filter { it.id != "quick" }).collect { shown += it } }
        repeat(HOME_REQUESTS_PER_HOST) { arrived.receive() }

        load.cancelAndJoin()
        withContext(Dispatchers.Default) { delay(50) }
        // A waiting request may start just as the load is cancelled. It has to stop as well.
        var sent = HOME_REQUESTS_PER_HOST
        while (arrived.tryReceive().isSuccess) sent++
        repeat(sent) { stopped.receive() }
        assertTrue(sent < 12, "All 12 requests were sent")
        assertTrue(shown.isEmpty())
    }

    @Test
    fun onlyHomeWaitsLongerForAnAddon() = runTest {
        val timeouts = Channel<Pair<String, HttpTimeoutConfig?>>(Channel.UNLIMITED)
        val api = ConduitApi(HttpClient(MockEngine { request ->
            timeouts.send(request.url.encodedPath to request.getCapabilityOrNull(HttpTimeoutCapability))
            respond(
                """{"metas":[{"id":"tt1","type":"movie","name":"A Movie"}]}""",
                HttpStatusCode.OK,
                headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }) { install(ContentNegotiation) { json() } })
        api.session = StoredSession("https://server.example", "token")
        val addon = slowAndQuickAddons().first { it.id == "quick" }
        val sources = listOf(
            Json.parseToJsonElement("""{"kind":"catalog","addon":"quick","type":"movie","id":"s1"}""").jsonObject,
            TmdbList("31", "Tom Hanks").asCollectionSource("person"),
        )
        val addons = listOf(addon).withCollections(listOf(MediaCollection("mine", "Mine", sources)))

        api.loadHomeCatalogs(addons).last()
        val home = List(3) { timeouts.receive() }.toMap()
        val patient = HttpTimeoutConfig(requestTimeoutMillis = 30_000, connectTimeoutMillis = 15_000, socketTimeoutMillis = 30_000)
        assertEquals(
            mapOf("/catalog/movie/c1.json" to patient, "/catalog/movie/s1.json" to patient, "/v1/metadata/lists/person/31" to null),
            home,
        )

        // Discover asks for the same catalogs with the client's own timeouts.
        api.loadCollection(addons, sources)
        api.loadCatalog(discoverCatalogs(listOf(addon)).single())
        assertEquals(listOf(null, null, null), List(3) { timeouts.receive().second })
    }

    @Test
    fun discoverCatalogsExposeFiltersAndCatalogRequestsEncodeExtras() = runTest {
        var requestedPath = ""
        val engine = MockEngine { request ->
            requestedPath = request.url.encodedPath
            respond(
                """{"metas":[{"id":"tt1","type":"movie","name":"A Movie"}]}""",
                HttpStatusCode.OK,
                headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
        val addon = InstalledAddonSummary(
            id = "a1",
            manifestId = "fixture",
            manifestUrl = "https://addon.example/config/manifest.json",
            manifest = Json.parseToJsonElement(
                """{"name":"Fixture","catalogs":[
                    {"id":"popular","type":"movie","name":"Popular","extra":[{"name":"genre","options":["Drama","Science Fiction"]}]},
                    {"id":"personal","type":"movie","extra":[{"name":"token","isRequired":true}]}
                ]}""",
            ).jsonObject,
            position = 0,
            enabled = true,
        )

        val catalog = discoverCatalogs(listOf(addon)).single()
        val items = api.loadCatalog(catalog, genre = "Science Fiction", skip = 20)

        assertTrue(catalog.supportsGenre)
        assertEquals(listOf("Drama", "Science Fiction"), catalog.genres)
        assertEquals("A Movie", items.single().name)
        assertEquals("/config/catalog/movie/popular/genre=Science%20Fiction&skip=20.json", requestedPath)
    }

    @Test
    fun profileMutationsUseExistingLibraryAndProgressRoutes() = runTest {
        val requests = mutableListOf<Pair<HttpMethod, String>>()
        val engine = MockEngine { request ->
            requests += request.method to request.url.encodedPath
            val body = when (request.method) {
                HttpMethod.Put -> if (request.url.encodedPath.contains("/library/")) {
                    """{"item":{"id":"movie","type":"movie","name":"Movie","updatedAt":"2026-08-09T00:00:00Z"}}"""
                } else {
                    """{"item":{"videoId":"movie","mediaType":"movie","mediaId":"movie","name":"Movie","positionMs":0,"durationMs":0,"watched":true,"updatedAt":"2026-08-09T00:00:00Z"}}"""
                }
                HttpMethod.Patch ->
                    """{"item":{"videoId":"movie","mediaType":"movie","mediaId":"movie","name":"Movie","positionMs":0,"durationMs":0,"watched":true,"updatedAt":"2026-08-09T00:00:00Z"}}"""
                HttpMethod.Delete -> ""
                else -> error("Unexpected method ${request.method}")
            }
            respond(body, if (request.method == HttpMethod.Delete) HttpStatusCode.NoContent else HttpStatusCode.OK, headersOf(HttpHeaders.ContentType, "application/json"))
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
        val item = CatalogItem("movie", "movie", "Movie")
        val progress = ProgressSummary("movie", "movie", "movie", "Movie", positionMs = 1, durationMs = 2, watched = false, updatedAt = "2026-01-01")

        api.saveLibraryItem("https://conduit.example", "token", "p1", item)
        api.setProgressWatched("https://conduit.example", "token", "p1", progress, item, null, true)
        api.setProgressDismissed("https://conduit.example", "token", "p1", "movie", true)
        api.deleteProgress("https://conduit.example", "token", "p1", "movie")

        assertEquals(
            listOf(
                HttpMethod.Put to "/v1/profiles/p1/library/movie/movie",
                HttpMethod.Patch to "/v1/profiles/p1/progress/movie",
                HttpMethod.Patch to "/v1/profiles/p1/progress/movie",
                HttpMethod.Delete to "/v1/profiles/p1/progress/movie",
            ),
            requests,
        )
    }

    @Test
    fun dismissProgressAcceptsAnEmptySuccessResponse() = runTest {
        val engine = MockEngine {
            respond("", HttpStatusCode.NoContent)
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })

        api.setProgressDismissed("https://conduit.example", "token", "p1", "movie", true)
    }

    @Test
    fun metadataAndStreamsUseStremioResourcePaths() = runTest {
        val requested = mutableListOf<String>()
        val engine = MockEngine { request ->
            requested += request.url.encodedPath
            val body = when {
                request.url.encodedPath.contains("/meta/") ->
                    """{"meta":{"id":"tt1","type":"movie","name":"A Movie","description":"Details","writer":["A Writer"],"country":"US","trailerStreams":[{"youtubeId":"trailer-id"}]}}"""
                request.url.encodedPath.contains("/stream/") ->
                    """{"streams":[{"url":"https://video.example/movie.mp4","name":"Direct"}]}"""
                else -> error("Unexpected path ${request.url.encodedPath}")
            }
            respond(body, HttpStatusCode.OK, headersOf(HttpHeaders.ContentType, "application/json"))
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
        val addon = InstalledAddonSummary(
            id = "a1", manifestId = "fixture",
            manifestUrl = "https://addon.example/config/manifest.json",
            manifest = kotlinx.serialization.json.Json.parseToJsonElement("""{"name":"Fixture","resources":["meta","stream"]}""").jsonObject,
            position = 0, enabled = true,
        )

        val metadata = api.loadMeta(listOf(addon), "movie", "tt1")
        assertEquals("Details", metadata.description)
        assertEquals(listOf("A Writer"), metadata.writer)
        assertEquals("US", metadata.country)
        assertEquals("trailer-id", metadata.trailerStreams.single().youtubeId)
        assertEquals("Direct", api.loadStreams(listOf(addon), "movie", "tt1").single().stream.name)
        assertEquals(listOf("/config/meta/movie/tt1.json", "/config/stream/movie/tt1.json"), requested)
    }

    @Test
    fun cinemetaGapsAreFilledFromOneLiveRequest() = runTest {
        data class Case(val name: String, val original: MetaItem, val live: MetaItem, val expected: MetaItem)
        val base = MetaItem(id = "tt1", type = "movie", name = "Original")
        val live = MetaItem(id = "other", type = "movie", name = "Live", description = "Live, complete.", imdbRating = "8.4", country = "US")
        val cases = listOf(
            Case("cut description, own rating kept", base.copy(description = "Cut sho...", imdbRating = "7.0"), live,
                base.copy(description = "Live, complete.", imdbRating = "7.0")),
            Case("cut with an ellipsis character", base.copy(description = "Cut sho… ", imdbRating = "7.0"), live,
                base.copy(description = "Live, complete.", imdbRating = "7.0")),
            Case("missing rating, complete description kept", base.copy(description = "Complete."), live,
                base.copy(description = "Complete.", imdbRating = "8.4")),
            Case("blank rating", base.copy(description = "Complete.", imdbRating = " "), live,
                base.copy(description = "Complete.", imdbRating = "8.4")),
            Case("both", base.copy(description = "Cut sho..."), live,
                base.copy(description = "Live, complete.", imdbRating = "8.4")),
            Case("live description also cut", base.copy(description = "Cut sho..."), live.copy(description = "Also cu..."),
                base.copy(description = "Cut sho...", imdbRating = "8.4")),
            Case("live description blank", base.copy(description = "Cut sho...", imdbRating = "7.0"), live.copy(description = " "),
                base.copy(description = "Cut sho...", imdbRating = "7.0")),
            Case("unrated on both hosts", base.copy(description = "Complete."), live.copy(imdbRating = null),
                base.copy(description = "Complete.")),
        )
        for ((name, original, answer, expected) in cases) {
            val requested = mutableListOf<String>()
            val api = cinemetaApi(original, requested) { respond(metaBody(answer)) }
            val addons = listOf(metaAddon(CINEMETA_HOST))

            // The title itself never waits for the second request.
            api.loadMeta(addons, "movie", "tt1")
            assertEquals(listOf("https://$CINEMETA_HOST/meta/movie/tt1.json"), requested, name)

            assertEquals(expected, api.completeMeta(addons, "movie", "tt1"), name)
            assertEquals(expected, api.cachedMeta(addons, "movie", "tt1"), name)
            assertEquals("https://cinemeta-live.strem.io/meta/movie/tt1.json", requested.last(), name)

            // Opening it again, even after a refresh, does not ask the live host again.
            api.completeMeta(addons, "movie", "tt1")
            assertEquals(2, requested.size, name)
            api.loadMeta(addons, "movie", "tt1", refresh = true)
            assertEquals(expected, api.completeMeta(addons, "movie", "tt1"), name)
            assertEquals(3, requested.size, name)
        }
    }

    @Test
    fun completeOrOtherAddonMetadataMakesNoLiveRequest() = runTest {
        val gaps = MetaItem(id = "tt1", type = "movie", name = "Original", description = "Cut sho...")
        for ((host, original) in listOf(
            CINEMETA_HOST to gaps.copy(description = "Complete.", imdbRating = "7.0"),
            "addon.example" to gaps,
        )) {
            val requested = mutableListOf<String>()
            val api = cinemetaApi(original, requested) { error("Unexpected request") }
            val addons = listOf(metaAddon(host))

            api.loadMeta(addons, "movie", "tt1")
            assertEquals(original, api.completeMeta(addons, "movie", "tt1"))
            assertEquals(listOf("https://$host/meta/movie/tt1.json"), requested)
        }
    }

    @Test
    fun failedLiveRequestKeepsTheOriginal() = runTest {
        val original = MetaItem(id = "tt1", type = "movie", name = "Original", description = "Cut sho...")
        val answers = mapOf<String, suspend MockRequestHandleScope.() -> HttpResponseData>(
            "HTTP error" to { respond(metaBody(original.copy(description = "Complete.")), HttpStatusCode.InternalServerError) },
            "network failure" to { error("offline") },
            "request cancelled by its own timeout" to { throw CancellationException("timed out") },
            "no answer" to { awaitCancellation() },
            "invalid body" to { respond("not json") },
            "no metadata" to { respond("{}") },
        )
        for ((name, answer) in answers) {
            val requested = mutableListOf<String>()
            val api = cinemetaApi(original, requested, answer)
            val addons = listOf(metaAddon(CINEMETA_HOST))

            api.loadMeta(addons, "movie", "tt1")
            assertEquals(original, api.completeMeta(addons, "movie", "tt1"), name)
            assertEquals(2, requested.size, name)
        }
    }

    @Test
    fun cancellationPassesThroughTheLiveRequest() = runTest {
        val started = CompletableDeferred<Unit>()
        val original = MetaItem(id = "tt1", type = "movie", name = "Original", description = "Cut sho...")
        val api = cinemetaApi(original, mutableListOf()) {
            started.complete(Unit)
            awaitCancellation()
        }
        val addons = listOf(metaAddon(CINEMETA_HOST))
        api.loadMeta(addons, "movie", "tt1")
        var returned = false
        val completion = launch {
            api.completeMeta(addons, "movie", "tt1")
            returned = true
        }
        started.await()
        completion.cancelAndJoin()

        assertFalse(returned)
    }

    @Test
    fun metadataNormalizesNullAndScalarCreditFields() = runTest {
        val engine = MockEngine {
            respond(
                """{"meta":{
                    "id":"series:sg1",
                    "type":"series",
                    "name":"Stargate SG-1",
                    "director":null,
                    "cast":"Richard Dean Anderson",
                    "writer":["Writer A",null,"  "],
                    "description":"  ",
                    "country":" ",
                    "awards":"  ",
                    "genres":null,
                    "trailers":null,
                    "trailerStreams":null,
                    "videos":null
                }}""",
                HttpStatusCode.OK,
                headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
        val addon = InstalledAddonSummary(
            id = "cinemeta",
            manifestId = "cinemeta",
            manifestUrl = "https://addon.example/manifest.json",
            manifest = Json.parseToJsonElement(
                """{"name":"Cinemeta","resources":["meta"]}""",
            ).jsonObject,
            position = 0,
            enabled = true,
        )

        val metadata = api.loadMeta(listOf(addon), "series", "series:sg1")

        assertEquals(emptyList<String>(), metadata.director)
        assertEquals(listOf("Richard Dean Anderson"), metadata.cast)
        assertEquals(listOf("Writer A"), metadata.writer)
        assertEquals(null, metadata.description)
        assertEquals(null, metadata.country)
        assertEquals(null, metadata.awards)
        assertEquals(emptyList<String>(), metadata.genres)
        assertTrue(metadata.trailers.isEmpty())
        assertTrue(metadata.trailerStreams.isEmpty())
        assertTrue(metadata.videos.isEmpty())
    }

    @Test
    fun streamParsingAcceptsProviderHeaderValuesAndNonNumericFileIndexes() = runTest {
        val engine = MockEngine {
            respond(
                """{"streams":[{"url":"https://video.example/live","fileIdx":"2","behaviorHints":{"proxyHeaders":{"request":{"Referer":"https://provider.example/","X-Flag":1}}}}]}""",
                HttpStatusCode.OK,
                headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json(Json { ignoreUnknownKeys = true }) } })
        val addon = InstalledAddonSummary(
            id = "a1", manifestId = "fixture", manifestUrl = "https://addon.example/manifest.json",
            manifest = Json.parseToJsonElement("""{"name":"Fixture","resources":["stream"]}""").jsonObject,
            position = 0, enabled = true,
        )

        val stream = api.loadStreams(listOf(addon), "movie", "tt1").single().stream
        assertEquals("https://video.example/live", stream.url)
        assertEquals("https://provider.example/", stream.behaviorHints?.proxyHeaders?.request?.get("Referer")?.jsonPrimitive?.content)
    }

    @Test
    fun mobileOAuthCorrelatesCallbackAndPersistsExchangedSession() = runTest {
        var exchangeAttempts = 0
        val engine = MockEngine { request ->
            val body = when (request.url.encodedPath) {
                "/v1/auth/mobile/start" ->
                    """{"requestId":"request-12345678901234567890123456789012","expiresAt":"2099-07-31T01:00:00Z","authorizationUrl":"https://conduit.example/v1/auth/mobile/authorize?request=abc"}"""
                "/v1/auth/mobile/exchange" -> {
                    exchangeAttempts += 1
                    """{"token":"oauth-session","expiresAt":"2099-08-07T00:00:00Z"}"""
                }
                "/v1/bootstrap" -> """{"households":[]}"""
                else -> error("Unexpected path ${request.url.encodedPath}")
            }
            respond(body, HttpStatusCode.OK, headersOf(HttpHeaders.ContentType, "application/json"))
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
        val vault = SessionVault(MemorySecureStore())
        val repository = AccountRepository(api, vault)
        val endpoint = ServerEndpoint("https://conduit.example", "conduit.example")
        val pending = repository.startOAuth(endpoint, PkcePair("v".repeat(43), "c".repeat(43)))

        val result = repository.completeOAuth(
            endpoint,
            "conduit://oauth/callback?request=${pending.requestId}&code=${"x".repeat(43)}",
        )
        assertIs<AccountStatus.SignedIn>(result)
        assertEquals("oauth-session", vault.loadFor(endpoint.baseUrl)?.token)
        assertEquals(null, vault.pendingOAuth(endpoint.baseUrl))
        assertIs<AccountStatus.Error>(
            repository.completeOAuth(
                endpoint,
                "conduit://oauth/callback?request=${pending.requestId}&code=${"x".repeat(43)}",
            ),
        )
        assertEquals(1, exchangeAttempts)
    }

    @Test
    fun transientOAuthExchangeFailureKeepsPendingRequestForRetry() = runTest {
        var exchangeAttempts = 0
        val engine = MockEngine { request ->
            when (request.url.encodedPath) {
                "/v1/auth/mobile/start" -> respond(
                    """{"requestId":"request-transient","expiresAt":"2099-08-31T01:00:00Z","authorizationUrl":"https://conduit.example/auth"}""",
                    HttpStatusCode.OK,
                    headersOf(HttpHeaders.ContentType, "application/json"),
                )
                "/v1/auth/mobile/exchange" -> {
                    exchangeAttempts += 1
                    respond("temporary", HttpStatusCode.ServiceUnavailable)
                }
                else -> error("Unexpected path ${request.url.encodedPath}")
            }
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
        val vault = SessionVault(MemorySecureStore())
        val repository = AccountRepository(api, vault)
        val endpoint = ServerEndpoint("https://conduit.example", "conduit.example")
        val pending = repository.startOAuth(endpoint, PkcePair("v".repeat(43), "c".repeat(43)))

        assertIs<AccountStatus.Error>(
            repository.completeOAuth(
                endpoint,
                "conduit://oauth/callback?request=${pending.requestId}&code=${"x".repeat(43)}",
            ),
        )
        assertEquals(1, exchangeAttempts)
        assertTrue(repository.hasPendingOAuth(endpoint.baseUrl))
    }

    @Test
    fun expiredSessionIsClearedOnlyAfterConfirmedUnauthorizedBootstrap() = runTest {
        val engine = MockEngine { request ->
            when (request.url.encodedPath) {
                "/health" -> respond(
                    """{"status":"ok"}""",
                    HttpStatusCode.OK,
                    headersOf(HttpHeaders.ContentType, "application/json"),
                )
                "/v1/auth/config" -> respond(
                    """{"needsOwner":false,"localRegistration":false,"oidc":{"enabled":false}}""",
                    HttpStatusCode.OK,
                    headersOf(HttpHeaders.ContentType, "application/json"),
                )
                "/v1/bootstrap" -> respond("expired", HttpStatusCode.Unauthorized)
                else -> error("Unexpected path ${request.url.encodedPath}")
            }
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json() } })
        val vault = SessionVault(MemorySecureStore())
        val endpoint = ServerEndpoint("https://conduit.example", "conduit.example")
        vault.save(StoredSession(endpoint.baseUrl, "expired-session"))

        val result = AccountRepository(api, vault).restore(endpoint)

        assertIs<AccountStatus.SignedOut>(result)
        assertEquals(null, vault.loadFor(endpoint.baseUrl))
    }

    private fun metaAddon(host: String) = InstalledAddonSummary(
        id = host, manifestId = host, manifestUrl = "https://$host/manifest.json",
        manifest = Json.parseToJsonElement("""{"name":"Fixture","resources":["meta"]}""").jsonObject,
        position = 0, enabled = true,
    )

    private fun metaBody(item: MetaItem) = """{"meta":${Json.encodeToString(MetaItem.serializer(), item)}}"""

    /** Every host answers with [original], except Cinemeta's live one, which answers with [live]. */
    private fun cinemetaApi(
        original: MetaItem,
        requested: MutableList<String>,
        live: suspend MockRequestHandleScope.() -> HttpResponseData,
    ) = ConduitApi(HttpClient(MockEngine { request ->
        requested += request.url.toString()
        if (request.url.host == "cinemeta-live.strem.io") live() else respond(metaBody(original))
    }) {
        install(HttpTimeout)
        install(ContentNegotiation) { json() }
    })

    private fun mockClient(response: (path: String, authorization: String?) -> String): HttpClient {
        val engine = MockEngine { request ->
            respond(
                content = response(request.url.encodedPath, request.headers[HttpHeaders.Authorization]),
                status = HttpStatusCode.OK,
                headers = headersOf(HttpHeaders.ContentType, "application/json"),
            )
        }
        return HttpClient(engine) { install(ContentNegotiation) { json() } }
    }
}
