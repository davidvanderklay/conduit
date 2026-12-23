package media.conduit.mobile.account

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.http.headersOf
import io.ktor.serialization.kotlinx.json.json
import kotlinx.coroutines.test.runTest
import media.conduit.mobile.foundation.MemorySecureStore
import media.conduit.mobile.foundation.SecureStore
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ProfileSyncRepositoryTest {
    @Test
    fun cancellationIsNeverAnOfflineState() {
        kotlin.test.assertFailsWith<kotlinx.coroutines.CancellationException> {
            profileSyncFailureState(null, kotlinx.coroutines.CancellationException("cancelled"))
        }
    }

    @Test
    fun authenticationAndServerErrorsAreNotReportedAsOffline() {
        val authentication = profileSyncFailureState(null, ServerRequestException("private", 401))
        val server = profileSyncFailureState(null, ServerRequestException("private", 503))
        assertEquals(SyncIssue.Authentication, authentication.issue)
        assertEquals(SyncIssue.Server, server.issue)
        kotlin.test.assertFalse(authentication.offline)
        kotlin.test.assertFalse(server.offline)
        kotlin.test.assertFalse("private" in server.error.orEmpty())
    }

    @Test
    fun syncFailureKeepsTheCachedSnapshotAvailable() {
        val snapshot = ProfileSnapshot(
            profileId = "profile-1",
            addons = emptyList(),
            library = emptyList(),
            progress = emptyList(),
        )

        val state = profileSyncFailureState(snapshot, kotlinx.io.IOException("sync failed"))

        assertEquals(snapshot, state.snapshot)
        assertTrue(state.offline)
        assertEquals("Unable to reach the server", state.error)
    }

    @Test
    fun homeRowsAreKeptUntilTheProfileIsCleared() {
        val repository = ProfileSyncRepository(profileApi(), MemorySecureStore())
        val row = HomeCatalog("a:movie:top", "Top", List(40) { CatalogItem("tt$it", "movie", "Title $it") }, "a", "movie", "top")
        assertNull(repository.cachedHome("p1"))

        val pictures = mapOf("movie:tt1" to "https://images.test/tt1.jpg")
        repository.saveHome("p1", SavedHome(listOf(row.copy(key = "empty", items = emptyList()), row), pictures))
        assertEquals(SavedHome(listOf(row.copy(items = row.items.take(15))), pictures), repository.cachedHome("p1"))
        assertNull(repository.cachedHome("p2"))

        repository.clear("p1")
        assertNull(repository.cachedHome("p1"))
    }

    @Test
    fun progressFailureStillLoadsAddons() = runTest {
        val repository = ProfileSyncRepository(profileApi(), MemorySecureStore())

        val state = repository.synchronize(Server, "token", "p1", ProgressSyncResult(emptyList(), ServerRequestException("down", 500)))

        assertEquals("fixture", state.snapshot?.addons?.single()?.manifestId)
        assertEquals(SyncIssue.Server, state.issue)
        assertFalse(state.offline)
    }

    @Test
    fun expiredSessionDuringProgressSyncAsksForSignIn() = runTest {
        val api = ConduitApi(HttpClient(MockEngine { error("An expired session must not keep making requests") }))

        val state = ProfileSyncRepository(api, MemorySecureStore())
            .synchronize(Server, "token", "p1", ProgressSyncResult(emptyList(), ServerRequestException("expired", 401)))

        assertEquals(SyncIssue.Authentication, state.issue)
    }

    @Test
    fun rejectedCacheWriteKeepsFreshAddons() = runTest {
        val readOnly = object : SecureStore {
            override fun get(key: String): String? = null
            override fun put(key: String, value: String) = error("iOS Keychain write failed with status -34018")
            override fun remove(key: String) = Unit
        }

        val state = ProfileSyncRepository(profileApi(), readOnly)
            .synchronize(Server, "token", "p1", ProgressSyncResult(emptyList()))

        assertEquals("fixture", state.snapshot?.addons?.single()?.manifestId)
        assertNull(state.issue)
    }

    @Test
    fun failedRefreshKeepsTheSnapshotOnScreen() = runTest {
        val api = ConduitApi(HttpClient(MockEngine { throw kotlinx.io.IOException("offline") }))
        val onScreen = ProfileSnapshot("p1", emptyList(), emptyList(), emptyList())

        val state = ProfileSyncRepository(api, MemorySecureStore())
            .synchronize(Server, "token", "p1", ProgressSyncResult(emptyList()), fallback = onScreen)

        assertEquals(onScreen, state.snapshot)
        assertTrue(state.offline)
    }

    /** Serves one installed add-on and an otherwise empty profile. */
    private fun profileApi() = ConduitApi(HttpClient(MockEngine { request ->
        val body = if (request.url.encodedPath.endsWith("/addons")) {
            """{"addons":[{"id":"a1","manifestId":"fixture","manifestUrl":"https://addon.example/manifest.json","manifest":{"id":"fixture"},"position":0,"enabled":true}]}"""
        } else {
            """{"items":[]}"""
        }
        respond(body, HttpStatusCode.OK, headersOf(HttpHeaders.ContentType, "application/json"))
    }) { install(ContentNegotiation) { json() } })

    private companion object {
        const val Server = "https://conduit.example"
    }
}
