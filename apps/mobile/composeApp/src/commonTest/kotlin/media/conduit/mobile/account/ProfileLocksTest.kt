package media.conduit.mobile.account

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.http.HttpStatusCode
import io.ktor.http.content.TextContent
import io.ktor.serialization.kotlinx.json.json
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import media.conduit.mobile.foundation.MemorySecureStore
import kotlin.test.*

class ProfileLocksTest {
    private var status = HttpStatusCode.NoContent
    private var requests = 0
    private val client = HttpClient(MockEngine { request ->
        requests++
        assertEquals("/v1/profiles/parent/unlock", request.url.encodedPath)
        assertTrue((request.body as TextContent).text.startsWith("""{"currentPin":"""))
        respond("""{"message":"Server says ${status.value}"}""".takeIf { status != HttpStatusCode.NoContent }.orEmpty(), status)
    }) { install(ContentNegotiation) { json() } }
    private val store = MemorySecureStore()
    private val parent = ProfileSummary("parent", "Parent", isKids = false, hasPin = true, lock = "a")
    private val kid = ProfileSummary("kid", "Kid", isKids = true)

    /** A new one is what a cold start gives. */
    private fun locks() = ProfileLocks(ConduitApi(client), store, iterations = 2)
    private suspend fun ProfileLocks.enter(pin: String, profile: ProfileSummary = parent) =
        unlock("https://server.test", "token", profile, PinProof.Pin(pin))
    private suspend fun ProfileLocks.refuses(pin: String, profile: ProfileSummary = parent): String? {
        val message = assertFailsWith<ServerRequestException> { enter(pin, profile) }.message
        assertTrue(isLocked(profile))
        return message
    }

    @AfterTest fun close() = client.close()

    @Test fun derivesTheKnownPbkdf2Key() = assertEquals(
        "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b",
        pbkdf2Sha256("password", "salt".encodeToByteArray(), 1).toHexString(),
    )

    @Test fun asksAgainAfterSwitchingAndAfterThePinChanged() = runTest {
        val locks = locks()
        assertFalse(locks.isLocked(kid))
        assertTrue(locks.isLocked(parent))
        locks.enter("1234")
        assertFalse(locks.isLocked(parent))
        assertTrue(locks.isLocked(parent.copy(lock = "b")))
        locks.leaveAllBut(parent.id)
        assertFalse(locks.isLocked(parent))
        locks.leaveAllBut(kid.id)
        assertTrue(locks.isLocked(parent))
    }

    @Test fun opensOfflineOnlyWithThePinTheServerAccepted() = runTest {
        status = HttpStatusCode.ServiceUnavailable
        assertEquals("Connect to your server to open this profile", locks().refuses("1234"))
        status = HttpStatusCode.NoContent
        locks().enter("1234")
        assertFalse(store.get("profile.pin.v1.parent")!!.contains("1234"))
        status = HttpStatusCode.ServiceUnavailable
        assertEquals("That PIN is not right", locks().refuses("9999"))
        locks().enter("1234")
        assertEquals("Connect to your server to open this profile", locks().refuses("1234", parent.copy(lock = "b")))
    }

    @Test fun offlineGuessesRunOutAcrossRestarts() = runTest {
        locks().enter("1234")
        status = HttpStatusCode.ServiceUnavailable
        repeat(ProfileLocks.MAX_OFFLINE_MISSES) { assertEquals("That PIN is not right", locks().refuses("9999")) }
        assertEquals("Connect to your server to open this profile", locks().refuses("1234"))
    }

    @Test fun theServersRefusalIsFinal() = runTest {
        locks().enter("1234")
        for (refusal in listOf(HttpStatusCode.Forbidden, HttpStatusCode.TooManyRequests)) {
            status = refusal
            assertEquals("Server says ${refusal.value}", locks().refuses("1234"))
        }
    }

    @Test fun aSignInPageDoesNotOpenAProfile() = runTest {
        status = HttpStatusCode.OK
        assertEquals("Connect to your server to open this profile", locks().refuses("1234"))
    }

    @Test fun signingOutForgetsThePin() = runTest {
        locks().enter("1234")
        locks().clear(listOf(parent))
        status = HttpStatusCode.ServiceUnavailable
        assertEquals("Connect to your server to open this profile", locks().refuses("1234"))
        assertTrue(requests > 0)
    }

    @Test fun knowsWhichChangesTakeThePin() {
        val household = HouseholdSummary("home", "Home", "owner", listOf(parent, kid), hasParentalPin = false)
        fun bootstrap(hasParentalPin: Boolean?) = BootstrapResponse(listOf(household.copy(hasParentalPin = hasParentalPin)))
        assertEquals(emptyList(), pinTargets(bootstrap(null), parent))
        assertEquals(listOf(true, false), pinTargets(bootstrap(false), parent).map { it.asksForPin })
        // The first parental PIN would open a profile that has its own.
        assertTrue(pinTargets(bootstrap(false), null).single().needsPassword)
        assertTrue(pinTargets(bootstrap(true), kid).all { it.asksForPin && !it.needsPassword })
        assertTrue(needsParentalPin(bootstrap(true), kid, kids = false))
        assertTrue(needsParentalPin(bootstrap(true), null, kids = false))
        assertTrue(needsParentalPin(bootstrap(true), null, kids = true))
        assertTrue(needsParentalPin(bootstrap(true), kid, kids = true, limitChanged = true))
        assertFalse(needsParentalPin(bootstrap(true), parent, kids = false))
        // Marking a profile for kids would take the parental PIN's lock off it.
        assertTrue(needsParentalPin(bootstrap(true), parent, kids = true))
        assertFalse(needsParentalPin(bootstrap(false), kid, kids = false))
    }
}
