package media.conduit.mobile

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.http.headersOf
import io.ktor.serialization.kotlinx.json.json
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import media.conduit.mobile.account.*
import media.conduit.mobile.foundation.MemorySecureStore
import kotlin.test.*

class PinFormTest {
    private var status = HttpStatusCode.OK
    private var whileSaving = {}
    private val client = HttpClient(MockEngine {
        whileSaving()
        respond(
            """{"household":{"profiles":[{"id":"ann","name":"Ann","isKids":false,"hasPin":true,"lock":"a2"},{"id":"bob","name":"Bob","isKids":false,"hasPin":true,"lock":"b2"}]}}""",
            status, headersOf(HttpHeaders.ContentType, "application/json"),
        )
    }) { install(ContentNegotiation) { json(Json { ignoreUnknownKeys = true }) } }
    private val api = ConduitApi(client)
    private val ann = ProfileSummary("ann", "Ann", isKids = false, hasPin = true, lock = "a2")
    private val bob = ProfileSummary("bob", "Bob", isKids = false, hasPin = true, lock = "b2")
    private val account = AccountStatus.SignedIn(
        StoredSession("https://server.test", "token"),
        BootstrapResponse(listOf(HouseholdSummary("home", "Home", "owner", listOf(ann, bob), hasParentalPin = false))),
    )
    private val store = MemorySecureStore()
    private val locks = ProfileLocks(api, store, iterations = 2)

    private suspend fun save(profile: ProfileSummary): Boolean {
        val form = PinForm(pinTargets(account.bootstrap, profile).first())
        form.current = "1111"
        form.new = "2222"
        whileSaving = { form.new = "3333" }
        return form.submit(remove = false, api, account, locks, activeProfileId = ann.id)
    }

    @AfterTest fun close() = client.close()

    @Test fun anotherProfilesPinDoesNotOpenTheActiveOne() = runTest {
        assertTrue(save(bob))
        assertTrue(locks.isLocked(ann))
        assertTrue(locks.isLocked(bob))
        assertNull(store.get("profile.pin.v1.ann"))
        assertNull(store.get("profile.pin.v1.bob"))
    }

    @Test fun offlineUsesThePinThatWasSaved() = runTest {
        assertTrue(save(ann))
        assertFalse(locks.isLocked(ann))
        status = HttpStatusCode.ServiceUnavailable
        val restarted = ProfileLocks(api, store, iterations = 2)
        assertFails { restarted.unlock("https://server.test", "token", ann, PinProof.Pin("3333")) }
        restarted.unlock("https://server.test", "token", ann, PinProof.Pin("2222"))
        assertFalse(restarted.isLocked(ann))
    }
}
