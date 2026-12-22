package media.conduit.mobile.account

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.http.HttpStatusCode
import io.ktor.http.content.TextContent
import io.ktor.serialization.kotlinx.json.json
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull

class AddonSharingTest {
    private val rowan = profile("rowan", null)
    private val juno = profile("juno", "rowan")
    private val kids = profile("kids", "juno")
    private val profiles = listOf(rowan, juno, kids)

    @Test
    fun offersEverythingExceptSourcesThatAlreadyUseTheTarget() {
        assertEquals(juno, addonSource(kids, profiles))
        assertNull(addonSource(rowan, profiles))
        assertEquals(AddonAction.entries.toList(), addonActions(kids, rowan, profiles))
        assertEquals(emptyList(), addonActions(rowan, kids, profiles))
        assertEquals(emptyList(), addonActions(rowan, rowan, profiles))
        assertEquals(listOf(AddonAction.Link, AddonAction.Merge), addonActions(null, kids, profiles))
    }

    @Test
    fun offersOnlyWhatOlderServersCanDo() {
        val older = Json { ignoreUnknownKeys = true }
        fun olderProfile(id: String, linked: Boolean) =
            older.decodeFromString<ProfileSummary>("""{"id":"$id","name":"$id","isKids":false,"usesPrimaryAddons":$linked}""")
        val primary = olderProfile("primary", false)
        val other = olderProfile("other", false)
        val linked = olderProfile("linked", true)
        val household = listOf(primary, other, linked)
        assertEquals(primary, addonSource(linked, household))
        assertEquals(listOf(AddonAction.Link), addonActions(other, primary, household))
        assertEquals(emptyList(), addonActions(other, linked, household))
        assertEquals(listOf(AddonAction.Merge), addonActions(null, other, household))
        // The account is cached on the device, which must not turn "missing" into "has its own".
        household.forEach { assertEquals(it, older.decodeFromString(older.encodeToString(it))) }
        profiles.forEach { assertEquals(it, older.decodeFromString(older.encodeToString(it))) }
    }

    @Test
    fun sendsLinksAndCopiesAndShowsTheServersReason() = runTest {
        val requests = mutableListOf<String>()
        var status = HttpStatusCode.OK
        val client = HttpClient(MockEngine { request ->
            requests += "${request.method.value} ${request.url.encodedPath} ${(request.body as TextContent).text}"
            respond("""{"message":"Kids already uses it"}""", status)
        }) { install(ContentNegotiation) { json() } }
        try {
            val api = ConduitApi(client)
            suspend fun apply(choice: AddonChoice?) = api.applyAddonChoice("https://server.test", "token", "kids", choice, profiles)
            apply(AddonChoice(AddonAction.Link, "rowan"))
            apply(null)
            apply(AddonChoice(AddonAction.Merge, "juno"))
            apply(AddonChoice(AddonAction.Replace, "juno"))
            assertEquals(
                listOf(
                    """PATCH /v1/profiles/kids {"addonSourceProfileId":"rowan","usesPrimaryAddons":true}""",
                    """PATCH /v1/profiles/kids {"addonSourceProfileId":null,"usesPrimaryAddons":false}""",
                    """POST /v1/profiles/kids/addons/copy {"sourceProfileId":"juno","mode":"merge"}""",
                    """POST /v1/profiles/kids/addons/copy {"sourceProfileId":"juno","mode":"replace"}""",
                ),
                requests,
            )
            status = HttpStatusCode.Conflict
            assertEquals("Kids already uses it", assertFailsWith<ServerRequestException> { apply(null) }.message)
        } finally {
            client.close()
        }
    }

    @Test
    fun replaceNamesWhatItDeletes() {
        val text = AddonActionText(kids.copy(name = "Kids"), rowan.copy(name = "Rowan"), linked = false, targetCount = 3, sourceCount = 1)
        assertEquals("This deletes the 3 add-ons Kids has now and copies 1 add-on from Rowan. You can't undo this.", text.confirmMessage)
    }

    private fun profile(id: String, source: String?) =
        ProfileSummary(id, id, false, usesPrimaryAddons = source != null, addonSourceProfileId = source)
}
