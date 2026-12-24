package media.conduit.mobile.account

import app.cash.sqldelight.driver.jdbc.sqlite.JdbcSqliteDriver
import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.http.ContentType
import io.ktor.http.HttpStatusCode
import io.ktor.http.content.OutgoingContent
import io.ktor.http.headersOf
import io.ktor.serialization.kotlinx.json.json
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import media.conduit.mobile.foundation.MemorySecureStore
import media.conduit.mobile.progressdb.ProgressDatabase
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class IncrementalProgressRepositoryTest {
    /** Issue 412: servers without the snapshot and queue routes read "snapshot" as a video ID and answer 200. */
    @Test
    fun addonsLoadFromAServerOlderThanIncrementalProgress() = runTest {
        val engine = MockEngine { request ->
            val path = request.url.encodedPath
            val headers = headersOf("Content-Type", ContentType.Application.Json.toString())
            when {
                path.endsWith("/progress/snapshot") -> respond("""{"item":null}""", HttpStatusCode.OK, headers)
                path.endsWith("/queue") -> respond("""{"statusCode":404}""", HttpStatusCode.NotFound, headers)
                path.endsWith("/library") -> respond("""{"items":[]}""", HttpStatusCode.OK, headers)
                path.endsWith("/addons") -> respond(
                    """{"addons":[{"id":"a1","manifestId":"fixture","manifestUrl":"https://addon.example/manifest.json","manifest":{"id":"fixture"},"position":0,"enabled":true}]}""",
                    HttpStatusCode.OK, headers,
                )
                else -> error("Unexpected request ${request.url}")
            }
        }
        val api = ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json(Json { ignoreUnknownKeys = true }) } })
        val profiles = ProfileSyncRepository(api, MemorySecureStore())
        val queued = PlaybackQueueItem(mediaType = "movie", mediaId = "tt1", videoId = "tt1", name = "Queued")
        profiles.savePendingQueue(Profile, listOf(queued))

        val progress = IncrementalProgressRepository(api, database()).synchronizeResult(Server, "token", Account, Profile)
        val state = profiles.synchronize(Server, "token", Profile, progress)

        assertNotNull(progress.failure)
        assertEquals("fixture", state.snapshot?.addons?.single()?.manifestId)
        assertEquals(listOf(queued), state.snapshot?.queue)
        assertEquals(listOf(queued), profiles.pendingQueue(Profile))
    }

    @Test
    fun authFailureKeepsQueuedEditsAndReportsAuthenticationRequired() = runTest {
        val database = database()
        val api = ConduitApi(HttpClient(MockEngine { respond("private token=secret", HttpStatusCode.Unauthorized) }) { install(ContentNegotiation) { json() } })
        val repository = IncrementalProgressRepository(api, database)
        val operationId = repository.enqueue(Server, Account, Profile, upsert())
        val result = repository.synchronizeResult(Server, "token", Account, Profile)
        assertEquals(401, (result.failure as ServerRequestException).statusCode)
        val diagnostic = repository.diagnostics(Server, Account, Profile).single()
        assertEquals(operationId, diagnostic.operationId)
        assertEquals(0L, diagnostic.attemptCount)
        assertTrue(!diagnostic.failed)
        assertTrue(result.items.isNotEmpty())
        repository.clear(Server, Account, Profile)
        assertTrue(repository.diagnostics(Server, Account, Profile).isEmpty())
    }

    @Test
    fun transientDeltaFailureIsReportedAlongsideTheLocalProjection() = runTest {
        val database = database()
        val scope = scopeKey(Server, Account, Profile)
        database.progressQueries.upsertScope(scope, generation = 1, cursor = 0, initialized = 1)
        val repository = IncrementalProgressRepository(ConduitApi(HttpClient(MockEngine {
            throw kotlinx.io.IOException("offline")
        })), database)
        repository.enqueue(Server, Account, Profile, upsert())
        val result = repository.synchronizeResult(Server, "token", Account, Profile)
        assertTrue(result.failure != null)
        assertTrue(result.items.isNotEmpty())
    }

    @Test
    fun hoursOfOfflinePlaybackSyncAsOneLateCheckpoint() = runTest {
        val database = database()
        val requestBodies = mutableListOf<String>()
        val offline = IncrementalProgressRepository(ConduitApi(HttpClient(MockEngine {
            throw kotlinx.io.IOException("offline")
        }) { install(ContentNegotiation) { json() } }), database)
        repeat(20) { index ->
            offline.enqueue(Server, Account, Profile, upsert().copy(positionMs = 1_000L * index, checkpointSequence = index + 1L))
            offline.synchronize(Server, "token", Account, Profile)
        }
        val pending = offline.diagnostics(Server, Account, Profile).single()
        assertEquals(0L, pending.attemptCount)
        assertTrue(!pending.failed)

        // Moves the saved checkpoint an hour back, as if the phone had been offline since.
        val row = database.progressQueries.selectOperations(scopeKey(Server, Account, Profile)).executeAsList().single()
        database.progressQueries.deleteOperation(row.scope_key, row.operation_id)
        database.progressQueries.insertOperation(row.scope_key, row.operation_id, row.operation_type,
            row.canonical_title_key, row.canonical_episode_key, row.payload, row.created_at - 3_600_000)
        IncrementalProgressRepository(api(requestBodies), database).synchronize(Server, "token", Account, Profile)

        val sent = Json.parseToJsonElement(requestBodies.single()).jsonObject.getValue("operation").jsonObject
        assertEquals("19000", sent.getValue("positionMs").jsonPrimitive.content)
        assertTrue(sent.getValue("checkpointAgeMs").jsonPrimitive.content.toLong() >= 3_600_000)
    }

    @Test
    fun promptProgressSendsNoAge() = runTest {
        val requestBodies = mutableListOf<String>()
        val repository = IncrementalProgressRepository(api(requestBodies), database())
        repository.enqueue(Server, Account, Profile, upsert())
        repository.synchronize(Server, "token", Account, Profile)
        assertTrue("checkpointAgeMs" !in requestBodies.single())
    }

    @Test
    fun retryAfterRepositoryRestartUsesTheSameOperationId() = runTest {
        val database = database()
        val requestBodies = mutableListOf<String>()
        val api = api(requestBodies)
        val first = IncrementalProgressRepository(api, database)
        val operationId = first.enqueue(Server, Account, Profile, upsert())

        IncrementalProgressRepository(api, database).synchronize(Server, "token", Account, Profile)

        val sentId = Json.parseToJsonElement(requestBodies.single()).jsonObject
            .getValue("operationId").jsonPrimitive.content
        assertEquals(operationId, sentId)
    }

    @Test
    fun offlineDismissalSupersedesOlderProgressAndSurvivesRestart() = runTest {
        val database = database()
        val requestBodies = mutableListOf<String>()
        val api = api(requestBodies)
        val first = IncrementalProgressRepository(api, database)
        first.enqueue(Server, Account, Profile, upsert())
        first.enqueue(
            Server,
            Account,
            Profile,
            ProgressOperation.DismissTitle(ProgressIdentity("series", "kitsu:1")),
        )

        IncrementalProgressRepository(api, database).synchronize(Server, "token", Account, Profile)

        assertEquals(1, requestBodies.size)
        val operation = Json.parseToJsonElement(requestBodies.single()).jsonObject
            .getValue("operation").jsonObject
        assertEquals("dismissTitle", operation.getValue("type").jsonPrimitive.content)
    }

    @Test
    fun accountScopesNeverReplayEachOthersOperations() = runTest {
        val database = database()
        val requestBodies = mutableListOf<String>()
        val repository = IncrementalProgressRepository(api(requestBodies), database)
        repository.enqueue(Server, "account-a", Profile, upsert())
        repository.enqueue(Server, "account-b", Profile, ProgressOperation.DismissTitle(ProgressIdentity("series", "kitsu:2")))

        repository.synchronize(Server, "token", "account-a", Profile)

        assertEquals(1, requestBodies.size)
        assertEquals(1, repository.diagnostics(Server, "account-b", Profile).size)
    }

    @Test
    fun malformedPersistedProjectionDoesNotCrashSynchronization() = runTest {
        val database = database()
        val scope = scopeKey(Server, Account, Profile)
        database.progressQueries.upsertScope(scope, generation = 1, cursor = 0, initialized = 1)
        database.progressQueries.upsertProjection(scope, "s1:e1", "title-1", 1, "not-json")

        val repository = IncrementalProgressRepository(api(mutableListOf()), database)
        val progress = repository.synchronize(Server, "token", Account, Profile)

        assertTrue(progress.isEmpty())
    }

    @Test
    fun projectionIsOrderedByMostRecentActivityForHistory() = runTest {
        val database = database()
        val scope = scopeKey(Server, Account, Profile)
        val older = ProgressSummary(
            videoId = "show:1:1",
            mediaType = "series",
            mediaId = "show",
            name = "Show",
            videoTitle = "Older episode",
            season = 1,
            episode = 1,
            positionMs = 60_000,
            durationMs = 60_000,
            watched = true,
            updatedAt = "2026-08-23T08:00:00Z",
            canonicalTitleId = "title-1",
            canonicalEpisodeKey = "s1:e1",
            revision = 1,
        )
        val newer = older.copy(
            videoId = "show:1:2",
            videoTitle = "Newer episode",
            episode = 2,
            updatedAt = "2026-08-23T09:00:00Z",
            canonicalEpisodeKey = "s1:e2",
            revision = 2,
        )
        val json = Json { encodeDefaults = true; explicitNulls = false }
        database.progressQueries.upsertScope(scope, generation = 1, cursor = 0, initialized = 1)
        database.progressQueries.upsertProjection(scope, "s1:e1", "title-1", 1, json.encodeToString(older))
        database.progressQueries.upsertProjection(scope, "s1:e2", "title-1", 2, json.encodeToString(newer))

        val progress = IncrementalProgressRepository(api(mutableListOf()), database)
            .synchronize(Server, "token", Account, Profile)

        assertEquals(listOf("show:1:2", "show:1:1"), progress.map(ProgressSummary::videoId))
    }

    private fun database(): ProgressDatabase {
        val driver = JdbcSqliteDriver(JdbcSqliteDriver.IN_MEMORY)
        ProgressDatabase.Schema.create(driver)
        return ProgressDatabase(driver)
    }

    private fun api(requestBodies: MutableList<String>): ConduitApi {
        var revision = 0
        val engine = MockEngine { request ->
            when {
                request.url.encodedPath.endsWith("/operations") -> {
                    requestBodies += (request.body as OutgoingContent.ByteArrayContent).bytes().decodeToString()
                    revision += 1
                    respond(
                        """{"accepted":true,"generation":1,"revision":$revision,"event":{"revision":$revision,"type":"test","payload":{"kind":"dismissTitle","canonicalTitleId":"title-1"}}}""",
                        HttpStatusCode.OK,
                        headersOf("Content-Type", ContentType.Application.Json.toString()),
                    )
                }
                request.url.encodedPath.endsWith("/snapshot") -> respond(
                    """{"generation":1,"boundary":$revision,"items":[],"nextAfterVideoId":null}""",
                    HttpStatusCode.OK,
                    headersOf("Content-Type", ContentType.Application.Json.toString()),
                )
                request.url.encodedPath.endsWith("/changes") -> respond(
                    """{"generation":1,"events":[],"nextCursor":$revision,"hasMore":false}""",
                    HttpStatusCode.OK,
                    headersOf("Content-Type", ContentType.Application.Json.toString()),
                )
                else -> error("Unexpected request ${request.url}")
            }
        }
        return ConduitApi(HttpClient(engine) { install(ContentNegotiation) { json(Json { ignoreUnknownKeys = true }) } })
    }

    private fun scopeKey(baseUrl: String, accountId: String, profileId: String): String =
        listOf(baseUrl, accountId, profileId).joinToString("\u001f") { "${it.length}:$it" }

    private fun upsert() = ProgressOperation.Upsert(
        identity = ProgressIdentity("series", "kitsu:1", videoId = "kitsu:1:1:1", season = 1, episode = 1),
        name = "Show",
        positionMs = 10_000,
        durationMs = 60_000,
        watched = false,
        checkpointSessionId = "session-1",
        checkpointSequence = 1,
    )

    private companion object {
        const val Server = "https://conduit.example"
        const val Account = "account@example.com"
        const val Profile = "00000000-0000-4000-8000-000000000001"
    }
}
